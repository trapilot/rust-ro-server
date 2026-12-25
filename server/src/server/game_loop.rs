use std::borrow::Borrow;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use models::enums::skill_enums::SkillEnum;
use packets::packets::{Packet, PacketZcNotifyMove, PacketZcNotifyPlayerMove};

use crate::PersistenceEvent;
use crate::PersistenceEvent::SaveCharacterPosition;
use crate::server::Server;
use crate::server::model::events::client_notification::{AreaNotification, CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterRemoveItems, GameEvent};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::events::persistence_event::SavePositionUpdate;
use crate::server::model::map_item::{ToMapItem, ToMapItemSnapshot};
use crate::server::model::movement::{Movable, Movement};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;

const MOVEMENT_TICK_RATE: u128 = 20;
pub const GAME_TICK_RATE: u128 = 40;

impl Server {
    pub(crate) fn game_loop(server_ref: Arc<Server>) {
        loop {
            if !server_ref.is_alive() {
                break;
            }
            let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
            Self::game_loop_iteration(server_ref.clone().as_ref(), tick);
            let time_spent = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() - tick;
            let sleep_duration = (GAME_TICK_RATE as i128 - time_spent as i128).max(0) as u64;
            if sleep_duration < 5 {
                warn!(
                    "Less than 5 milliseconds of sleep, game loop is too slow - {}ms because game loop took {}ms",
                    sleep_duration, time_spent
                );
            }
            sleep(Duration::from_millis(sleep_duration));
        }
    }

    pub(crate) fn game_loop_iteration(server_ref: &Server, tick: u128) {
        let mut server_state_mut = server_ref.state_mut();

        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.loaded_from_client_side)
        {
            server_ref.server_service.character_remove_expired_bonuses(character, tick);
        }
        if let Some(tasks) = server_ref.pop_task() {
            for task in tasks {
                match task {
                    GameEvent::CharacterLeaveGame((char_id, _atype)) => {
                        server_ref.disconnect_character(char_id);
                    }
                    GameEvent::CharacterJoinGame(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.skill_tree_service().send_skill_tree(character);
                        server_ref
                            .character_service()
                            .load_temporary_bonuses_from_db(server_ref.runtime.as_ref(), character);
                    }
                    GameEvent::CharacterChangeMap(event) => {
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
                            debug!("Skipping event for character {} who is no longer in game", event.char_id);
                            continue;
                        };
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_remove_from_map.char_id
                            );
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
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        character.clear_map_view();
                    }
                    GameEvent::CharacterLoadedFromClientSide(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        character.loaded_from_client_side = true;
                        character.clear_map_view();
                    }
                    GameEvent::CharacterMove(_) => {
                        // handled by dedicated thread
                    }
                    GameEvent::CharacterUpdateLook(character_look) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_look.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_look.char_id
                            );
                            continue;
                        };
                        server_ref.character_service().change_look(character_look, character)
                    }
                    GameEvent::CharacterUpdateZeny(zeny_update) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&zeny_update.char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", zeny_update.char_id);
                            continue;
                        };
                        server_ref
                            .character_service()
                            .update_zeny(server_ref.runtime.as_ref(), zeny_update, character);
                    }
                    GameEvent::CharacterAddItems(add_items) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&add_items.char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", add_items.char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .add_items_in_inventory(server_ref.runtime.as_ref(), add_items, character);
                    }
                    GameEvent::CharacterInitInventory(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .reload_inventory(server_ref.runtime.as_ref(), char_id, character);
                        server_ref.inventory_service().reload_equipped_item_sprites(character);
                        server_ref.character_service().reload_client_side_status(character);
                        server_ref.character_service().reload_client_side_hotkeys(character);
                        server_ref.character_service().reload_client_side_camera_view(character);
                    }
                    GameEvent::CharacterUpdateWeight(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().notify_weight(character);
                    }
                    GameEvent::CharacterUseItem(character_user_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_user_item.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_user_item.char_id
                            );
                            continue;
                        };
                        server_ref
                            .item_service()
                            .use_item(server_ref, server_ref.runtime.as_ref(), character_user_item, character);
                    }
                    GameEvent::CharacterAttack(character_attack) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_attack.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_attack.char_id
                            );
                            continue;
                        };
                        server_ref.character_service().handle_attack_request(character, character_attack);
                    }
                    GameEvent::CharacterEquipItem(character_equip_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_equip_item.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_equip_item.char_id
                            );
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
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
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().reload_client_side_status(character);
                    }
                    GameEvent::CharacterChangeLevel(character_change_level) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_change_level.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_change_level.char_id
                            );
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_change_level.char_id
                            );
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_change_job.char_id
                            );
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_pickup_item.char_id
                            );
                            continue;
                        };
                        let map_instance = server_ref
                            .state()
                            .get_map_instance(character.current_map_name(), character.current_map_instance())
                            .unwrap();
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_update_stat.char_id
                            );
                            continue;
                        };
                        server_ref
                            .character_service()
                            .character_increase_stat(character, character_update_stat);
                    }
                    GameEvent::CharacterSkillUpgrade(character_skill_upgrade) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_skill_upgrade.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_skill_upgrade.char_id
                            );
                            continue;
                        };
                        server_ref
                            .character_service()
                            .allocate_skill_point(character, SkillEnum::from_id(character_skill_upgrade.skill_id as u32));
                    }
                    GameEvent::CharacterDropItem(character_drop_item) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_drop_item.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_drop_item.char_id
                            );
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_remove_items.char_id
                            );
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .character_sell_items(server_ref.runtime.as_ref(), character, character_remove_items);
                    }
                    GameEvent::CharacterResetSkills(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().reset_skills(character, true);
                    }
                    GameEvent::CharacterResetStats(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().reset_stats(character);
                    }
                    GameEvent::CharacterUseSkill(character_use_skill) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&character_use_skill.char_id) else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_use_skill.char_id
                            );
                            continue;
                        };
                        server_ref
                            .server_service
                            .character_start_use_skill(server_ref.state(), character, character_use_skill, tick);
                    }
                    GameEvent::CharacterCancelAttack(char_id) => {
                        if let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) {
                            character.cancel_lockon();
                        }
                    }
                    GameEvent::CharacterDamage(damage) => {
                        if let Some(character) = server_state_mut.characters_mut().get_mut(&damage.target_id) {
                            let died = server_ref.character_service().flinch_on_damage(character, &damage, tick);
                            if died {
                                // TODO: Handle character death - respawn logic, etc.
                            }
                        }
                    }
                    GameEvent::CharacterUpdateSpeed(char_id, speed) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        character.status.set_speed(speed);
                        server_ref.character_service().reload_client_side_status(character);
                    }
                    GameEvent::CharacterHotkeyAdd(char_id, hotkey) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().hotkey_add(character, hotkey);
                    }
                    GameEvent::CharacterHotkeyRemove(char_id, hotkey_index) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().hotkey_remove(character, hotkey_index);
                    }
                    GameEvent::CharacterCameraViewUpdate(char_id, view) => {
                        if let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) {
                            server_ref.character_service().update_camera_view(character, view);
                        }
                    }
                    GameEvent::CharacterRestoreAllHpAndSP(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        let status = StatusService::instance().to_snapshot(&character.status);
                        server_ref
                            .character_service()
                            .update_hp_sp(character, status.max_hp(), status.max_sp());
                    }
                    GameEvent::CharacterSit(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().sit(character);
                    }
                    GameEvent::CharacterStand(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().stand(character);
                    }
                    GameEvent::CharacterCancelMove(char_id) => {
                        let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                            debug!("Skipping event for character {} who is no longer in game", char_id);
                            continue;
                        };
                        server_ref.character_service().cancel_movement(character, tick);
                    }
                    GameEvent::CharacterRequestCardCompositionList(character_request_card_composition_list) => {
                        let Some(character) = server_state_mut
                            .characters_mut()
                            .get_mut(&character_request_card_composition_list.char_id)
                        else {
                            debug!(
                                "Skipping event for character {} who is no longer in game",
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
                            debug!(
                                "Skipping event for character {} who is no longer in game",
                                character_slot_card.char_id
                            );
                            continue;
                        };
                        server_ref
                            .inventory_service()
                            .slot_card(server_ref.runtime(), character, character_slot_card);
                    }
                }
            }
        }
        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.loaded_from_client_side)
        {
            let map_instance = server_ref
                .state()
                .get_map_instance(character.current_map_name(), character.current_map_instance());
            if let Some(map_instance) = map_instance {
                let map_instance_view = map_instance.view();
                server_ref
                    .character_service()
                    .load_units_in_fov(server_ref.state(), character, &map_instance_view);
            }
            server_ref.server_service.character_attack(server_ref.state(), tick, character);
            server_ref
                .server_service
                .character_pending_skill(server_ref.state(), tick, character);
            server_ref.server_service.character_use_skill(server_ref.state(), tick, character);
            server_ref.character_service().regen_hp(character, tick);
            server_ref.character_service().regen_sp(character, tick);
        }
        for (_, map) in server_ref.state().map_instances().iter() {
            for instance in map.iter() {
                let map_name = instance.key().map_name();
                let instance_id = instance.key().map_instance();
                instance.add_to_next_tick(MapEvent::UpdateMobsFov(
                    server_state_mut
                        .characters_mut()
                        .iter()
                        .filter(|(_, character)| {
                            character.current_map_name() == map_name && character.current_map_instance() == instance_id
                        })
                        .map(|(_, character)| character.to_map_item_snapshot())
                        .collect(),
                ));
            }
        }
    }

    pub(crate) fn movement_loop_iteration(
        server_ref: &Server,
        tick: u128,
        client_notification_sender: &SyncSender<Notification>,
        persistence_event_sender: &SyncSender<PersistenceEvent>,
    ) {
        let mut server_state_mut = server_ref.state_mut();
        if let Some(tasks) = server_ref.pop_movement_task() {
            for task in tasks {
                if let GameEvent::CharacterMove(character_movement) = task {
                    let Some(character) = server_state_mut.characters_mut().get_mut(&character_movement.char_id) else {
                        debug!(
                            "Skipping event for character {} who is no longer in game",
                            character_movement.char_id
                        );
                        continue;
                    };
                    if !character.accepts_move_request() {
                        continue;
                    }
                    if character_movement.cancel_attack {
                        character.clear_attack();
                        character.clear_pending_skill();
                    }
                    let status_snapshot = server_ref.server_service.get_status_snapshot(&character.status, tick);
                    let speed = status_snapshot.speed();
                    if character_movement.path.last().is_none() {
                        continue;
                    }
                    let new_movement = character_movement.path.last().unwrap();
                    let mut packet_zc_notify_playermove = PacketZcNotifyPlayerMove::new();

                    let move_at = tick + Movement::delay(speed, new_movement.is_diagonal());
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
                    character.set_movement(character_movement.path);
                    character.transition_to_moving();
                    let movement = character.peek_mut_movement().unwrap();
                    movement.set_move_at(move_at);
                    let moved_at = movement.move_at() as u32;
                    packet_zc_notify_playermove.set_move_start_time(moved_at); // todo: time conversion check on client side ???
                    let movement = character_movement.current_position.to_move_data(&character_movement.destination);
                    packet_zc_notify_playermove.set_move_data(movement.clone());
                    packet_zc_notify_playermove.fill_raw();
                    client_notification_sender
                        .send(Notification::Char(CharNotification::new(
                            character.char_id,
                            std::mem::take(packet_zc_notify_playermove.raw_mut()),
                        )))
                        .unwrap_or_else(|_| error!("Failed to send movement notification to client"));
                    let mut packet_zc_notify_move = PacketZcNotifyMove::new();
                    packet_zc_notify_move.set_move_data(movement);
                    packet_zc_notify_move.set_gid(character.char_id);
                    packet_zc_notify_move.set_move_start_time(moved_at as u32);
                    packet_zc_notify_move.fill_raw();
                    client_notification_sender
                        .send(Notification::Area(AreaNotification::from_character_exclude_self(
                            character,
                            std::mem::take(packet_zc_notify_move.raw_mut()),
                        )))
                        .unwrap_or_else(|_| error!("Failed to send movement notification to client"));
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
            .filter(|(_, character)| character.is_moving())
        {
            let status_snapshot = server_ref.server_service.get_status_snapshot(&character.status, tick);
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
                    let map_ref = server_ref.state().get_map_instance_from_character(character);
                    if let Some(map_ref) = map_ref {
                        if map_ref.is_warp_cell(movement.position().x, movement.position().y) {
                            let warp = map_ref.get_warp_at(movement.position().x, movement.position().y).unwrap();
                            let scheduled = server_ref.server_service.schedule_warp_to_walkable_cell(
                                server_ref.state_mut().as_mut(),
                                warp.dest_map_name.as_str(),
                                warp.to_x,
                                warp.to_y,
                                character.char_id,
                            );
                            if scheduled {
                                character.clear_movement();
                                continue;
                            }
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
                .unwrap_or_else(|_| error!("Failed to send character position to persistence"));
        }
    }

    pub(crate) fn character_movement_loop(
        server_ref: Arc<Server>,
        client_notification_sender_clone: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
    ) {
        loop {
            if !server_ref.is_alive() {
                break;
            }
            let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
            Self::movement_loop_iteration(
                server_ref.as_ref(),
                tick,
                &client_notification_sender_clone,
                &persistence_event_sender,
            );

            let time_spent = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() - tick;
            let sleep_duration = (MOVEMENT_TICK_RATE as i128 - time_spent as i128).max(0) as u64;
            if sleep_duration < 5 {
                warn!(
                    "Movement loop: less than 5 milliseconds of sleep, movement loop is too slow - {}ms because movement loop took {}ms",
                    sleep_duration, time_spent
                );
            }
            sleep(Duration::from_millis(sleep_duration));
        }
    }
}
