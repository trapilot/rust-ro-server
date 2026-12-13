use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hashbrown::HashMap;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusEffect;
use movement::position::Position;
use packets::packets::{Packet, PacketZcNotifyMove, PacketZcNotifyPlayerMove};

use crate::PersistenceEvent;
use crate::PersistenceEvent::SaveCharacterPosition;
use crate::server::Server;
use crate::server::model::events::client_notification::{AreaNotification, CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterMovement, CharacterRemoveItems, GameEvent};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::events::persistence_event::{CharacterSaveSnapshot, SavePositionUpdate};
use crate::server::model::fov_grid::FovGrid;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_instance_view::MapInstanceView;
use crate::server::model::map_item::{MapItemSnapshot, ToMapItem, ToMapItemSnapshot};
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::path::path_search_client_side_algorithm;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_effect_notification::{confused_destination, walkable_in};
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::util::tick::get_tick;

const MOVEMENT_TICK_RATE: u128 = 20;
pub const GAME_TICK_RATE: u128 = 40;

#[derive(Default)]
pub(crate) struct WorldClock {
    next_game_tick: Option<u128>,
    next_autosave: Option<u128>,
}

impl WorldClock {
    /// A late game tick is not caught up.
    pub(crate) fn game_tick_due(&mut self, tick: u128) -> bool {
        if self.next_game_tick.is_some_and(|next_game_tick| tick < next_game_tick) {
            return false;
        }
        self.next_game_tick = Some(tick + GAME_TICK_RATE);
        true
    }
}

impl WorldClock {
    pub(crate) fn autosave_due(&mut self, tick: u128, interval_secs: u64) -> bool {
        if interval_secs == 0 {
            return false;
        }
        let interval = u128::from(interval_secs) * 1000;
        let next_autosave = *self.next_autosave.get_or_insert(tick + interval);
        if tick < next_autosave {
            return false;
        }
        self.next_autosave = Some(tick + interval);
        true
    }
}

pub(crate) fn group_snapshots_by_map_instance<'a>(
    characters: impl IntoIterator<Item = &'a Character>,
) -> HashMap<(String, u8), Vec<MapItemSnapshot>> {
    let mut grouped: HashMap<(String, u8), Vec<MapItemSnapshot>> = HashMap::new();
    for character in characters {
        grouped
            .entry((character.current_map_name().clone(), character.current_map_instance()))
            .or_default()
            .push(character.to_map_item_snapshot());
    }
    grouped
}

impl Server {
    /// An account re-entering with a character it still has in state would
    /// otherwise load a stale copy from the database.
    fn remove_characters_of_account(&self, account_id: u32, tick: u128) {
        let char_ids: Vec<u32> = self
            .state()
            .characters()
            .values()
            .filter(|character| character.account_id == account_id)
            .map(|character| character.char_id)
            .collect();
        let mut snapshots = Vec::new();
        for char_id in &char_ids {
            let character = self.state().get_character_unsafe(*char_id);
            if let Some(instance) = self.state().get_map_instance_from_character(character) {
                instance.add_to_next_tick(MapEvent::RemoveCharFromMap(*char_id));
            }
            if character.loaded_from_client_side {
                snapshots.push(self.character_service().save_snapshot(character, tick));
            }
        }
        if !snapshots.is_empty() {
            self.persistence_event_sender
                .send(PersistenceEvent::SaveCharacters(snapshots))
                .unwrap_or_else(|_| error!("Failed to queue save of the characters of account {account_id}"));
        }
        for char_id in char_ids {
            self.state_mut().remove_character(char_id);
        }
    }

    pub(crate) fn loaded_character_snapshots(&self, tick: u128) -> Vec<CharacterSaveSnapshot> {
        self.state()
            .characters()
            .values()
            .filter(|character| character.loaded_from_client_side)
            .map(|character| self.character_service().save_snapshot(character, tick))
            .collect()
    }

    pub(crate) fn autosave_characters(&self, tick: u128) {
        if !self.is_alive() {
            return;
        }
        let snapshots = self.loaded_character_snapshots(tick);
        if snapshots.is_empty() {
            return;
        }
        let saved = snapshots.len();
        if self
            .persistence_event_sender
            .try_send(PersistenceEvent::SaveCharacters(snapshots))
            .is_err()
        {
            error!("Autosave of {saved} characters skipped, the persistence queue is full");
        }
    }

    /// The single thread mutating `ServerState`.
    pub(crate) fn world_loop(
        server_ref: Arc<Server>,
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
    ) {
        server_ref.claim_state_owner();
        let mut clock = WorldClock::default();
        loop {
            if !server_ref.is_alive() {
                Self::world_loop_shutdown(&server_ref, &persistence_event_sender);
                break;
            }
            let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
            Self::world_loop_iteration(
                &server_ref,
                tick,
                &mut clock,
                &client_notification_sender,
                &persistence_event_sender,
            );
            let time_spent = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() - tick;
            let sleep_duration = (MOVEMENT_TICK_RATE as i128 - time_spent as i128).max(0) as u64;
            if sleep_duration < 5 {
                warn!(
                    "Less than 5 milliseconds of sleep, world loop is too slow - {}ms because world loop took {}ms",
                    sleep_duration, time_spent
                );
            }
            sleep(Duration::from_millis(sleep_duration));
        }
    }

    pub(crate) fn world_loop_shutdown(server_ref: &Server, persistence_event_sender: &SyncSender<PersistenceEvent>) {
        server_ref
            .state()
            .map_instances()
            .values()
            .for_each(|instances| instances.iter().for_each(|instance| instance.shutdown()));
        let snapshots = server_ref.loaded_character_snapshots(get_tick());
        if !snapshots.is_empty() {
            let saved = snapshots.len();
            persistence_event_sender
                .send(PersistenceEvent::SaveCharacters(snapshots))
                .unwrap_or_else(|_| error!("Shutdown save of {saved} characters lost, the persistence thread is gone"));
        }
        server_ref.drop_pending_events();
        server_ref.publish_empty_character_directory();
        server_ref.mark_loop_stopped();
    }

    pub(crate) fn world_loop_iteration(
        server_ref: &Server,
        tick: u128,
        clock: &mut WorldClock,
        client_notification_sender: &SyncSender<Notification>,
        persistence_event_sender: &SyncSender<PersistenceEvent>,
    ) {
        Self::character_movement_iteration(server_ref, tick, client_notification_sender, persistence_event_sender);
        if clock.game_tick_due(tick) {
            Self::game_loop_iteration(server_ref, tick);
        }
        if clock.autosave_due(tick, server_ref.configuration.game.autosave_interval_secs) {
            server_ref.autosave_characters(tick);
        }
        server_ref.sweep_expired_handoffs(Instant::now());
        server_ref.publish_character_directory();
    }

    pub(crate) fn game_loop_iteration(server_ref: &Server, tick: u128) {
        let mut server_state_mut = server_ref.state_mut();

        for (_, character) in server_state_mut.characters_mut().iter_mut() {
            server_ref.server_service.character_take_dot_ticks(character, tick);
            // Must precede this tick's events: an immunity earned now already rejects them.
            server_ref.server_service.character_expire_status_effects(character, tick);
            if character.loaded_from_client_side {
                server_ref.server_service.character_remove_expired_bonuses(character, tick);
            }
        }
        if let Some(tasks) = server_ref.pop_task() {
            for task in tasks {
                match task {
                    GameEvent::CharacterLeaveGame((char_id, _atype)) => {
                        server_ref.disconnect_character(char_id);
                    }
                    GameEvent::CharacterJoinGame(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterJoinGame for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.skill_tree_service().send_skill_tree(character);
                        server_ref
                            .character_service()
                            .load_temporary_bonuses_from_db(server_ref.runtime.as_ref(), character);
                    }
                    GameEvent::CharacterChangeMap(event) => {
                        if !server_state_mut.characters().contains_key(&event.char_id) {
                            continue;
                        }
                        let map_instance = server_ref
                            .state()
                            .get_map_instance(&event.new_map_name, event.new_instance_id)
                            .unwrap_or_else(|| {
                                server_ref.server_service.create_map_instance(
                                    server_state_mut.as_mut(),
                                    GlobalConfigService::instance().get_map(&event.new_map_name),
                                    event.new_instance_id,
                                )
                            });
                        let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                            warn!("CharacterChangeMap for unknown char {}", event.char_id);
                            continue;
                        };
                        server_ref
                            .server_service
                            .character_clear_status_effects_for_map_change(character, tick);
                        server_ref
                            .character_service()
                            .change_map(map_instance.key(), event.new_position.unwrap(), character);
                        let char_map_item = character.to_map_item();
                        map_instance.add_to_next_tick(MapEvent::InsertCharToMap(char_map_item));
                        server_ref.add_to_next_tick(GameEvent::CharacterInitInventory(character.char_id));
                        let account_id = character.account_id;
                        server_state_mut.insert_map_item(account_id, char_map_item);
                    }
                    GameEvent::CharacterRemoveFromMap(character_remove_from_map) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_remove_from_map.char_id) else {
                            continue;
                        };
                        character.movements = vec![];
                        if let Some(instance) = server_ref
                            .state()
                            .get_map_instance(&character_remove_from_map.map_name, character_remove_from_map.instance_id)
                        {
                            instance.add_to_next_tick(MapEvent::RemoveCharFromMap(character_remove_from_map.char_id));
                        }
                    }
                    GameEvent::CharacterClearFov(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            continue;
                        };
                        character.clear_map_view();
                    }
                    GameEvent::CharacterLoadedFromClientSide(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterLoadedFromClientSide for unknown char {}", char_id);
                            continue;
                        };
                        character.loaded_from_client_side = true;
                        character.clear_map_view();
                        server_ref.character_service().send_move_mode_to_self(character);
                        server_ref
                            .character_service()
                            .send_mentorship_list_if_related(server_state_mut.as_mut(), char_id);
                    }
                    GameEvent::CharacterMove(_) => {
                        // handled by character_movement_iteration
                    }
                    GameEvent::CharacterUpdateLook(character_look) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_look.char_id) else {
                            warn!("CharacterUpdateLook for unknown char {}", character_look.char_id);
                            continue;
                        };
                        server_ref.character_service().change_look(character_look, character)
                    }
                    GameEvent::CharacterUpdateZeny(zeny_update) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&zeny_update.char_id) else {
                            warn!("CharacterUpdateZeny for unknown char {}", zeny_update.char_id);
                            continue;
                        };
                        server_ref
                            .character_service()
                            .update_zeny(server_ref.runtime.as_ref(), zeny_update, character);
                    }
                    GameEvent::CharacterAddItems(add_items) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&add_items.char_id) else {
                            warn!("CharacterAddItems for unknown char {}", add_items.char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .add_items_in_inventory(server_ref.runtime.as_ref(), add_items, character);
                    }
                    GameEvent::CharacterInitInventory(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterInitInventory for unknown char {}", char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .reload_inventory(server_ref.runtime.as_ref(), char_id, character);
                        server_ref.inventory_service().reload_equipped_item_sprites(character);
                        server_ref.character_service().reload_client_side_status(character);
                        server_ref.character_service().reload_client_side_hotkeys(character);
                    }
                    GameEvent::CharacterUpdateWeight(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterUpdateWeight for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().notify_weight(character);
                    }
                    GameEvent::CharacterUseItem(character_user_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_user_item.char_id) else {
                            warn!("CharacterUseItem for unknown char {}", character_user_item.char_id);
                            continue;
                        };
                        server_ref
                            .item_service()
                            .use_item(server_ref, server_ref.runtime.as_ref(), character_user_item, character);
                    }
                    GameEvent::CharacterAttack(character_attack) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_attack.char_id) else {
                            warn!("CharacterAttack for unknown char {}", character_attack.char_id);
                            continue;
                        };
                        if !character.is_attacking() && character.status_effects.can_attack() {
                            // last_attack_tick = 0 allows first attack to happen immediately
                            // canmove_tick is set in basic_attack() when attack animation starts
                            server_ref.character_service().end_posture(character);
                            character.set_attack(character_attack.target_id, character_attack.repeat, 0);
                        }
                    }
                    GameEvent::CharacterEquipItem(character_equip_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_equip_item.char_id) else {
                            warn!("CharacterEquipItem for unknown char {}", character_equip_item.char_id);
                            continue;
                        };
                        let equipped_item = server_ref.inventory_service().equip_item(character, character_equip_item);
                        equipped_item.map(|item| {
                            server_ref
                                .inventory_service()
                                .sprite_change_packet_for_item(character, &item, false)
                                .map(|packet| {
                                    server_ref
                                        .character_service()
                                        .send_area_notification_around_characters(character, packet)
                                })
                        });
                    }
                    GameEvent::CharacterTakeoffEquipItem(character_takeoff_equip_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_takeoff_equip_item.char_id) else {
                            warn!(
                                "CharacterTakeoffEquipItem for unknown char {}",
                                character_takeoff_equip_item.char_id
                            );
                            continue;
                        };
                        let index = character_takeoff_equip_item.index;
                        server_ref.inventory_service().takeoff_equip_item(character, index).map(|item| {
                            server_ref
                                .inventory_service()
                                .sprite_change_packet_for_item(character, &item, true)
                                .map(|packet| {
                                    server_ref
                                        .character_service()
                                        .send_area_notification_around_characters(character, packet)
                                })
                        });
                    }
                    GameEvent::CharacterUpdateClientSideStats(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterUpdateClientSideStats for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().reload_client_side_status(character);
                    }
                    GameEvent::CharacterChangeLevel(character_change_level) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_change_level.char_id) else {
                            warn!("CharacterChangeLevel for unknown char {}", character_change_level.char_id);
                            continue;
                        };
                        let delta = server_ref.character_service().update_base_level(
                            character,
                            character_change_level.set_level,
                            character_change_level.add_level,
                        );
                        if delta < 0 {
                            // TODO ensure equip required min level
                        }
                    }
                    GameEvent::CharacterChangeJobLevel(character_change_level) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_change_level.char_id) else {
                            warn!("CharacterChangeJobLevel for unknown char {}", character_change_level.char_id);
                            continue;
                        };
                        let delta = server_ref.character_service().update_job_level(
                            character,
                            character_change_level.set_level,
                            character_change_level.add_level,
                        );
                        if delta < 0 {
                            // TODO ensure equip required min level
                        }
                    }
                    GameEvent::CharacterChangeJob(character_change_job) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_change_job.char_id) else {
                            warn!("CharacterChangeJob for unknown char {}", character_change_job.char_id);
                            continue;
                        };
                        server_ref.character_service().change_job(
                            character,
                            character_change_job.job,
                            character_change_job.should_reset_skills,
                        );
                        // TODO ensure equip required class
                    }
                    GameEvent::CharacterKillMonster(character_kill_monster) => {
                        if let Some(character) = server_state_mut.characters_mut().get_mut(&character_kill_monster.char_id) {
                            let map_instance = server_ref
                                .state()
                                .get_map_instance(
                                    character_kill_monster.map_instance_key.map_name(),
                                    character_kill_monster.map_instance_key.map_instance(),
                                )
                                .unwrap();
                            server_ref
                                .character_service()
                                .character_kill_monster(character, character_kill_monster, map_instance.as_ref());
                        }
                    }
                    GameEvent::CharacterPickUpItem(character_pickup_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_pickup_item.char_id) else {
                            warn!("CharacterPickUpItem for unknown char {}", character_pickup_item.char_id);
                            continue;
                        };
                        let map_instance = server_ref
                            .state()
                            .get_map_instance(character.current_map_name(), character.current_map_instance())
                            .unwrap();
                        server_ref.character_service().end_posture(character);
                        server_ref.server_service.character_pickup_item(
                            server_ref.state_mut().as_mut(),
                            character,
                            character_pickup_item.map_item_id,
                            map_instance.as_ref(),
                            server_ref.runtime.as_ref(),
                        );
                    }
                    GameEvent::MapNotifyItemRemoved(map_item_id) => {
                        server_state_mut.remove_locked_map_item(map_item_id);
                    }
                    GameEvent::CharacterUpdateStat(character_update_stat) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_update_stat.char_id) else {
                            warn!("CharacterUpdateStat for unknown char {}", character_update_stat.char_id);
                            continue;
                        };
                        server_ref
                            .character_service()
                            .character_increase_stat(character, character_update_stat);
                    }
                    GameEvent::CharacterSkillUpgrade(character_skill_upgrade) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_skill_upgrade.char_id) else {
                            warn!("CharacterSkillUpgrade for unknown char {}", character_skill_upgrade.char_id);
                            continue;
                        };
                        server_ref
                            .character_service()
                            .allocate_skill_point(character, SkillEnum::from_id(character_skill_upgrade.skill_id as u32));
                    }
                    GameEvent::CharacterDropItem(character_drop_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_drop_item.char_id) else {
                            warn!("CharacterDropItem for unknown char {}", character_drop_item.char_id);
                            continue;
                        };
                        let map_instance = server_ref
                            .state()
                            .get_map_instance(character.current_map_name(), character.current_map_instance())
                            .unwrap();
                        let character_remove_items = CharacterRemoveItems {
                            char_id: character.char_id,
                            sell: false,
                            items: vec![character_drop_item],
                            notify_client: true,
                        };
                        server_ref.inventory_service().character_drop_items(
                            server_ref.runtime.as_ref(),
                            character,
                            character_remove_items,
                            map_instance.as_ref(),
                        );
                    }
                    GameEvent::CharacterSellItems(character_remove_items) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_remove_items.char_id) else {
                            warn!("CharacterSellItems for unknown char {}", character_remove_items.char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .character_sell_items(server_ref.runtime.as_ref(), character, character_remove_items);
                    }
                    GameEvent::CharacterResetSkills(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterResetSkills for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().reset_skills(character, true);
                    }
                    GameEvent::CharacterResetStats(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterResetStats for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().reset_stats(character);
                    }
                    GameEvent::CharacterUseSkill(character_use_skill) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_use_skill.char_id) else {
                            warn!("CharacterUseSkill for unknown char {}", character_use_skill.char_id);
                            continue;
                        };
                        server_ref
                            .server_service
                            .character_start_use_skill(server_ref.state(), character, character_use_skill, tick);
                    }
                    GameEvent::CharacterApplyStatusEffect(event) => {
                        let character = server_state_mut.characters_mut().get_mut(&event.char_id);
                        if let Some(character) = character.filter(|character| character.status.hp() > 0) {
                            server_ref
                                .server_service
                                .character_apply_status_effect(server_ref.state(), character, event.application, tick);
                        }
                    }
                    GameEvent::CharacterInflictStatus(request) => {
                        if let Some((character, rng)) = server_state_mut.character_and_status_rng_mut(request.target_id) {
                            server_ref
                                .server_service
                                .character_inflict_status(server_ref.state(), character, &request, rng, tick);
                        }
                    }
                    GameEvent::CharacterDamage(damage) => {
                        if let Some(character) = server_state_mut.characters_mut().get_mut(&damage.target_id) {
                            server_ref
                                .server_service
                                .character_take_hit(server_ref.state(), character, damage, tick);
                        }
                    }
                    GameEvent::CharacterUpdateSpeed(char_id, speed) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterUpdateSpeed for unknown char {}", char_id);
                            continue;
                        };
                        character.status.set_speed(speed);
                        server_ref.character_service().reload_client_side_status(character);
                    }
                    GameEvent::CharacterHotkeyAdd(char_id, hotkey) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterHotkeyAdd for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().hotkey_add(character, hotkey);
                    }
                    GameEvent::CharacterHotkeyRemove(char_id, hotkey_index) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterHotkeyRemove for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().hotkey_remove(character, hotkey_index);
                    }
                    GameEvent::CharacterRestoreAllHpAndSP(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterRestoreAllHpAndSP for unknown char {}", char_id);
                            continue;
                        };
                        let status = StatusService::instance().to_snapshot(&character.status);
                        server_ref
                            .character_service()
                            .update_hp_sp(character, status.max_hp(), status.max_sp());
                    }
                    GameEvent::CharacterSit(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterSit for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().sit(character);
                    }
                    GameEvent::CharacterStand(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            warn!("CharacterStand for unknown char {}", char_id);
                            continue;
                        };
                        server_ref.character_service().stand(character);
                    }
                    GameEvent::CharacterSetPkMode(event) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                            continue;
                        };
                        server_ref.character_service().set_pk_mode(character, event.on);
                    }
                    GameEvent::CharacterSetMount(event) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                            continue;
                        };
                        server_ref.character_service().set_mounted(character, event.mount);
                    }
                    GameEvent::CharacterSetPosture(event) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                            continue;
                        };
                        server_ref.character_service().set_posture(character, event.posture);
                    }
                    GameEvent::CharacterMentorshipRequest(event) => {
                        server_ref
                            .character_service()
                            .mentorship_request(server_state_mut.as_mut(), event, tick);
                    }
                    GameEvent::CharacterMentorshipReply(event) => {
                        server_ref
                            .character_service()
                            .mentorship_reply(server_state_mut.as_mut(), event, tick);
                    }
                    GameEvent::CharacterRequestCardCompositionList(character_request_card_composition_list) => {
                        let Some(character) = server_state_mut
                            .characters_mut()
                            .get_mut(&character_request_card_composition_list.char_id)
                        else {
                            warn!(
                                "CharacterRequestCardCompositionList for unknown char {}",
                                character_request_card_composition_list.char_id
                            );
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .send_card_composition_list(character, character_request_card_composition_list);
                    }
                    GameEvent::CharacterSlotCard(character_slot_card) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_slot_card.char_id) else {
                            warn!("CharacterSlotCard for unknown char {}", character_slot_card.char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .slot_card(server_ref.runtime(), character, character_slot_card);
                    }
                    GameEvent::CharacterEnterServer(event) => {
                        let Some(new) = event.take() else {
                            continue;
                        };
                        if server_state_mut.characters().contains_key(&new.char_id) {
                            warn!("Character {} is still in server state, replacing it", new.char_id);
                        }
                        server_state_mut.insert_character(Character::new(
                            new.name,
                            new.char_id,
                            new.account_id,
                            new.status,
                            new.x,
                            new.y,
                            new.dir,
                            new.map_name,
                            new.sex,
                            new.hotkeys,
                        ));
                        event.acknowledge();
                    }
                    GameEvent::LoopBarrier(barrier) => barrier.acknowledge(),
                    GameEvent::StateQuery(query) => query.run(server_ref.state()),
                    GameEvent::PrepareEnter { account_id, barrier } => {
                        server_ref.remove_characters_of_account(account_id, tick);
                        barrier.acknowledge();
                    }
                    GameEvent::CharacterWarp(event) => server_ref.server_service.schedule_warp_to_walkable_cell(
                        server_state_mut.as_mut(),
                        &event.map_name,
                        event.x,
                        event.y,
                        event.char_id,
                    ),
                }
            }
        }
        let mut fov_grids: HashMap<(String, u8), (Arc<MapInstanceView>, FovGrid)> = HashMap::new();
        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.loaded_from_client_side)
        {
            let map_instance = server_ref
                .state()
                .get_map_instance(character.current_map_name(), character.current_map_instance());
            if let Some(map_instance) = map_instance {
                let (view, fov_grid) = fov_grids
                    .entry((character.current_map_name().clone(), character.current_map_instance()))
                    .or_insert_with(|| {
                        let view = map_instance.view();
                        let fov_grid = FovGrid::of_instance(server_ref.state(), &map_instance, view.as_ref());
                        (view, fov_grid)
                    });
                server_ref
                    .character_service()
                    .load_units_in_fov(server_ref.state(), character, view.as_ref(), fov_grid, tick);
            }
            server_ref.server_service.character_attack(server_ref.state(), tick, character);
            server_ref
                .server_service
                .character_pending_skill(server_ref.state(), tick, character);
            server_ref.server_service.character_use_skill(server_ref.state(), tick, character);
            server_ref.character_service().regen_hp(character, tick);
            server_ref.character_service().regen_sp(character, tick);
            server_ref.character_service().regen_stamina(character, tick);
        }
        server_ref.character_service().update_transfers(server_state_mut.as_mut(), tick);
        let mut snapshots_by_instance = group_snapshots_by_map_instance(server_state_mut.characters().values());
        for (_, map) in server_ref.state().map_instances().iter() {
            for instance in map.iter() {
                let key = (instance.key().map_name().clone(), instance.key().map_instance());
                instance.add_to_next_tick(MapEvent::UpdateMobsFov(snapshots_by_instance.remove(&key).unwrap_or_default()));
            }
        }
    }

    /// `false` when the walk has nowhere to go.
    fn redirect_confused_walk(map_instance: &MapInstance, walk: &mut CharacterMovement, rng: &mut fastrand::Rng, tick: u128) -> bool {
        let (from, requested) = (walk.current_position, walk.destination);
        let (x_size, y_size, cells) = (map_instance.x_size(), map_instance.y_size(), map_instance.cells());
        let walkable = walkable_in(cells, x_size);
        let Some((x, y)) = confused_destination((from.x, from.y), (requested.x, requested.y), rng, x_size, y_size, walkable) else {
            return false;
        };
        let path = path_search_client_side_algorithm(x_size, y_size, cells, from.x, from.y, x, y);
        walk.destination = Position { x, y, dir: 0 };
        walk.path = Movement::from_path(path, tick);
        !walk.path.is_empty()
    }

    pub(crate) fn character_movement_iteration(
        server_ref: &Server,
        tick: u128,
        client_notification_sender: &SyncSender<Notification>,
        persistence_event_sender: &SyncSender<PersistenceEvent>,
    ) {
        let mut server_state_mut = server_ref.state_mut();
        if let Some(tasks) = server_ref.pop_movement_task() {
            for task in tasks {
                if let GameEvent::CharacterMove(mut character_movement) = task {
                    // The character may have left since it asked to move.
                    let Some((character, status_rng)) = server_state_mut.character_and_status_rng_mut(character_movement.char_id) else {
                        continue;
                    };
                    if !character.status_effects.can_move() {
                        continue;
                    }
                    if character_movement.cancel_attack {
                        character.clear_attack();
                        character.clear_pending_skill();
                    }
                    let status_snapshot = server_ref.server_service.character_snapshot(character, tick);
                    let speed = status_snapshot.speed();
                    if character_movement.path.last().is_none() {
                        continue;
                    }
                    let new_movement = character_movement.path.last().unwrap();
                    let mut packet_zc_notify_playermove = PacketZcNotifyPlayerMove::new(GlobalConfigService::instance().packetver());

                    let mut move_at = tick + Movement::delay(speed, new_movement.is_diagonal());
                    if let Some(previous_movement) = character.peek_movement() {
                        #[cfg(feature = "debug_movement")]
                        {
                            if tick >= previous_movement.move_at() {
                                info!(
                                    "change path! was {} will {}, move at {}",
                                    previous_movement.position(),
                                    new_movement.position(),
                                    move_at
                                );
                                crate::util::debug::debug_in_game_chat(
                                    client_notification_sender.clone(),
                                    character,
                                    format!(
                                        "change path! was {} will {}, move at {}",
                                        previous_movement.position(),
                                        new_movement.position(),
                                        move_at
                                    ),
                                );
                            } else {
                                server_ref.add_to_next_movement_tick(GameEvent::CharacterMove(character_movement));
                                continue;
                            }
                        }
                        #[cfg(not(feature = "debug_movement"))]
                        {
                            if tick < previous_movement.move_at() {
                                server_ref.add_to_next_movement_tick(GameEvent::CharacterMove(character_movement));
                                continue;
                            }
                        }
                    }
                    // Rolled only once the walk is taken up, not each time it is queued again.
                    if character.status_effects.is_active(StatusEffect::Confuse) {
                        let Some(map_instance) = server_ref.state().get_map_instance_from_character(character) else {
                            continue;
                        };
                        if !Self::redirect_confused_walk(&map_instance, &mut character_movement, status_rng, tick) {
                            continue;
                        }
                        let first_step_is_diagonal = character_movement.path.last().is_some_and(Movement::is_diagonal);
                        move_at = tick + Movement::delay(speed, first_step_is_diagonal);
                    }
                    // Restarting a walk to the same destination re-paths from a stale cell and
                    // stalls the character.
                    let heads_to_same_destination = character.movements().first().is_some_and(|final_movement| {
                        final_movement.position().x == character_movement.destination.x
                            && final_movement.position().y == character_movement.destination.y
                    });
                    if heads_to_same_destination {
                        continue;
                    }
                    server_ref.character_service().end_posture(character);
                    character.set_movement(character_movement.path);
                    character.transition_to_moving();
                    let movement = character.peek_mut_movement().unwrap();
                    movement.set_move_at(move_at);
                    let moved_at = movement.move_at() as u32;
                    packet_zc_notify_playermove.set_move_start_time(moved_at); // todo: time conversion check on client side ???
                    let movement = character_movement.current_position.to_move_data(&character_movement.destination);
                    packet_zc_notify_playermove.set_move_data(movement);
                    packet_zc_notify_playermove.fill_raw();
                    client_notification_sender
                        .send(Notification::Char(CharNotification::new(
                            character.char_id,
                            std::mem::take(packet_zc_notify_playermove.raw_mut()),
                        )))
                        .expect("Failed to send notification event with PacketZcNotifyPlayerMove");
                    let mut packet_zc_notify_move = PacketZcNotifyMove::new(GlobalConfigService::instance().packetver());
                    packet_zc_notify_move.set_move_data(movement);
                    packet_zc_notify_move.set_gid(character.char_id);
                    packet_zc_notify_move.set_move_start_time(moved_at);
                    packet_zc_notify_move.fill_raw();
                    client_notification_sender
                        .send(Notification::Area(AreaNotification::from_character_exclude_self(
                            character,
                            std::mem::take(packet_zc_notify_move.raw_mut()),
                        )))
                        .expect("Failed to send notification event with PacketZcNotifyPlayerMove");
                }
            }
        }

        // If movement not smooth:
        // teleport in front -> server movement faster than client movement
        // teleport back -> server movement slower than client movement
        let mut character_finished_to_move = vec![];
        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.is_moving() && character.status_effects.can_move())
        {
            let status_snapshot = server_ref.server_service.character_snapshot(character, tick);
            let speed = status_snapshot.speed();
            if let Some(movement) = character.peek_movement() {
                if tick >= movement.move_at() {
                    let movement = character.pop_movement().unwrap();
                    #[cfg(feature = "debug_movement")]
                    {
                        let last_move_at = character.last_moved_at;
                        info!(
                            "move {} at {} after {}ms since last move",
                            movement.position(),
                            tick,
                            tick - last_move_at
                        );
                        crate::util::debug::debug_in_game_chat(
                            client_notification_sender.clone(),
                            character,
                            format!(
                                "move {} at {} after {}ms since last move",
                                movement.position(),
                                tick,
                                tick - last_move_at
                            ),
                        );
                    }
                    character.set_last_moved_at(tick);
                    character.update_position(movement.position().x, movement.position().y);
                    let step = server_ref.character_service().on_character_step(character);
                    let speed = if step.walking_changed {
                        server_ref.server_service.character_snapshot(character, tick).speed()
                    } else {
                        speed
                    };
                    let map_ref = server_ref.state().get_map_instance_from_character(character);
                    if let Some(map_ref) = map_ref {
                        if map_ref.is_warp_cell(movement.position().x, movement.position().y) {
                            let warp = map_ref.get_warp_at(movement.position().x, movement.position().y).unwrap();
                            server_ref
                                .server_service
                                .request_warp(warp.dest_map_name.as_str(), warp.to_x, warp.to_y, character.char_id);
                            character.clear_movement();
                            continue;
                        }
                    }
                    #[cfg(feature = "debug_movement")]
                    {
                        if let Some(next_movement) = character.peek_movement() {
                            let next_move_at = tick + Movement::delay(speed, next_movement.is_diagonal());
                            #[cfg(feature = "debug_movement")]
                            {
                                let last_move_at = character.last_moved_at;
                                info!(
                                    "move {} at {} after {}ms since last move, next move will be {} at {}",
                                    movement.position(),
                                    tick,
                                    tick - last_move_at,
                                    next_movement.position(),
                                    next_move_at
                                );
                                crate::util::debug::debug_in_game_chat(
                                    client_notification_sender.clone(),
                                    character,
                                    format!(
                                        "move {} at {} after {}ms since last move, next move will be {} at {}",
                                        movement.position(),
                                        tick,
                                        tick - last_move_at,
                                        next_movement.position(),
                                        next_move_at
                                    ),
                                );
                            }
                            let next_movement = character.peek_mut_movement().unwrap();
                            next_movement.set_move_at(next_move_at);
                        } else {
                            character_finished_to_move.push(character);
                        }
                    }
                    #[cfg(not(feature = "debug_movement"))]
                    {
                        if let Some(next_movement) = character.peek_mut_movement() {
                            let next_move_at = tick + Movement::delay(speed, next_movement.is_diagonal());
                            next_movement.set_move_at(next_move_at);
                        } else {
                            character_finished_to_move.push(character);
                        }
                    }
                }
            }
        }
        for character in character_finished_to_move {
            character.transition_to_idle();
            persistence_event_sender
                .send(SaveCharacterPosition(SavePositionUpdate {
                    account_id: character.account_id,
                    char_id: character.char_id,
                    map_name: character.current_map_name().clone(),
                    x: character.x(),
                    y: character.y(),
                }))
                .expect("Fail to send persistence notification");
        }
    }
}
