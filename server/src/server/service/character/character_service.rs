use std::collections::HashSet;
use std::io;
use std::io::Write;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use configuration::configuration::status_point_reward_between;
use futures::task::Spawn;
use models::enums::EnumWithNumberValue;
use models::enums::action::ActionType;
use models::enums::class::{JOB_BASE_MASK, JobName};
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::effect::Effect;
use models::enums::look::LookType;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusTypes;
use models::status::{KnownSkill, Status, StatusSnapshot};
use models::status_bonus::TemporaryStatusBonuses;
use movement::position::Position;
use packets::packets::{
    Packet, PacketZcAttackRange, PacketZcCameraView, PacketZcItemDisappear, PacketZcItemEntry, PacketZcLongParChange,
    PacketZcMsgStateChange, PacketZcMsgStateChange2, PacketZcNotifyAct, PacketZcNotifyChat, PacketZcNotifyEffect, PacketZcNotifyMove,
    PacketZcNotifyPlayerChat, PacketZcNotifyPlayerMove, PacketZcNotifyStandEntry, PacketZcNotifyVanish, PacketZcNpcAckMapMove,
    PacketZcParChange, PacketZcShortcutKeyListV2, PacketZcSpriteChange, PacketZcStatusChangeAck, PacketZcStatusValues, PacketZcStopMove,
    ShortcutKey,
};
use tokio::runtime::Runtime;

use crate::repository::CharacterRepository;
use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::action::Damage;
use crate::server::model::camera_view::CameraView;
use crate::server::model::db_job::{CharactersSave, DbJobError};
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterAttack, CharacterKillMonster, CharacterLook, CharacterUpdateStat, GameEvent};
use crate::server::model::events::map_event::{MapEvent, MobDropItems};
use crate::server::model::events::persistence_event::PersistenceEvent::SaveCharacterPosition;
use crate::server::model::events::persistence_event::{
    IncreaseSkillLevel, PersistenceEvent, ResetSkills, SavePositionUpdate, StatusUpdate,
};
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map_instance::{MapInstance, MapInstanceKey};
use crate::server::model::map_item::MapItemType;
use crate::server::model::movement::Movable;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::map_instance_view::{FovGrid, FovScratch, MapInstanceView};
use crate::server::state::server::ServerState;
use crate::util::packet::chain_packets;
use crate::util::string::StringUtil;
use crate::util::tick::{get_tick, get_tick_client};

pub struct CharacterService {
    client_notification_sender: SyncSender<Notification>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
    repository: Arc<dyn CharacterRepository + Sync>,
    configuration_service: &'static GlobalConfigService,
    skill_tree_service: SkillTreeService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
    status_service: &'static StatusService,
}

impl CharacterService {
    pub fn new(
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        repository: Arc<dyn CharacterRepository + Sync>,
        configuration_service: &'static GlobalConfigService,
        skill_tree_service: SkillTreeService,
        status_service: &'static StatusService,
        server_task_queue: Arc<TasksQueue<GameEvent>>,
    ) -> Self {
        Self {
            client_notification_sender,
            persistence_event_sender,
            repository,
            configuration_service,
            skill_tree_service,
            server_task_queue,
            status_service,
        }
    }

    pub fn max_weight(&self, character: &Character) -> u32 {
        let base_weight = self.configuration_service.get_job_config(character.status.job).base_weight();
        base_weight + (character.status.str * 300) as u32
    }

    pub fn can_carry_weight(&self, character: &Character, additional_weight: u32) -> bool {
        character
            .weight()
            .checked_add(additional_weight)
            .is_some_and(|total| (self.max_weight(character) as f32 * 0.9) as u32 > total)
    }

    pub fn print(&self, character: &Character) {
        let status_snapshot = self.status_service.to_snapshot(&character.status);
        let mut stdout = io::stdout();
        writeln!(
            stdout,
            "************** {} - {} ****************",
            character.name, character.char_id
        )
        .unwrap();
        writeln!(stdout, "Status:").unwrap();
        writeln!(stdout, "  str: {}", status_snapshot.str()).unwrap();
        writeln!(stdout, "  agi: {}", status_snapshot.agi()).unwrap();
        writeln!(stdout, "  vit: {}", status_snapshot.vit()).unwrap();
        writeln!(stdout, "  int: {}", status_snapshot.int()).unwrap();
        writeln!(stdout, "  dex: {}", status_snapshot.dex()).unwrap();
        writeln!(stdout, "  luk: {}", status_snapshot.luk()).unwrap();
        writeln!(stdout, "  speed: {}", status_snapshot.speed()).unwrap();
        writeln!(stdout, "  hp: {}/{}", status_snapshot.hp(), status_snapshot.max_hp()).unwrap();
        writeln!(stdout, "  sp: {}/{}", status_snapshot.sp(), status_snapshot.max_sp()).unwrap();
        writeln!(stdout, "  zeny: {}", status_snapshot.zeny()).unwrap();
        writeln!(stdout, "  weight: {}/{}", character.weight(), self.max_weight(character)).unwrap();
        writeln!(stdout, "Inventory:").unwrap();
        type PredicateClosure = Box<dyn Fn(&(usize, &InventoryItemModel)) -> bool>;
        let mut inventory_print = |predicate: PredicateClosure| {
            character.inventory_iter().filter(predicate).for_each(|(index, item)| {
                writeln!(
                    stdout,
                    " [{}] {} - {} ({})",
                    index, item.name_english, item.item_id, item.amount
                )
                .unwrap()
            });
        };
        inventory_print(Box::new(|(_, item)| item.item_type().is_consumable()));
        inventory_print(Box::new(|(_, item)| item.item_type().is_equipment()));
        inventory_print(Box::new(|(_, item)| item.item_type().is_etc()));
        writeln!(stdout, "Equipped items:").unwrap();
        character.status.equipped_gears().iter().for_each(|item| {
            writeln!(
                stdout,
                " [{}] - {}  at {:?}",
                item.inventory_index(),
                item.item_id(),
                item.location()
            )
            .unwrap()
        });
        writeln!(stdout, "Equipped weapon:").unwrap();
        character.status.equipped_weapons().iter().for_each(|item| {
            writeln!(
                stdout,
                " [{}] - {} ({:?}) at {:?}",
                item.inventory_index(),
                item.item_id(),
                item.weapon_type(),
                item.location()
            )
            .unwrap()
        });
        stdout.flush().unwrap();
    }

    pub fn change_map(&self, new_map_instance_key: &MapInstanceKey, new_position: Position, character: &mut Character) {
        character.set_current_map_with_key(new_map_instance_key.clone());
        character.movements = vec![];
        let mut packet_zc_npcack_mapmove = PacketZcNpcAckMapMove::new();

        let mut new_current_map: [char; 16] = [0 as char; 16];
        new_map_instance_key.map_name().fill_char_array(new_current_map.as_mut());
        packet_zc_npcack_mapmove.set_map_name(new_current_map);
        packet_zc_npcack_mapmove.set_x_pos(new_position.x as i16);
        packet_zc_npcack_mapmove.set_y_pos(new_position.y as i16);
        packet_zc_npcack_mapmove.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                std::mem::take(packet_zc_npcack_mapmove.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_npcack_mapmove to client"));

        character.update_position(new_position.x, new_position.y);
        character.clear_map_view();
        character.loaded_from_client_side = false;
        self.persistence_event_sender
            .send(SaveCharacterPosition(SavePositionUpdate {
                account_id: character.account_id,
                char_id: character.char_id,
                map_name: new_map_instance_key.map_name().clone(),
                x: character.x(),
                y: character.y(),
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.character_join_map_effect(character);
    }

    pub fn change_look(&self, character_look: CharacterLook, character: &mut Character) {
        let db_column = character.change_look(character_look.look_type, character_look.look_value);
        if let Some(db_column) = db_column {
            self.change_sprite(character, character_look.look_type, character_look.look_value, 0);
            self.persistence_event_sender
                .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                    char_id: character_look.char_id,
                    db_column,
                    value: character_look.look_value as u32,
                }))
                .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        }
    }

    pub fn change_sprite(&self, character: &Character, look_type: LookType, look_value: u16, look_value2: u16) {
        let mut packet_zc_sprite_change = PacketZcSpriteChange::new();
        packet_zc_sprite_change.set_gid(character.char_id);
        packet_zc_sprite_change.set_atype(look_type.value() as u8);
        packet_zc_sprite_change.set_value(look_value);
        packet_zc_sprite_change.set_value2(look_value2);
        packet_zc_sprite_change.fill_raw();
        self.send_area_notification_around_characters(character, packet_zc_sprite_change.raw);
    }

    pub fn send_area_notification_around_characters(&self, character: &Character, packets: Vec<u8>) {
        self.client_notification_sender
            .send(Notification::Area(AreaNotification {
                map_name: character.current_map_name().clone(),
                map_instance_id: character.current_map_instance(),
                range_type: AreaNotificationRangeType::Fov {
                    x: character.x(),
                    y: character.y(),
                    exclude_id: None,
                },
                packet: packets,
            }))
            .unwrap_or_else(|_| error!("Failed to send notification send_area_notification_around_characters to client"));
    }

    pub fn send_public_chat(&self, character: &Character, line: &str) {
        let msg = format!("{line}\0");
        let mut notify_chat = PacketZcNotifyChat::new();
        notify_chat.set_gid(character.char_id);
        notify_chat.set_packet_length((8 + msg.len()) as i16);
        notify_chat.set_msg(msg.clone());
        notify_chat.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification {
                map_name: character.current_map_name().clone(),
                map_instance_id: character.current_map_instance(),
                range_type: AreaNotificationRangeType::Fov {
                    x: character.x(),
                    y: character.y(),
                    exclude_id: Some(character.char_id),
                },
                packet: notify_chat.raw,
            }))
            .unwrap_or_else(|_| error!("Failed to send ZC_NOTIFY_CHAT to area"));
        let mut notify_player_chat = PacketZcNotifyPlayerChat::new();
        notify_player_chat.set_packet_length((4 + msg.len()) as i16);
        notify_player_chat.set_msg(msg);
        notify_player_chat.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                notify_player_chat.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send ZC_NOTIFY_PLAYERCHAT to sender"));
    }

    pub fn prepare_script_zeny(&self, character: &Character, target: u32) -> Option<i32> {
        let Ok(target) = i32::try_from(target) else {
            warn!(
                "Script tried to set zeny of char {} to {target}, above the maximum",
                character.char_id
            );
            return None;
        };
        let Ok(delta) = i32::try_from(target as i64 - character.get_zeny() as i64) else {
            warn!("Script zeny change of char {} does not fit a single write", character.char_id);
            return None;
        };
        Some(delta)
    }

    pub fn apply_script_zeny(&self, character: &mut Character, delta: i32, result: Result<Option<i32>, DbJobError>) {
        match result {
            Ok(Some(zeny)) => {
                character.change_zeny(zeny as u32);
                self.client_notification_sender
                    .send(Notification::Char(CharNotification::new(
                        character.char_id,
                        zeny_change_packet(character.get_zeny()),
                    )))
                    .unwrap_or_else(|_| error!("Failed to send notification packet_zc_longpar_change(update zeny) to client"));
            }
            Ok(None) => warn!(
                "Script zeny change of {delta} refused for char {}: not enough zeny",
                character.char_id
            ),
            Err(err) => warn!("Script zeny change of char {} failed: {err}", character.char_id),
        }
    }

    #[cfg(test)]
    pub(crate) fn repository(&self) -> &Arc<dyn CharacterRepository + Sync> {
        &self.repository
    }

    pub fn update_hp_sp(&self, character: &mut Character, hp: u32, sp: u32) {
        character.status.set_hp(hp);
        character.status.set_sp(sp);
        let mut packet_status_hp_change = PacketZcParChange::new();
        packet_status_hp_change.set_var_id(StatusTypes::Hp.value() as u16);
        packet_status_hp_change.set_count(hp as i32);
        packet_status_hp_change.fill_raw();
        let mut packet_status_sp_change = PacketZcParChange::new();
        packet_status_sp_change.set_var_id(StatusTypes::Sp.value() as u16);
        packet_status_sp_change.set_count(sp as i32);
        packet_status_sp_change.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                chain_packets(vec![&packet_status_hp_change, &packet_status_sp_change]),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_status_change(status update) to client"));
    }

    /// Apply damage to character and send HP update. Returns true if character died.
    /// TODO damage should be an enum we should now attack kind (physical, magic, range, etc) and element
    pub fn take_damage(&self, character: &mut Character, damage: u32) -> bool {
        let current_hp = character.status.hp();
        // TODO this is very simplistic, we should use status snapshot to calculate actual damage
        let new_hp = if damage >= current_hp { 0 } else { current_hp - damage };
        character.status.set_hp(new_hp);

        let mut packet_hp_change = PacketZcParChange::new();
        packet_hp_change.set_var_id(StatusTypes::Hp.value() as u16);
        packet_hp_change.set_count(new_hp as i32);
        packet_hp_change.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                chain_packets(vec![&packet_hp_change]),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_status_change(damage) to client"));

        new_hp == 0
    }

    pub fn sit(&self, character: &mut Character, tick: u128) {
        if !character.is_idle() {
            return;
        }
        if character.is_moving() {
            self.stop_at_nearest_cell(character, tick);
        }
        if !character.transition_to_sitting() {
            return;
        }
        let mut packet_zc_msg_state_change = PacketZcMsgStateChange2::new();
        packet_zc_msg_state_change.set_aid(character.char_id);
        packet_zc_msg_state_change.set_index(ClientEffectIcon::Sit as i16);
        packet_zc_msg_state_change.set_remain_ms(9999);
        packet_zc_msg_state_change.set_state(true);
        packet_zc_msg_state_change.fill_raw();
        let mut packet_zc_notify_act3 = PacketZcNotifyAct::new();
        packet_zc_notify_act3.set_target_gid(character.char_id);
        packet_zc_notify_act3.set_action(ActionType::Sit.value() as u8);
        packet_zc_notify_act3.set_gid(character.char_id);
        packet_zc_notify_act3.set_start_time(get_tick_client());
        packet_zc_notify_act3.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                std::mem::take(packet_zc_msg_state_change.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification PacketZcMsgStateChange2(sit) to client"));
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::from_character(
                character,
                std::mem::take(packet_zc_notify_act3.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification PacketZcNotifyAct(sit) to area"));
    }

    pub fn stand(&self, character: &mut Character) {
        if !character.transition_to_standing() {
            return;
        }
        let mut packet_zc_msg_state_change = PacketZcMsgStateChange::new();
        packet_zc_msg_state_change.set_aid(character.char_id);
        packet_zc_msg_state_change.set_index(ClientEffectIcon::Sit as i16);
        packet_zc_msg_state_change.set_state(false);
        packet_zc_msg_state_change.fill_raw();
        let mut packet_zc_notify_act3 = PacketZcNotifyAct::new();
        packet_zc_notify_act3.set_target_gid(character.char_id);
        packet_zc_notify_act3.set_action(ActionType::Stand.value() as u8);
        packet_zc_notify_act3.set_gid(character.char_id);
        packet_zc_notify_act3.set_start_time(get_tick_client());
        packet_zc_notify_act3.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                std::mem::take(packet_zc_msg_state_change.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification PacketZcMsgStateChange(stand) to client"));
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::from_character(
                character,
                std::mem::take(packet_zc_notify_act3.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification PacketZcNotifyAct(stand) to area"));
    }

    pub fn regen_hp(&self, character: &mut Character, tick: u128) {
        if character.is_dead() || character.status.hp == 0 {
            return;
        }
        let delay = if character.is_sitting() { 3000 } else { 6000 };
        if tick <= character.last_moved_at
            || tick - character.last_moved_at < delay
            || tick <= character.last_regen_hp_at
            || tick - character.last_regen_hp_at < delay
        {
            return;
        }
        let character_status = self.status_service.to_snapshot_cached(&character.status, tick);
        if character.status.hp < character_status.max_hp() {
            let hp_regen = self.status_service.character_regen_hp(&character_status);
            let hp = (character.status.hp + hp_regen).min(character_status.max_hp());
            character.status.set_hp(hp);
            character.last_regen_hp_at = tick;
            let mut packet_status_hp_change = PacketZcParChange::new();
            packet_status_hp_change.set_var_id(StatusTypes::Hp.value() as u16);
            packet_status_hp_change.set_count(hp as i32);
            packet_status_hp_change.fill_raw();
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    chain_packets(vec![&packet_status_hp_change]),
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_status_change(hp regen) to client"));
        }
    }

    pub fn regen_sp(&self, character: &mut Character, tick: u128) {
        if character.is_dead() {
            return;
        }
        let delay = if character.is_sitting() { 4000 } else { 8000 };
        if tick <= character.last_moved_at
            || tick - character.last_moved_at < delay
            || tick <= character.last_regen_sp_at
            || tick - character.last_regen_sp_at < delay
        {
            return;
        }
        let character_status = self.status_service.to_snapshot_cached(&character.status, tick);
        if character.status.sp < character_status.max_sp() {
            let sp_regen = self.status_service.character_regen_sp(&character_status);
            let sp = (character.status.sp + sp_regen).min(character_status.max_sp());
            character.status.set_sp(sp);
            character.last_regen_sp_at = tick;
            let mut packet_status_sp_change = PacketZcParChange::new();
            packet_status_sp_change.set_var_id(StatusTypes::Sp.value() as u16);
            packet_status_sp_change.set_count(sp as i32);
            packet_status_sp_change.fill_raw();
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    chain_packets(vec![&packet_status_sp_change]),
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_status_change(sp regen) to client"));
        }
    }

    pub fn build_characters_save(&self, characters: &[&Character], tick: u128) -> CharactersSave {
        CharactersSave {
            statuses: characters.iter().map(|c| c.status.clone()).collect(),
            snapshots: characters
                .iter()
                .map(|c| self.status_service.to_snapshot_cached(&c.status, tick))
                .collect(),
            char_ids: characters.iter().map(|c| c.char_id as i32).collect(),
            xs: characters.iter().map(|c| c.x() as i16).collect(),
            ys: characters.iter().map(|c| c.y() as i16).collect(),
            maps: characters
                .iter()
                .map(|c| c.map_instance_key.map_without_ext().chars().take(11).collect())
                .collect(),
            temporary_bonuses: characters
                .iter()
                .map(|c| (c.char_id, c.account_id, c.status.temporary_bonuses.clone()))
                .collect(),
        }
    }

    pub async fn write_characters_save(&self, save: CharactersSave) -> Result<(), sqlx::Error> {
        write_characters_save(self.repository.as_ref(), save).await
    }

    pub fn notify_weight(&self, character: &Character) {
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                self.weight_update_packets(character),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification notify_weight to client"));
    }

    pub fn apply_temporary_bonuses_loaded(&self, character: &mut Character, result: Result<TemporaryStatusBonuses, DbJobError>) {
        match result {
            Ok(loaded_bonuses) => {
                for bonus in loaded_bonuses.iter() {
                    character.status.temporary_bonuses.add(*bonus);
                }
            }
            Err(e) => {
                error!("Failed to load temporary bonuses for character {}: {:?}", character.char_id, e);
            }
        }
    }

    fn weight_update_packets(&self, character: &Character) -> Vec<u8> {
        let mut packet_weight = PacketZcParChange::new();
        packet_weight.set_var_id(StatusTypes::Weight.value() as u16);
        packet_weight.set_count(character.weight() as i32);
        packet_weight.fill_raw();
        let mut packet_max_weight = PacketZcParChange::new();
        packet_max_weight.set_var_id(StatusTypes::MaxWeight.value() as u16);
        packet_max_weight.set_count(self.max_weight(character) as i32);
        packet_max_weight.fill_raw();
        chain_packets(vec![&packet_weight, &packet_max_weight])
    }

    pub fn update_base_level(&self, character: &mut Character, maybe_new_base_level: Option<u32>, maybe_level_delta: Option<i32>) -> i32 {
        let old_base_level = character.status.base_level;
        let new_base_level = if let Some(new_base_level) = maybe_new_base_level {
            new_base_level.min(self.configuration_service.config().game.max_base_level).max(1)
        } else if let Some(add_level) = maybe_level_delta {
            ((old_base_level as i32)
                .saturating_add(add_level)
                .min(self.configuration_service.config().game.max_base_level as i32)
                .max(1)) as u32
        } else {
            old_base_level
        };
        character.status.base_level = new_base_level;
        self.update_status_point(
            character,
            (character.status.status_point as i32 + self.calculate_status_point_delta(old_base_level, new_base_level)).max(0) as u32,
        );
        if self.should_reset_stats(character) {
            self.reset_stats(character);
        }
        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::BaseLevel, new_base_level);
        let mut packet_zc_notify_effect = PacketZcNotifyEffect::new();
        packet_zc_notify_effect.set_effect_id(Effect::BaseLevelUp.value() as i32);
        packet_zc_notify_effect.set_aid(character.char_id);
        packet_zc_notify_effect.fill_raw();
        self.send_area_notification_around_characters(character, packet_zc_notify_effect.raw);
        new_base_level as i32 - old_base_level as i32
    }

    pub fn get_job_level_max(&self, character: &mut Character) -> u32 {
        self.configuration_service
            .get_job_config(character.status.job)
            .job_level()
            .max_job_level() as u32
    }

    pub fn update_job_level(&self, character: &mut Character, maybe_new_base_level: Option<u32>, maybe_level_delta: Option<i32>) -> i32 {
        let old_job_level = character.status.job_level;
        let new_job_level = if let Some(new_job_level) = maybe_new_base_level {
            new_job_level.min(self.get_job_level_max(character)).max(1)
        } else if let Some(add_level) = maybe_level_delta {
            ((old_job_level as i32)
                .saturating_add(add_level)
                .min(self.get_job_level_max(character) as i32)
                .max(1)) as u32
        } else {
            old_job_level
        };
        character.status.job_level = new_job_level;
        if new_job_level > old_job_level {
            self.update_skill_point(character, character.status.skill_point + new_job_level - old_job_level, true);
        } else if old_job_level > new_job_level {
            let skill_points = if self.should_reset_skills(character) {
                self.reset_skills(character, false);
                Self::skill_point(character)
            } else {
                (character.status.skill_point as i32 - (old_job_level as i32 - new_job_level as i32)) as u32
            };
            self.update_skill_point(character, skill_points, true);
        }
        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::JobLevel, new_job_level);
        self.send_status_update(
            character.char_id,
            StatusTypes::NextJobExp,
            self.next_job_level_required_exp(&character.status) as i32,
        );
        let mut packet_zc_notify_effect = PacketZcNotifyEffect::new();
        packet_zc_notify_effect.set_effect_id(Effect::JobLevelUp.value() as i32);
        packet_zc_notify_effect.set_aid(character.char_id);
        packet_zc_notify_effect.fill_raw();
        self.send_area_notification_around_characters(character, packet_zc_notify_effect.raw);
        new_job_level as i32 - old_job_level as i32
    }

    pub fn change_job(&self, character: &mut Character, job: JobName, should_reset_skills: bool) {
        character.status.job = job.value() as u32;
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "class".to_string(),
                value: character.status.job,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.change_sprite(character, LookType::Job, character.status.job as u16, 0);
        if should_reset_skills {
            let skill_point = Self::skill_point(character);
            self.reset_skills(character, false);
            self.update_skill_point(character, skill_point, true);
        } else {
            character.status.job_level = 1;
            self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::JobLevel, character.status.job_level);
            self.skill_tree_service.send_skill_tree(character);
        }
    }

    fn skill_point(character: &mut Character) -> u32 {
        let job = JobName::from_value(character.status.job as usize);
        if job.is_first_class() {
            9 + character.status.job_level - 1
        } else if job.is_second_class() || job.is_rebirth() {
            9 + 49 + character.status.job_level - 1
        } else {
            character.status.job_level - 1
        }
    }

    pub fn get_allocated_skills_point(&self, character: &Character) -> u8 {
        let mut count = 0;
        character.status.known_skills.iter().for_each(|skill| {
            if !skill.value.is_platinium() {
                count += skill.level;
            }
        });
        count
    }

    pub fn get_status_point_count_for_level(&self, character: &Character) -> u32 {
        let status_point_count: u32 = if JobName::from_value(character.status.job as usize).is_rebirth() {
            100
        } else {
            48
        };
        status_point_count + self.calculate_status_point_delta(1, character.status.base_level) as u32
    }

    pub fn get_skill_point_count_for_level(&self, character: &Character) -> u8 {
        let job = JobName::from_value(character.status.job as usize);
        let mut skill_points = (character.status.job_level as i32 - 1).max(0) as u8;
        if job.is_second_class() {
            let first_class_job = JobName::from_mask(job.mask() & JOB_BASE_MASK, true).unwrap();
            let first_class_job_config = self.configuration_service.get_job_config(first_class_job.value() as u32);
            skill_points += first_class_job_config.job_level().max_job_level() - 1;
        }
        if !job.is_novice() {
            skill_points += 9;
        }
        skill_points
    }

    pub fn get_spent_status_point(&self, character: &Character) -> u32 {
        let mut status_point_count: u32 = 0;
        status_point_count += self.stat_raising_cost(character.status.str, "str");
        status_point_count += self.stat_raising_cost(character.status.dex, "dex");
        status_point_count += self.stat_raising_cost(character.status.agi, "agi");
        status_point_count += self.stat_raising_cost(character.status.int, "int");
        status_point_count += self.stat_raising_cost(character.status.vit, "vit");
        status_point_count += self.stat_raising_cost(character.status.luk, "luk");
        status_point_count
    }

    fn stat_raising_cost(&self, stat: u16, stat_name: &str) -> u32 {
        let mut status_point_count: u32 = 0;
        for i in 2..=stat {
            status_point_count += self.stat_raising_cost_for_next_level(i, stat_name)
        }
        status_point_count
    }

    fn stat_raising_cost_for_next_level(&self, level: u16, stat_name: &str) -> u32 {
        self.configuration_service
            .config()
            .game
            .status_point_raising_cost
            .iter()
            .find(|status_point_raising_cost| status_point_raising_cost.level_min <= level && level <= status_point_raising_cost.level_max)
            .map(|status_point_raising_cost| status_point_raising_cost.raising_cost as u32)
            .unwrap_or_else(|| {
                warn!("No status point cost defined for {} level {}", level, stat_name);
                1000
            })
    }

    pub fn update_status_point(&self, character: &mut Character, status_point: u32) {
        character.status.status_point = status_point;
        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::StatusPoint, character.status.status_point);
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
    }

    pub fn update_skill_point(&self, character: &mut Character, skill_point: u32, should_persist: bool) {
        character.status.skill_point = skill_point;
        if should_persist {
            self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::SkillPoint, character.status.skill_point);
        }
    }

    pub fn stat_value(&self, status: &Status, status_type: &StatusTypes) -> u16 {
        match status_type {
            StatusTypes::Str => status.str,
            StatusTypes::Agi => status.agi,
            StatusTypes::Vit => status.vit,
            StatusTypes::Int => status.int,
            StatusTypes::Dex => status.dex,
            StatusTypes::Luk => status.luk,
            _ => {
                error!("Can't read stat of type {:?}, not handled yet!", status_type);
                0
            }
        }
    }

    pub fn stat_mut<'a>(&'a self, status: &'a mut Status, status_type: &StatusTypes) -> Option<&'a mut u16> {
        match status_type {
            StatusTypes::Str => Some(&mut status.str),
            StatusTypes::Agi => Some(&mut status.agi),
            StatusTypes::Vit => Some(&mut status.vit),
            StatusTypes::Int => Some(&mut status.int),
            StatusTypes::Dex => Some(&mut status.dex),
            StatusTypes::Luk => Some(&mut status.luk),
            _ => None,
        }
    }

    pub fn allocate_status_point(&self, character: &mut Character, status_type: StatusTypes, value_to_add: u16) -> bool {
        if value_to_add == 0 {
            return false;
        }
        let Some(db_column) = status_type.to_column().map(str::to_string) else {
            return false;
        };
        let status_point = character.status.status_point;
        let Some(stat) = self.stat_mut(&mut character.status, &status_type) else {
            return false;
        };
        if *stat + value_to_add > self.configuration_service.config().game.max_stat_level {
            return false;
        }
        // With this calculation method, when value_to_add is > 1, like 10 and there is
        // in theory enough status point available to add 3 points to the stat,
        // stat won't be updated at all
        let mut raising_cost = 0;
        for i in 1..=value_to_add {
            raising_cost += self.stat_raising_cost_for_next_level(*stat + i - 1, format!("{status_type:?}").as_str());
        }
        if status_point < raising_cost {
            return false;
        }
        *stat += value_to_add;
        let value = *stat as u32;
        character.status.status_point -= raising_cost;
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column,
                value,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "status_point".to_string(),
                value: character.status.status_point,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
        true
    }

    pub fn allocate_skill_point(&self, character: &mut Character, skill: SkillEnum) -> bool {
        let skill_point = character.status.skill_point;
        if skill_point < 1 {
            return false;
        }
        // Skill to allocate point to is not available in skill tree
        if !self.skill_tree_service.skill_tree(character).iter().any(|s| s.value == skill) {
            return false;
        }
        let current_level = character
            .status
            .known_skills
            .iter()
            .find(|s| s.value == skill)
            .map_or(0, |s| s.level);
        if skills::skill_enums::to_object(skill, current_level.saturating_add(1)).is_none() {
            return false;
        }
        character.status.skill_point -= 1;
        let increased_skill;
        if let Some(skill) = character.status.known_skills.iter_mut().find(|s| s.value == skill) {
            skill.level += 1;
            increased_skill = *skill;
        } else {
            increased_skill = KnownSkill { value: skill, level: 1 };
            character.status.known_skills.push(increased_skill)
        }
        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::SkillPoint, character.status.skill_point);
        self.persistence_event_sender
            .send(PersistenceEvent::IncreaseSkillLevel(IncreaseSkillLevel {
                char_id: character.char_id as i32,
                skill: increased_skill.value,
                increment: 1,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.skill_tree_service.send_skill_tree(character);
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
        true
    }

    pub fn gain_base_exp(&self, character: &mut Character, gain_exp: u32) {
        let mut gained_level = 0;
        let mut gain_exp = (gain_exp as f32 * self.configuration_service.config().game.base_exp_rate).ceil() as u32;
        let mut status_copy = Status::default();
        status_copy.base_exp = character.status.base_exp;
        status_copy.base_level = character.status.base_level;
        loop {
            let next_level_requirement = self.next_base_level_required_exp(&status_copy);
            if next_level_requirement == u32::MAX {
                character.status.base_exp = 0;
                gain_exp = 0;
                break;
            }
            // Currently multi leveling is allowed, so if gained exp permit to level up...
            if status_copy.base_exp + gain_exp >= next_level_requirement {
                gained_level += 1;
                // ... we gain new level...
                status_copy.base_level += 1;
                // ... removing from gained exp, the amount spent to level up...
                gain_exp = status_copy.base_exp + gain_exp - next_level_requirement;
                status_copy.base_exp = 0;
            } else {
                // ... until there not enough exp point to reach new level
                break;
            }
        }
        if gained_level > 0 {
            self.update_base_level(character, None, Some(gained_level));
        }
        character.status.base_exp = status_copy.base_exp + gain_exp;
        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::BaseExp, character.status.base_exp);
    }

    pub fn gain_job_exp(&self, character: &mut Character, gain_exp: u32) {
        let mut gained_level = 0;
        let mut gain_exp = (gain_exp as f32 * self.configuration_service.config().game.job_exp_rate).ceil() as u32;
        let mut status_copy = Status::default();
        status_copy.job_exp = character.status.job_exp;
        status_copy.job = character.status.job;
        status_copy.job_level = character.status.job_level;
        loop {
            let next_level_requirement = self.next_job_level_required_exp(&status_copy);
            if next_level_requirement == u32::MAX {
                character.status.job_exp = 0;
                gain_exp = 0;
                break;
            }
            // Currently multi leveling is allowed, so if gained exp permit to level up...
            if status_copy.job_exp + gain_exp >= next_level_requirement {
                gained_level += 1;
                // ... we gain new level...
                status_copy.job_level += 1;
                // ... removing from gained exp, the amount spent to level up...
                gain_exp = status_copy.job_exp + gain_exp - next_level_requirement;
                status_copy.job_exp = 0;
            } else {
                // ... until there not enough exp point to reach new level
                break;
            }
        }
        if gained_level > 0 {
            self.update_job_level(character, None, Some(gained_level));
        }
        character.status.job_exp = status_copy.job_exp + gain_exp;

        self.send_status_update_and_defer_db_update(character.char_id, StatusTypes::JobExp, character.status.job_exp);
    }

    pub fn calculate_status_point_delta(&self, from_level: u32, to_level: u32) -> i32 {
        status_point_reward_between(
            &self.configuration_service.config().game.status_point_rewards,
            from_level,
            to_level,
        )
    }

    pub fn reset_stats(&self, character: &mut Character) {
        character.status.str = 1;
        character.status.dex = 1;
        character.status.agi = 1;
        character.status.vit = 1;
        character.status.int = 1;
        character.status.luk = 1;
        self.update_status_point(
            character,
            self.get_status_point_count_for_level(character) - self.get_spent_status_point(character),
        );
        for (column_name, _) in &[
            ("str", StatusTypes::Str.value() as u16),
            ("agi", StatusTypes::Agi.value() as u16),
            ("dex", StatusTypes::Dex.value() as u16),
            ("vit", StatusTypes::Vit.value() as u16),
            ("int", StatusTypes::Int.value() as u16),
            ("luk", StatusTypes::Luk.value() as u16),
        ] {
            self.persistence_event_sender
                .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                    char_id: character.char_id,
                    db_column: column_name.to_string(),
                    value: 1,
                }))
                .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        }
    }

    pub fn reset_skills(&self, character: &mut Character, should_persist_skill_points: bool) {
        let skill_points = self.get_allocated_skills_point(character);
        let skills_to_reset: Vec<i32> = character
            .status
            .known_skills
            .iter()
            .filter(|skill| !skill.value.is_platinium())
            .map(|skill| skill.value.id() as i32)
            .collect();
        character.status.known_skills.retain(|skill| skill.value.is_platinium());

        self.update_skill_point(character, skill_points as u32, should_persist_skill_points);
        self.persistence_event_sender
            .send(PersistenceEvent::ResetSkills(ResetSkills {
                char_id: character.char_id as i32,
                skills: skills_to_reset,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.skill_tree_service.send_skill_tree(character);
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
    }

    pub fn should_reset_stats(&self, character: &Character) -> bool {
        self.get_spent_status_point(character) > self.get_status_point_count_for_level(character)
    }

    pub fn should_reset_skills(&self, character: &Character) -> bool {
        self.get_allocated_skills_point(character) + character.status.skill_point as u8 > self.get_skill_point_count_for_level(character)
    }

    pub fn next_base_level_required_exp(&self, status: &Status) -> u32 {
        let exp = if JobName::from_value(status.job as usize).is_rebirth() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .base_next_level_requirement
                .transcendent
        } else {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .base_next_level_requirement
                .normal
        };
        if status.base_level > exp.len() as u32 {
            // TODO: define a formula in configuration for infinite leveling, which increase
            // leveling curve, level after level. For now disable exp gain when
            // nothing is defined
            u32::MAX
        } else {
            *exp.get((status.base_level - 1) as usize).unwrap()
        }
    }

    pub fn next_job_level_required_exp(&self, status: &Status) -> u32 {
        let job_name = JobName::from_value(status.job as usize);
        let empty_exp = vec![];
        let exp = if job_name.is_taekwon() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .job_next_level_requirement
                .taekwon_class
        } else if job_name.is_gunslinger_ninja() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .job_next_level_requirement
                .gunslinger_class
        } else if job_name.is_rebirth() {
            if job_name.is_novice() {
                &self
                    .configuration_service
                    .config()
                    .game
                    .exp_requirements
                    .job_next_level_requirement
                    .transcended_novice
            } else if job_name.is_first_class() {
                &self
                    .configuration_service
                    .config()
                    .game
                    .exp_requirements
                    .job_next_level_requirement
                    .transcended_first_class
            } else if job_name.is_second_class() {
                &self
                    .configuration_service
                    .config()
                    .game
                    .exp_requirements
                    .job_next_level_requirement
                    .transcended_second_class
            } else {
                &empty_exp
            }
        } else if job_name.is_novice() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .job_next_level_requirement
                .novice
        } else if job_name.is_first_class() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .job_next_level_requirement
                .first_class
        } else if job_name.is_second_class() {
            &self
                .configuration_service
                .config()
                .game
                .exp_requirements
                .job_next_level_requirement
                .second_class
        } else {
            &empty_exp
        };

        if status.job_level > exp.len() as u32 {
            // TODO: define a formula in configuration for infinite leveling, which increase
            // leveling curve, level after level. For now disable exp gain when
            // nothing is defined
            u32::MAX
        } else {
            *exp.get((status.job_level - 1) as usize).unwrap()
        }
    }

    pub fn reload_client_side_status(&self, character: &Character) {
        info!("reload_client_side_status {}", character.char_id);
        let character_status = self.status_service.to_snapshot(&character.status);
        info!(
            "character {} stats | base lvl {} job lvl {} job {} | base STR {} AGI {} VIT {} INT {} DEX {} LUK {} | bonus STR {} AGI {} VIT {} INT {} DEX {} LUK {} | atk {}/{} matk {}-{} def {} mdef {} hit {} flee {} crit {:.1} aspd {:.2} | hp {}/{} sp {}/{}",
            character.char_id,
            character.status.base_level,
            character.status.job_level,
            character.status.job,
            character_status.base_str(),
            character_status.base_agi(),
            character_status.base_vit(),
            character_status.base_int(),
            character_status.base_dex(),
            character_status.base_luk(),
            character_status.bonus_str(),
            character_status.bonus_agi(),
            character_status.bonus_vit(),
            character_status.bonus_int(),
            character_status.bonus_dex(),
            character_status.bonus_luk(),
            character_status.atk_left_side(),
            character_status.atk_right_side(),
            character_status.matk_min(),
            character_status.matk_max(),
            character_status.def(),
            character_status.mdef(),
            character_status.hit(),
            character_status.flee(),
            character_status.crit(),
            character_status.aspd(),
            character_status.hp(),
            character_status.max_hp(),
            character_status.sp(),
            character_status.max_sp(),
        );
        let mut packet_str = PacketZcStatusValues::new();
        packet_str.set_status_type(StatusTypes::Str.value() as u32);
        packet_str.set_default_status(character_status.base_str() as i32);
        packet_str.set_plus_status(character_status.bonus_str() as i32);
        packet_str.fill_raw();
        let mut packet_agi = PacketZcStatusValues::new();
        packet_agi.set_status_type(StatusTypes::Agi.value() as u32);
        packet_agi.set_default_status(character_status.base_agi() as i32);
        packet_agi.set_plus_status(character_status.bonus_agi() as i32);
        packet_agi.fill_raw();
        let mut packet_dex = PacketZcStatusValues::new();
        packet_dex.set_status_type(StatusTypes::Dex.value() as u32);
        packet_dex.set_default_status(character_status.base_dex() as i32);
        packet_dex.set_plus_status(character_status.bonus_dex() as i32);
        packet_dex.fill_raw();
        let mut packet_int = PacketZcStatusValues::new();
        packet_int.set_status_type(StatusTypes::Int.value() as u32);
        packet_int.set_default_status(character_status.base_int() as i32);
        packet_int.set_plus_status(character_status.bonus_int() as i32);
        packet_int.fill_raw();
        let mut packet_vit = PacketZcStatusValues::new();
        packet_vit.set_status_type(StatusTypes::Vit.value() as u32);
        packet_vit.set_default_status(character_status.base_vit() as i32);
        packet_vit.set_plus_status(character_status.bonus_vit() as i32);
        packet_vit.fill_raw();
        let mut packet_luk = PacketZcStatusValues::new();
        packet_luk.set_status_type(StatusTypes::Luk.value() as u32);
        packet_luk.set_default_status(character_status.base_luk() as i32);
        packet_luk.set_plus_status(character_status.bonus_luk() as i32);
        packet_luk.fill_raw();
        let mut packet_str_increase_cost = PacketZcParChange::new();
        packet_str_increase_cost.set_var_id(StatusTypes::StrNextLevelIncreaseCost.value() as u16);
        packet_str_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.str, "str") as i32);
        packet_str_increase_cost.fill_raw();
        let mut packet_agi_increase_cost = PacketZcParChange::new();
        packet_agi_increase_cost.set_var_id(StatusTypes::AgiNextLevelIncreaseCost.value() as u16);
        packet_agi_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.agi, "agi") as i32);
        packet_agi_increase_cost.fill_raw();
        let mut packet_dex_increase_cost = PacketZcParChange::new();
        packet_dex_increase_cost.set_var_id(StatusTypes::DexNextLevelIncreaseCost.value() as u16);
        packet_dex_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.dex, "dex") as i32);
        packet_dex_increase_cost.fill_raw();
        let mut packet_vit_increase_cost = PacketZcParChange::new();
        packet_vit_increase_cost.set_var_id(StatusTypes::VitNextLevelIncreaseCost.value() as u16);
        packet_vit_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.vit, "vit") as i32);
        packet_vit_increase_cost.fill_raw();
        let mut packet_int_increase_cost = PacketZcParChange::new();
        packet_int_increase_cost.set_var_id(StatusTypes::IntNextLevelIncreaseCost.value() as u16);
        packet_int_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.int, "int") as i32);
        packet_int_increase_cost.fill_raw();
        let mut packet_luk_increase_cost = PacketZcParChange::new();
        packet_luk_increase_cost.set_var_id(StatusTypes::LukNextLevelIncreaseCost.value() as u16);
        packet_luk_increase_cost.set_count(self.stat_raising_cost_for_next_level(character.status.luk, "luk") as i32);
        packet_luk_increase_cost.fill_raw();
        let mut packet_status_point = PacketZcParChange::new();
        packet_status_point.set_var_id(StatusTypes::StatusPoint.value() as u16);
        packet_status_point.set_count(character.status.status_point as i32);
        packet_status_point.fill_raw();
        let mut packet_skill_point = PacketZcParChange::new();
        packet_skill_point.set_var_id(StatusTypes::SkillPoint.value() as u16);
        packet_skill_point.set_count(character.status.skill_point as i32);
        packet_skill_point.fill_raw();

        let mut packet_hit = PacketZcParChange::new();
        packet_hit.set_var_id(StatusTypes::Hit.value() as u16);
        packet_hit.set_count(character_status.hit() as i32);
        packet_hit.fill_raw();
        let mut packet_flee = PacketZcParChange::new();
        packet_flee.set_var_id(StatusTypes::Flee1.value() as u16);
        packet_flee.set_count(character_status.flee() as i32);
        packet_flee.fill_raw();
        let mut packet_aspd = PacketZcParChange::new();
        packet_aspd.set_var_id(StatusTypes::Aspd.value() as u16);
        let aspd = character_status.aspd();
        packet_aspd.set_count(StatusService::instance().client_aspd(aspd));
        packet_aspd.fill_raw();
        let mut packet_atk = PacketZcParChange::new();
        packet_atk.set_var_id(StatusTypes::Atk1.value() as u16);
        packet_atk.set_count(character_status.atk_left_side());
        packet_atk.fill_raw();
        let mut packet_atk2 = PacketZcParChange::new();
        packet_atk2.set_var_id(StatusTypes::Atk2.value() as u16);
        packet_atk2.set_count(character_status.atk_right_side());
        packet_atk2.fill_raw();
        let mut packet_def = PacketZcParChange::new();
        packet_def.set_var_id(StatusTypes::Def1.value() as u16);
        packet_def.set_count(character_status.def() as i32);
        packet_def.fill_raw();
        let mut packet_flee2 = PacketZcParChange::new();
        packet_flee2.set_var_id(StatusTypes::Flee2.value() as u16);
        packet_flee2.set_count(character_status.flee() as i32);
        packet_flee2.fill_raw();
        let mut packet_crit = PacketZcParChange::new();
        packet_crit.set_var_id(StatusTypes::Critical.value() as u16);
        packet_crit.set_count(character_status.crit() as i32);
        packet_crit.fill_raw();
        let mut packet_matk = PacketZcParChange::new();
        packet_matk.set_var_id(StatusTypes::Matk1.value() as u16);
        packet_matk.set_count(character_status.matk_min() as i32);
        packet_matk.fill_raw();
        let mut packet_matk2 = PacketZcParChange::new();
        packet_matk2.set_var_id(StatusTypes::Matk2.value() as u16);
        packet_matk2.set_count(character_status.matk_max() as i32);
        packet_matk2.fill_raw();
        let mut packet_mdef2 = PacketZcParChange::new();
        packet_mdef2.set_var_id(StatusTypes::Mdef2.value() as u16);
        packet_mdef2.set_count(character_status.mdef() as i32);
        packet_mdef2.fill_raw();
        let mut packet_attack_range = PacketZcAttackRange::new();
        packet_attack_range.set_current_att_range(character.status.attack_range() as i16);
        packet_attack_range.fill_raw();
        let mut packet_maxhp = PacketZcParChange::new();
        packet_maxhp.set_var_id(StatusTypes::MaxHp.value() as u16);
        packet_maxhp.set_count(character_status.max_hp() as i32);
        packet_maxhp.fill_raw();
        let mut packet_maxsp = PacketZcParChange::new();
        packet_maxsp.set_var_id(StatusTypes::MaxSp.value() as u16);
        packet_maxsp.set_count(character_status.max_sp() as i32);
        packet_maxsp.fill_raw();
        let mut packet_hp = PacketZcParChange::new();
        packet_hp.set_var_id(StatusTypes::Hp.value() as u16);
        packet_hp.set_count(character_status.hp() as i32);
        packet_hp.fill_raw();
        let mut packet_sp = PacketZcParChange::new();
        packet_sp.set_var_id(StatusTypes::Sp.value() as u16);
        packet_sp.set_count(character_status.sp() as i32);
        packet_sp.fill_raw();
        let mut packet_speed = PacketZcParChange::new();
        packet_speed.set_var_id(StatusTypes::Speed.value() as u16);
        packet_speed.set_count(character_status.speed() as i32);
        packet_speed.fill_raw();
        let mut packet_base_exp = PacketZcParChange::new();
        packet_base_exp.set_var_id(StatusTypes::BaseExp.value() as u16);
        packet_base_exp.set_count(character.status.base_exp as i32);
        packet_base_exp.fill_raw();
        let mut packet_job_exp = PacketZcParChange::new();
        packet_job_exp.set_var_id(StatusTypes::JobExp.value() as u16);
        packet_job_exp.set_count(character.status.job_exp as i32);
        packet_job_exp.fill_raw();
        let mut packet_exp_required_to_reach_next_base_level = PacketZcParChange::new();
        packet_exp_required_to_reach_next_base_level.set_var_id(StatusTypes::NextBaseExp.value() as u16);
        packet_exp_required_to_reach_next_base_level.set_count(self.next_base_level_required_exp(&character.status) as i32);
        packet_exp_required_to_reach_next_base_level.fill_raw();
        let mut packet_exp_required_to_reach_next_job_level = PacketZcParChange::new();
        packet_exp_required_to_reach_next_job_level.set_var_id(StatusTypes::NextJobExp.value() as u16);
        packet_exp_required_to_reach_next_job_level.set_count(self.next_job_level_required_exp(&character.status) as i32);
        packet_exp_required_to_reach_next_job_level.fill_raw();

        let mut final_response_packet: Vec<u8> = chain_packets(vec![
            &packet_str,
            &packet_agi,
            &packet_dex,
            &packet_int,
            &packet_luk,
            &packet_vit,
            &packet_status_point,
            &packet_skill_point,
            &packet_str_increase_cost,
            &packet_agi_increase_cost,
            &packet_vit_increase_cost,
            &packet_dex_increase_cost,
            &packet_int_increase_cost,
            &packet_luk_increase_cost,
            &packet_hit,
            &packet_flee,
            &packet_aspd,
            &packet_atk,
            &packet_atk2,
            &packet_def,
            &packet_flee2,
            &packet_crit,
            &packet_matk,
            &packet_matk2,
            &packet_mdef2,
            &packet_attack_range,
            &packet_maxhp,
            &packet_maxsp,
            &packet_hp,
            &packet_sp,
            &packet_speed,
            &packet_base_exp,
            &packet_job_exp,
            &packet_exp_required_to_reach_next_base_level,
            &packet_exp_required_to_reach_next_job_level,
        ]);
        final_response_packet.extend(self.weight_update_packets(character));
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                final_response_packet,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification reload client side status to client"));

        // Sending another batch of packet for active bonuses
        let mut final_response_packet: Vec<u8> = vec![];
        let mut icons = HashSet::new();
        for temporary_bonus in character.status.temporary_bonuses.iter().filter(|bonus| bonus.has_icon()) {
            let icon = temporary_bonus.icon().unwrap();
            if icons.contains(&icon) {
                continue;
            }
            let mut packet_zc_msg_state_change = PacketZcMsgStateChange2::new();
            packet_zc_msg_state_change.set_aid(character.char_id);
            packet_zc_msg_state_change.set_index(icon as i16);
            packet_zc_msg_state_change.set_remain_ms(temporary_bonus.remaining_ms(get_tick()));
            packet_zc_msg_state_change.set_state(true);
            packet_zc_msg_state_change.fill_raw();
            final_response_packet.extend(packet_zc_msg_state_change.raw());
            icons.insert(icon);
        }
        if !final_response_packet.is_empty() {
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    final_response_packet,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification reload client side status to client"));
        }
    }

    pub fn reload_client_side_hotkeys(&self, character: &Character) {
        let mut packet_zc_shortcut_key_list_v2 = PacketZcShortcutKeyListV2::new();
        let mut shortcuts: Vec<ShortcutKey> = Vec::with_capacity(38);
        for _ in 0..38 {
            shortcuts.push(ShortcutKey::new());
        }
        for hotkey in character.hotkeys.iter() {
            let shortcut = &mut shortcuts[hotkey.index as usize];
            shortcut.set_count(hotkey.skill_lvl);
            shortcut.set_is_skill(hotkey.is_skill as i8);
            shortcut.set_id(hotkey.itemskill_id as u32);
        }
        packet_zc_shortcut_key_list_v2.set_short_cut_key(shortcuts);
        packet_zc_shortcut_key_list_v2.fill_raw();

        let mut final_response_packet: Vec<u8> = vec![];
        final_response_packet.extend(packet_zc_shortcut_key_list_v2.raw());
        if !final_response_packet.is_empty() {
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    final_response_packet,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification reload client side status to client"));
        }
    }

    pub fn update_camera_view(&self, character: &mut Character, view: CameraView) {
        character.camera_view = Some(view);
        self.persistence_event_sender
            .send(PersistenceEvent::SaveCameraView {
                char_id: character.char_id,
                view,
            })
            .unwrap_or_else(|_| error!("Failed to send persistence event save camera view"));
    }

    pub fn reload_client_side_camera_view(&self, character: &Character) {
        let Some(view) = character.camera_view else {
            return;
        };
        let mut packet = PacketZcCameraView::new();
        packet.set_outdoor_yaw(view.outdoor_yaw);
        packet.set_outdoor_pitch(view.outdoor_pitch);
        packet.set_outdoor_distance(view.outdoor_distance);
        packet.set_indoor_yaw(view.indoor_yaw);
        packet.set_indoor_pitch(view.indoor_pitch);
        packet.set_indoor_distance(view.indoor_distance);
        packet.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(character.char_id, packet.raw)))
            .unwrap_or_else(|_| error!("Failed to send notification camera view to client"));
    }

    pub fn hotkey_remove(&self, character: &mut Character, index: usize) {
        character.hotkeys.retain(|hotkey| hotkey.index as usize != index);
    }

    pub fn hotkey_add(&self, character: &mut Character, new_hotkey: Hotkey) {
        character.hotkeys.retain(|hotkey| hotkey.index != new_hotkey.index);
        character.hotkeys.push(new_hotkey);
    }

    #[cfg(test)]
    pub fn load_units_in_fov(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        map_instance_view: &MapInstanceView,
        grid: &FovGrid,
    ) {
        self.load_units_in_fov_with(server_state, character, map_instance_view, grid, &mut FovScratch::default());
    }

    pub fn load_units_in_fov_with(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        map_instance_view: &MapInstanceView,
        grid: &FovGrid,
        scratch: &mut FovScratch,
    ) {
        let player_fov = self.configuration_service.config().game.player_fov;
        let (x, y) = (character.x(), character.y());
        if character.fov_stamp.as_ref().is_some_and(|stamp| {
            stamp.matches(character.current_map_name(), character.current_map_instance(), x, y)
                && grid.unchanged_since(x, y, player_fov, stamp.generation())
        }) {
            return;
        }
        let FovScratch {
            candidates,
            view: new_map_view,
        } = scratch;
        candidates.clear();
        new_map_view.clear();
        grid.for_each_in_range(x, y, player_fov, |item, position| {
            if item.id() != character.char_id {
                candidates.push((*item, position));
                new_map_view.insert(*item);
            }
        });

        let mut packets = vec![];
        for (map_item, position) in candidates.iter() {
            let position = *position;
            if !character.map_view.contains(map_item) {
                debug!("See map_item {} at {},{}", map_item.object_type(), position.x(), position.y());
                if matches!(map_item.object_type(), MapItemType::DroppedItem) {
                    if let Some(item) = map_instance_view.get_dropped_item(map_item.id()) {
                        let mut packet_zc_item_entry = PacketZcItemEntry::new();
                        packet_zc_item_entry.set_itid(item.item_id as u16);
                        packet_zc_item_entry.set_itaid(item.map_item_id);
                        packet_zc_item_entry.set_x_pos(item.location.x as i16);
                        packet_zc_item_entry.set_y_pos(item.location.y as i16);
                        packet_zc_item_entry.set_sub_x(item.sub_location.x as u8);
                        packet_zc_item_entry.set_sub_y(item.sub_location.y as u8);
                        packet_zc_item_entry.set_count(item.amount as i16);
                        packet_zc_item_entry.fill_raw();
                        packets.extend(packet_zc_item_entry.raw);
                    }
                } else if matches!(map_item.object_type(), MapItemType::Mob) {
                    if let Some(mob) = map_instance_view.get_mob(map_item.id()) {
                        let mut packet_zc_notify_standentry = PacketZcNotifyStandEntry::new();
                        packet_zc_notify_standentry.set_job(map_item.client_item_class());
                        packet_zc_notify_standentry.set_packet_length(PacketZcNotifyStandEntry::BASE_LEN as i16);
                        // packet_zc_notify_standentry.set_name(name);
                        packet_zc_notify_standentry.set_pos_dir(position.to_pos());
                        packet_zc_notify_standentry.set_objecttype(map_item.object_type_value() as u8);
                        packet_zc_notify_standentry.set_gid(map_item.id());
                        packet_zc_notify_standentry.set_clevel(3);
                        packet_zc_notify_standentry.set_speed(mob.status.speed() as i16);
                        packet_zc_notify_standentry.set_hp(mob.status.hp());
                        packet_zc_notify_standentry.set_max_hp(mob.status.max_hp());
                        packet_zc_notify_standentry.fill_raw();
                        packets.extend(packet_zc_notify_standentry.raw);
                        if let Some(next_step) = mob.next_step {
                            let mut packet_zc_notify_move = PacketZcNotifyMove::new();
                            packet_zc_notify_move.set_gid(mob.id);
                            packet_zc_notify_move.move_data = mob.position().to_move_data(&next_step);
                            // packet_zc_notify_move.move_data =
                            // mob_movement.from.to_move_data(&mob_movement.to);
                            packet_zc_notify_move.set_move_start_time(get_tick_client());
                            packet_zc_notify_move.fill_raw();
                            #[cfg(feature = "debug_mob_movement")]
                            {
                                info!(
                                    "A moving mob appeared! {} moving from {} to {}.",
                                    mob.id,
                                    mob.position(),
                                    next_step
                                );
                            }
                            packets.extend(packet_zc_notify_move.raw);
                        }
                    }
                } else if matches!(map_item.object_type(), MapItemType::Character) {
                    if let Some(other_character) = server_state.get_character(map_item.id()) {
                        packets.extend(character_stand_entry(other_character, position).raw);
                        if let Some(destination) = other_character.movements.first() {
                            let mut packet_zc_notify_move = PacketZcNotifyMove::new();
                            packet_zc_notify_move.set_gid(other_character.char_id);
                            packet_zc_notify_move.move_data = position.to_move_data(destination.position());
                            packet_zc_notify_move.set_move_start_time(get_tick_client());
                            packet_zc_notify_move.fill_raw();
                            packets.extend(packet_zc_notify_move.raw);
                        }
                    }
                } else {
                    let mut packet_zc_notify_standentry = PacketZcNotifyStandEntry::new();
                    packet_zc_notify_standentry.set_job(map_item.client_item_class());
                    packet_zc_notify_standentry.set_packet_length(PacketZcNotifyStandEntry::BASE_LEN as i16);
                    // packet_zc_notify_standentry.set_name(name);
                    packet_zc_notify_standentry.set_pos_dir(position.to_pos());
                    packet_zc_notify_standentry.set_objecttype(map_item.object_type_value() as u8);
                    packet_zc_notify_standentry.set_gid(map_item.id());
                    packet_zc_notify_standentry.fill_raw();
                    packets.extend(packet_zc_notify_standentry.raw);
                }
            }
        }
        if !packets.is_empty() {
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(character.char_id, packets)))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_standentry to client"));
        }

        let mut packets = vec![];
        for map_item in character.map_view.iter() {
            if !new_map_view.contains(map_item) {
                if let Some(position) = server_state.map_item_x_y(map_item, character.current_map_name(), character.current_map_instance())
                {
                    debug!(
                        "Vanish map_item {} at {},{}",
                        map_item.object_type(),
                        position.x(),
                        position.y()
                    );
                    if matches!(map_item.object_type(), MapItemType::DroppedItem) {
                        let mut packet_zc_item_disappear = PacketZcItemDisappear::new();
                        packet_zc_item_disappear.set_itaid(map_item.id());
                        packet_zc_item_disappear.fill_raw();
                        packets.extend(packet_zc_item_disappear.raw);
                    } else {
                        let mut packet_zc_notify_vanish = PacketZcNotifyVanish::new();
                        packet_zc_notify_vanish.set_gid(map_item.id());
                        packet_zc_notify_vanish.fill_raw();
                        packets.extend(packet_zc_notify_vanish.raw);
                    }
                }
            }
        }
        if !packets.is_empty() {
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(character.char_id, packets)))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_vanish(load unit in fov) to client"));
        }
        std::mem::swap(&mut character.map_view, new_map_view);
        character.stamp_fov(grid.generation());
    }

    fn send_status_update_and_defer_db_update(&self, char_id: u32, status_type: StatusTypes, new_value: u32) {
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id,
                db_column: status_type
                    .to_column()
                    .unwrap_or_else(|| panic!("no db column name for status of type {status_type:?}"))
                    .to_string(),
                value: new_value,
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.send_status_update(char_id, status_type, new_value as i32);
    }

    fn send_status_update(&self, char_id: u32, status_type: StatusTypes, value: i32) {
        let mut packet_status_change = PacketZcParChange::new();
        packet_status_change.set_var_id(status_type.value() as u16);
        packet_status_change.set_count(value);
        packet_status_change.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(char_id, packet_status_change.raw)))
            .unwrap_or_else(|_| error!("Failed to send notification packet_status_change(status update) to client"));
    }

    pub fn character_increase_stat(&self, character: &mut Character, character_update_stat: CharacterUpdateStat) {
        let Ok(status_type) = StatusTypes::try_from_value(character_update_stat.stat_id as usize) else {
            debug!("Ignored stat increase for unknown stat id {}", character_update_stat.stat_id);
            return;
        };
        let result = self.allocate_status_point(character, status_type, character_update_stat.change_amount);
        let mut packet_zc_status_change_ack = PacketZcStatusChangeAck::new();
        packet_zc_status_change_ack.set_status_id(character_update_stat.stat_id);
        packet_zc_status_change_ack.set_result(result);
        packet_zc_status_change_ack.set_value(self.stat_value(&character.status, &status_type) as u8);
        packet_zc_status_change_ack.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                packet_zc_status_change_ack.raw,
            )))
            .unwrap_or_else(|_| {
                error!("Failed to send notification packet_zc_status_change_ack(character_increase_stat update) to client")
            });
    }

    pub fn character_kill_monster(
        &self,
        character: &mut Character,
        character_kill_monster: CharacterKillMonster,
        map_instance: &MapInstance,
    ) {
        self.gain_base_exp(character, character_kill_monster.mob_base_exp);
        self.gain_job_exp(character, character_kill_monster.mob_job_exp);
        // TODO check autoloot
        let autoloot = false;
        if autoloot {
        } else {
            map_instance.add_to_delayed_tick(
                MapEvent::MobDropItems(MobDropItems {
                    owner_id: character_kill_monster.char_id,
                    mob_id: character_kill_monster.mob_id,
                    mob_x: character_kill_monster.mob_x,
                    mob_y: character_kill_monster.mob_y,
                }),
                400,
            );
        }
    }

    pub fn character_join_map_effect(&self, character: &Character) {
        let stand_entry = character_stand_entry(
            character,
            Position {
                x: character.x,
                y: character.y,
                dir: character.dir,
            },
        );
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::from_character_exclude_self(
                character,
                stand_entry.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send area notification for character notify new entry to client"));
    }

    pub fn flinch_on_damage(&self, character: &mut Character, damage: &Damage, tick: u128) -> bool {
        if damage.damage > 0 {
            if character.is_sitting() {
                self.stand(character);
            }
            character.timing.set_canmove_tick(tick + damage.damage_motion as u128);
            if character.is_moving() {
                self.stop_at_nearest_cell(character, tick);
            }
            character.clear_pending_skill();
        }
        self.take_damage(character, damage.damage)
    }

    pub fn handle_attack_request(&self, character: &mut Character, attack: CharacterAttack) {
        if attack.requested_at <= character.timing.get_last_move_request_tick() {
            return;
        }
        character.request_attack(attack.target_id, attack.repeat, attack.requested_at);
    }

    pub fn cancel_movement(&self, character: &mut Character, tick: u128) {
        self.stop_at_nearest_cell(character, tick);
    }

    pub fn stop_at_nearest_cell(&self, character: &mut Character, tick: u128) {
        // Calculate position based on movement progress to avoid visual teleport
        // Client interpolates position smoothly, so if we're > 50% to next cell,
        // snap forward instead of backward
        if let Some(movement) = character.peek_movement() {
            let move_at = movement.move_at();
            let last_moved_at = character.last_moved_at;
            let next_pos = *movement.position();

            // Calculate progress through current movement (0.0 to 1.0)
            if move_at > last_moved_at {
                let total_duration = move_at - last_moved_at;
                let elapsed = tick.saturating_sub(last_moved_at);
                let progress = elapsed as f64 / total_duration as f64;

                // If more than 50% through movement, snap to next cell
                if progress > 0.5 {
                    character.update_position(next_pos.x, next_pos.y);
                }
            }
        }

        character.clear_movement();
        self.notify_stop_move(character);
    }

    fn notify_stop_move(&self, character: &Character) {
        let mut packet_zc_stop_move = PacketZcStopMove::new();
        packet_zc_stop_move.set_x_pos(character.x as i16);
        packet_zc_stop_move.set_y_pos(character.y as i16);
        packet_zc_stop_move.set_aid(character.char_id);
        packet_zc_stop_move.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::from_character(
                character,
                std::mem::take(packet_zc_stop_move.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification event with PacketZcStopMove"));
    }
}

fn character_stand_entry(character: &Character, position: Position) -> PacketZcNotifyStandEntry {
    let config = GlobalConfigService::instance();
    let headgear_view = |item_id: i32| config.get_item(item_id).view.unwrap_or(0) as u16;
    let look = character.status.look();
    let mut packet = PacketZcNotifyStandEntry::new();
    packet.set_packet_length(PacketZcNotifyStandEntry::BASE_LEN as i16);
    packet.set_job(character.status.job as i16);
    packet.set_pos_dir(position.to_pos());
    packet.set_objecttype(0_u8);
    packet.set_gid(character.char_id);
    packet.set_clevel(character.status.base_level() as i16);
    packet.set_speed(character.status.speed() as i16);
    packet.set_bodypalette(look.map_or(0, |look| look.clothes_color as u16));
    packet.set_head(look.map_or(0, |look| look.hair as i16));
    packet.set_headpalette(look.map_or(0, |look| look.hair_color as u16));
    if let Some(item) = character.status.head_low() {
        packet.set_accessory(headgear_view(item.item_id));
    }
    if let Some(item) = character.status.head_mid() {
        packet.set_accessory3(headgear_view(item.item_id));
    }
    if let Some(item) = character.status.head_top() {
        packet.set_accessory2(headgear_view(item.item_id));
    }
    packet.set_x_size(5);
    packet.set_y_size(5);
    packet.set_sex(character.sex);
    packet.fill_raw();
    packet
}

pub(crate) fn zeny_change_packet(zeny: u32) -> Vec<u8> {
    let mut packet = PacketZcLongParChange::new();
    packet.set_amount(zeny as i32);
    packet.set_var_id(StatusTypes::Zeny.value() as u16);
    packet.fill_raw();
    std::mem::take(packet.raw_mut())
}

pub async fn write_characters_save(repository: &(dyn CharacterRepository + Sync), save: CharactersSave) -> Result<(), sqlx::Error> {
    repository
        .characters_update(
            save.statuses.iter().collect(),
            save.snapshots,
            save.char_ids,
            save.xs,
            save.ys,
            save.maps,
        )
        .await?;
    for (char_id, account_id, bonuses) in &save.temporary_bonuses {
        repository
            .character_save_temporary_bonus(*char_id, *account_id, bonuses)
            .await
            .unwrap_or_else(|_| error!("Failed to save temporary bonuses for character {char_id}"));
    }
    Ok(())
}
