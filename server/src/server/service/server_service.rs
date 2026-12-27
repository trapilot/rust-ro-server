use std::cell::RefCell;
use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::SyncSender;

use models::enums::EnumWithNumberValue;
use models::enums::action::ActionType;
use models::enums::bonus::BonusType;
use models::enums::skill::{SkillTargetType, SkillType, UseSkillFailure};
use models::enums::skill_enums::SkillEnum;
use models::status::{Status, StatusSnapshot};
use models::status_bonus::BonusExpiry;
use movement::position::Position;
use packets::packets::{Packet, PacketZcItemPickupAck, PacketZcMsgStateChange, PacketZcNotifyAct};
use rathena_script_lang_interpreter::lang::vm::Vm;
use tokio::runtime::Runtime;

use crate::MAP_DIR;
use crate::repository::model::item_model::InventoryItemModel;
use crate::server::boot::map_loader::MapLoader;
use crate::server::map_instance_loop::MapInstanceLoop;
use crate::server::model::action::{Damage, GroundSkillTarget, PendingSkill};
use crate::server::model::db_job::{AddItemsOrigin, DbJobOutcome, PendingAddItems, PendingRemoveItems, RemoveItemsOrigin};
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::game_event::{
    CharacterAddItems, CharacterApplyTemporaryBonuses, CharacterChangeMap, CharacterHeal, CharacterMovement, CharacterRemoveFromMap,
    CharacterUseSkill, CharacterUseSkillToGround, ChasePurpose, GameEvent, MovementKind,
};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::item::PICKUP_RANGE;
use crate::server::model::map::{Map, RANDOM_CELL};
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{
    CHARACTER_MAX_MAP_ITEM_ID, MAP_INSTANCE_MAX_MAP_ITEM_ID, MapItemSnapshot, MapItemType, MapItems, ToMapItem, ToMapItemSnapshot,
};
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::path::{in_attack_range, path_search_client_side_algorithm, truncate_path_to_range};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::script::skill::ScriptSkillService;
use crate::server::service::battle_service::BattleService;
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::item_service::ItemService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::server::service::mob_service::MobService;
use crate::server::service::script_service::ScriptService;
use crate::server::service::skill_service::{AreaCast, AreaHeader, OffensiveRoute, SkillService};
use crate::server::service::status_service::StatusService;
use crate::server::state::character::{Character, CharacterAction};
use crate::server::state::server::{ServerState, map_name_without_ext};
use crate::util::tick::{get_tick, get_tick_client};

#[allow(dead_code)]
pub struct ServerService {
    client_notification_sender: SyncSender<Notification>,
    configuration_service: &'static GlobalConfigService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
    movement_task_queue: Arc<TasksQueue<GameEvent>>,
    vm: Arc<Vm>,
    character_service: CharacterService,
    inventory_service: InventoryService,
    item_service: ItemService,
    skill_service: SkillService,
    battle_service: BattleService,
    status_service: &'static StatusService,
    script_service: ScriptService,
    skill_tree_service: SkillTreeService,
    script_skill_service: ScriptSkillService,
}

impl ServerService {
    pub(crate) fn new(
        client_notification_sender: SyncSender<Notification>,
        configuration_service: &'static GlobalConfigService,
        server_task_queue: Arc<TasksQueue<GameEvent>>,
        movement_task_queue: Arc<TasksQueue<GameEvent>>,
        vm: Arc<Vm>,
        inventory_service: InventoryService,
        battle_service: BattleService,
        skill_service: SkillService,
        status_service: &'static StatusService,
        script_service: ScriptService,
        character_service: CharacterService,
        skill_tree_service: SkillTreeService,
        item_service: ItemService,
        script_skill_service: ScriptSkillService,
    ) -> Self {
        ServerService {
            client_notification_sender,
            configuration_service,
            server_task_queue,
            movement_task_queue,
            vm,
            inventory_service,
            battle_service,
            skill_service,
            status_service,
            script_service,
            character_service,
            skill_tree_service,
            item_service,
            script_skill_service,
        }
    }

    #[inline]
    pub fn skill_service(&self) -> &SkillService {
        &self.skill_service
    }

    #[inline]
    pub fn battle_service(&self) -> &BattleService {
        &self.battle_service
    }

    #[inline]
    pub fn script_service(&self) -> &ScriptService {
        &self.script_service
    }

    #[inline]
    pub fn inventory_service(&self) -> &InventoryService {
        &self.inventory_service
    }

    #[inline]
    pub fn character_service(&self) -> &CharacterService {
        &self.character_service
    }

    #[inline]
    pub fn skill_tree_service(&self) -> &SkillTreeService {
        &self.skill_tree_service
    }

    #[inline]
    pub fn item_service(&self) -> &ItemService {
        &self.item_service
    }

    #[inline]
    pub fn script_skill_service(&self) -> &ScriptSkillService {
        &self.script_skill_service
    }

    pub fn create_map_instance(&self, server_state: &mut ServerState, map: &'static Map, instance_id: u8) -> Option<Arc<MapInstance>> {
        let mut cells = match MapLoader::generate_cells(map.name(), unsafe { MAP_DIR }) {
            Ok(cells) => cells,
            Err(e) => {
                error!("Cannot create instance of map {}: {e}", map.name());
                return None;
            }
        };
        info!(
            "create map instance: {} x_size: {}, y_size {}, length: {}",
            map.name(),
            map.x_size(),
            map.y_size(),
            map.length()
        );
        let start_sequence = CHARACTER_MAX_MAP_ITEM_ID + server_state.map_instances().len() as u32 * MAP_INSTANCE_MAX_MAP_ITEM_ID;
        let mut map_items = MapItems::new(start_sequence);

        map.set_warp_cells(&mut cells, &mut map_items);

        let map_instance = MapInstance::from_map(
            self.vm.clone(),
            map,
            instance_id,
            cells,
            self.client_notification_sender.clone(),
            map_items,
            Arc::new(TasksQueue::new()),
        );
        server_state.map_instances_count().fetch_add(1, Relaxed);
        let map_instance_ref = Arc::new(map_instance);
        let entry = server_state.map_instances_mut().entry(map.name().to_string()).or_default();
        entry.push(map_instance_ref.clone());
        let map_instance_service = MapInstanceService::new(
            self.client_notification_sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(self.client_notification_sender.clone(), GlobalConfigService::instance()),
            self.server_task_queue.clone(),
        );
        MapInstanceLoop::start_map_instance_thread(map_instance_ref.clone(), map_instance_service);
        Some(map_instance_ref)
    }

    pub fn schedule_warp_to_walkable_cell(
        &self,
        server_state: &mut ServerState,
        destination_map: &str,
        x: u16,
        y: u16,
        char_id: u32,
    ) -> bool {
        let map_name: String = Map::name_without_ext(destination_map);
        let existing_instance = server_state.get_map_instance(&map_name, 0);
        let map_instance = match existing_instance {
            Some(instance) => instance,
            None => match self.configuration_service.try_get_map(map_name.as_str()) {
                Some(map) => match self.create_map_instance(server_state, map, 0) {
                    Some(instance) => instance,
                    None => {
                        warn!("Warp of char {char_id} to map {map_name} ignored: instance cannot be created");
                        return false;
                    }
                },
                None => {
                    warn!("Warp of char {char_id} to unknown map {map_name} ignored");
                    return false;
                }
            },
        };

        let (x, y) = if x == RANDOM_CELL.0 && y == RANDOM_CELL.1 {
            match Map::find_random_walkable_cell(map_instance.cells(), map_instance.x_size()) {
                Some(cell) => cell,
                None => {
                    warn!("Map {map_name} has no walkable cell, warp of char {char_id} ignored");
                    return false;
                }
            }
        } else if Map::is_walkable_cell(map_instance.cells(), map_instance.x_size(), map_instance.y_size(), x, y) {
            (x, y)
        } else {
            match Map::find_nearest_walkable_cell(map_instance.cells(), map_instance.x_size(), map_instance.y_size(), x, y) {
                Some((nx, ny)) => {
                    warn!("Char {char_id} warp target {x},{y} on {map_name} is not walkable, moved to {nx},{ny}");
                    (nx, ny)
                }
                None => {
                    warn!("Map {map_name} has no walkable cell, warp of char {char_id} ignored");
                    return false;
                }
            }
        };

        self.server_task_queue.add_to_first_index(GameEvent::CharacterClearFov(char_id));
        let character_ref = server_state.get_character_unsafe(char_id);
        self.server_task_queue.add_to_index(
            GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                char_id,
                map_name: character_ref.current_map_name().clone(),
                instance_id: character_ref.current_map_instance(),
            }),
            0,
        );
        debug!("Char enter on map {}", map_name);

        self.server_task_queue.add_to_index(
            GameEvent::CharacterChangeMap(CharacterChangeMap {
                char_id,
                new_map_name: map_name,
                new_instance_id: map_instance.id(),
                new_position: Some(Position { x, y, dir: 3 }),
            }),
            2,
        );
        true
    }

    pub fn character_attack(&self, server_state: &ServerState, tick: u128, character: &mut Character) {
        if !character.is_attacking() {
            return;
        }

        let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) else {
            character.clear_attack();
            return;
        };
        let view = map_instance.view();
        let target_mob = view.get_mob(character.attack().target);
        let target = match target_mob {
            Some(mob) => Some((mob.to_map_item(), mob.position())),
            None => server_state
                .map_item(
                    character.attack().target,
                    character.current_map_name(),
                    character.current_map_instance(),
                )
                .and_then(|map_item| {
                    server_state
                        .map_item_x_y(&map_item, character.current_map_name(), character.current_map_instance())
                        .map(|position| (map_item, position))
                }),
        };
        let Some((map_item, target_position)) = target else {
            character.clear_attack();
            return;
        };

        let range = character.status.attack_range();
        let mut is_in_range = in_attack_range(
            character.x as i32,
            character.y as i32,
            target_position.x as i32,
            target_position.y as i32,
            range as i32,
        );
        if is_in_range && character.is_moving() {
            self.character_service.stop_at_nearest_cell(character, tick);
            is_in_range = in_attack_range(
                character.x as i32,
                character.y as i32,
                target_position.x as i32,
                target_position.y as i32,
                range as i32,
            );
        }
        if !is_in_range {
            let target_cell = (target_position.x, target_position.y);
            let already_chasing_target_cell = character.is_moving() && character.attack().chase_goal == Some(target_cell);
            if !already_chasing_target_cell {
                character.attack.as_mut().unwrap().chase_goal = Some(target_cell);
                self.movement_task_queue
                    .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                        char_id: character.char_id,
                        requested_at: character.attack().requested_at,
                        kind: MovementKind::Chase {
                            target_id: map_item.id(),
                            target_x: target_position.x,
                            target_y: target_position.y,
                            range: range as i32,
                            purpose: ChasePurpose::Attack,
                        },
                    }));
            }
        } else if let Some(mob) = target_mob {
            let maybe_damage = self.battle_service.basic_attack(
                character,
                mob.to_map_item_snapshot(),
                &self.get_status_snapshot(&character.status, tick),
                &mob.status,
                tick,
            );
            if let Some(damage) = maybe_damage {
                self.apply_damage(*map_item.object_type(), &map_instance, damage);
            }
        }
    }

    pub fn character_remove_expired_bonuses(&self, character: &mut Character, tick: u128) {
        let should_reload_client_side_status = RefCell::new(false);
        if !character.status.temporary_bonuses.is_empty() {
            let icons = RefCell::new(HashSet::new());
            character
                .status
                .temporary_bonuses
                .retain(|temporary_bonus| match temporary_bonus.expirency() {
                    BonusExpiry::Never => true,
                    BonusExpiry::Time(until) => {
                        let expired = tick >= *until;
                        if expired {
                            *should_reload_client_side_status.borrow_mut() = true;
                            if temporary_bonus.has_icon() {
                                let icon = temporary_bonus.icon().unwrap();
                                if icons.borrow().contains(&icon) {
                                    return false;
                                }
                                icons.borrow_mut().insert(icon);
                                let mut packet_zc_msg_state_change = PacketZcMsgStateChange::new();
                                packet_zc_msg_state_change.set_state(false);
                                packet_zc_msg_state_change.set_aid(character.char_id);
                                packet_zc_msg_state_change.set_index(temporary_bonus.icon().unwrap() as i16);
                                packet_zc_msg_state_change.fill_raw();
                                self.client_notification_sender
                                    .send(Notification::Char(CharNotification::new(
                                        character.char_id,
                                        mem::take(packet_zc_msg_state_change.raw_mut()),
                                    )))
                                    .unwrap_or_else(|_| error!("Failed to send notification packet_zc_msg_state_change to client"));
                            }
                        }
                        !expired
                    }
                    // TODO later
                    BonusExpiry::Counter(_) => true,
                })
        }
        if *should_reload_client_side_status.borrow() {
            self.server_task_queue
                .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id))
        }
    }

    fn apply_damage(&self, map_item_type: MapItemType, map_instance: &Arc<MapInstance>, damage: Damage) {
        if matches!(map_item_type, MapItemType::Mob) {
            map_instance.add_to_next_tick(MapEvent::MobDamage(damage));
        }
    }

    pub fn get_status_snapshot(&self, status: &Status, _tick: u128) -> StatusSnapshot {
        self.status_service.to_snapshot(status)
    }

    #[must_use]
    pub fn character_start_use_skill(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        character_use_skill: CharacterUseSkill,
        tick: u128,
    ) -> Option<PendingRemoveItems> {
        if character.is_using_skill() {
            return None;
        }
        let Ok(skill_enum) = SkillEnum::try_from_value(character_use_skill.skill_id) else {
            return None;
        };
        if matches!(character.action, CharacterAction::Sitting | CharacterAction::Dead) {
            return None;
        }
        let Some(skill) = skills::skill_enums::to_object(skill_enum, character_use_skill.skill_level) else {
            return None;
        };
        if skill.target_type() == SkillTargetType::Ground {
            debug!("Ground skill {:?} requested through a target packet, ignored", skill_enum);
            return None;
        }
        let target_id = Self::effective_target_id(character, skill.as_ref(), character_use_skill.target_id);
        let Some(target) = Self::get_target(server_state, character, Some(target_id)) else {
            return None;
        };
        let target_snapshot = &target;
        if let Err(cause) = Self::validate_skill_target(skill.as_ref(), target_snapshot) {
            self.skill_service.send_skill_fail_packet(character, cause);
            return None;
        }
        let source_status = self.get_status_snapshot(&character.status, tick);
        if character_use_skill.skill_level > Self::usable_skill_level(character, &source_status, skill_enum) {
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        let target_is_character = matches!(target_snapshot.map_item().object_type(), MapItemType::Character);
        let heal_target_accepted = self
            .get_target_status(server_state, character, Some(target_id), tick)
            .is_some_and(|target_status| SkillService::heal_target_accepted(skill.as_ref(), target_is_character, &target_status));
        if !heal_target_accepted {
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        if character.is_attacking() {
            character.clear_attack();
        }
        let effective_range = SkillService::effective_skill_range(character, skill.as_ref());

        let is_in_range = in_attack_range(
            character.x as i32,
            character.y as i32,
            target_snapshot.position.x as i32,
            target_snapshot.position.y as i32,
            effective_range as i32,
        );

        if !is_in_range {
            character.set_pending_skill(
                target_id,
                character_use_skill.skill_id,
                character_use_skill.skill_level,
                character_use_skill.requested_at,
            );
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    requested_at: character_use_skill.requested_at,
                    kind: MovementKind::Chase {
                        target_id,
                        target_x: target_snapshot.position.x,
                        target_y: target_snapshot.position.y,
                        range: effective_range as i32,
                        purpose: ChasePurpose::Skill,
                    },
                }));
            return None;
        }

        if character.is_moving() {
            self.character_service.stop_at_nearest_cell(character, tick);
        }
        let skill_use_response = self.skill_service.start_use_skill(
            character,
            Some(target),
            &source_status,
            self.get_target_status(server_state, character, Some(target_id), tick).as_ref(),
            character_use_skill.skill_id,
            character_use_skill.skill_level,
            tick,
        );
        if skill_use_response.is_valid() && skill_use_response.has_no_delay() {
            return self.character_use_skill(server_state, tick, character);
        }
        None
    }

    fn effective_target_id(character: &Character, skill: &dyn skills::Skill, requested_target_id: u32) -> u32 {
        match skill.target_type() {
            SkillTargetType::MySelf | SkillTargetType::Party => character.char_id,
            _ => requested_target_id,
        }
    }

    fn validate_skill_target(skill: &dyn skills::Skill, target: &MapItemSnapshot) -> Result<(), UseSkillFailure> {
        if skill.target_type() == SkillTargetType::Target && !matches!(target.map_item().object_type(), MapItemType::Mob) {
            return Err(UseSkillFailure::Level);
        }
        let target_is_character = matches!(target.map_item().object_type(), MapItemType::Character);
        if !SkillService::has_server_effect(skill, target_is_character) {
            return Err(UseSkillFailure::Level);
        }
        Ok(())
    }

    #[must_use]
    pub fn character_start_use_skill_to_ground(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        event: CharacterUseSkillToGround,
        tick: u128,
    ) -> Option<PendingRemoveItems> {
        if character.is_using_skill() || matches!(character.action, CharacterAction::Sitting | CharacterAction::Dead) {
            return None;
        }
        let Ok(skill_enum) = SkillEnum::try_from_value(event.skill_id) else {
            return None;
        };
        let Some(skill) = skills::skill_enums::to_object(skill_enum, event.skill_level) else {
            return None;
        };
        if skill.target_type() != SkillTargetType::Ground {
            debug!(
                "Skill {:?} requested through a ground packet is not a ground skill, ignored",
                skill_enum
            );
            return None;
        }
        let supported = skill.as_offensive_skill().is_some_and(|offensive| {
            offensive.splash_radius().is_some() && (offensive.dmg_atk().is_some() || offensive.dmg_matk().is_some())
        });
        if !supported {
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        let source_status = self.get_status_snapshot(&character.status, tick);
        if event.skill_level > Self::usable_skill_level(character, &source_status, skill_enum) {
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) else {
            return None;
        };
        if !Map::is_walkable_cell(
            map_instance.cells(),
            map_instance.x_size(),
            map_instance.y_size(),
            event.x,
            event.y,
        ) {
            return None;
        }
        if character.is_attacking() {
            character.clear_attack();
        }
        let effective_range = SkillService::effective_skill_range(character, skill.as_ref());
        let is_in_range = in_attack_range(
            character.x as i32,
            character.y as i32,
            event.x as i32,
            event.y as i32,
            effective_range as i32,
        );
        if !is_in_range {
            character.set_pending_ground_skill(event.x, event.y, event.skill_id, event.skill_level, event.requested_at);
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    requested_at: event.requested_at,
                    kind: MovementKind::Chase {
                        target_id: 0,
                        target_x: event.x,
                        target_y: event.y,
                        range: effective_range as i32,
                        purpose: ChasePurpose::Skill,
                    },
                }));
            return None;
        }

        if character.is_moving() {
            self.character_service.stop_at_nearest_cell(character, tick);
        }
        let skill_use_response = self.skill_service.start_use_ground_skill(
            character,
            &source_status,
            event.skill_id,
            event.skill_level,
            event.x,
            event.y,
            tick,
        );
        if skill_use_response.is_valid() && skill_use_response.has_no_delay() {
            return self.character_use_skill(server_state, tick, character);
        }
        None
    }

    #[must_use]
    pub fn character_pending_skill(&self, server_state: &ServerState, tick: u128, character: &mut Character) -> Option<PendingRemoveItems> {
        if !character.has_pending_skill() {
            return None;
        }
        let pending = *character.pending_skill();
        if let Some((x, y)) = pending.ground {
            self.character_pending_ground_skill(server_state, tick, character, pending, x, y);
            return None;
        }
        let target = Self::get_target(server_state, character, Some(pending.target_id));
        if target.is_none() {
            character.clear_pending_skill();
            return None;
        }
        let target_snapshot = target.as_ref().unwrap();

        let Ok(skill_enum) = SkillEnum::try_from_value(pending.skill_id) else {
            character.clear_pending_skill();
            return None;
        };
        let skill = skills::skill_enums::to_object(skill_enum, pending.skill_level);
        if skill.is_none() {
            character.clear_pending_skill();
            return None;
        }
        let skill = skill.unwrap();
        if let Err(cause) = Self::validate_skill_target(skill.as_ref(), target_snapshot) {
            character.clear_pending_skill();
            self.skill_service.send_skill_fail_packet(character, cause);
            return None;
        }
        let source_status = self.get_status_snapshot(&character.status, tick);
        if pending.skill_level > Self::usable_skill_level(character, &source_status, skill_enum) {
            character.clear_pending_skill();
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        let effective_range = SkillService::effective_skill_range(character, skill.as_ref());

        let is_in_range = in_attack_range(
            character.x as i32,
            character.y as i32,
            target_snapshot.position.x as i32,
            target_snapshot.position.y as i32,
            effective_range as i32,
        );

        if is_in_range {
            character.clear_pending_skill();
            if character.is_moving() {
                self.character_service.stop_at_nearest_cell(character, tick);
            }
            let skill_use_response = self.skill_service.start_use_skill(
                character,
                target,
                &source_status,
                self.get_target_status(server_state, character, Some(pending.target_id), tick)
                    .as_ref(),
                pending.skill_id,
                pending.skill_level,
                tick,
            );
            if skill_use_response.is_valid() && skill_use_response.has_no_delay() {
                return self.character_use_skill(server_state, tick, character);
            }
        } else if !character.is_moving() {
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    requested_at: pending.requested_at,
                    kind: MovementKind::Chase {
                        target_id: pending.target_id,
                        target_x: target_snapshot.position.x,
                        target_y: target_snapshot.position.y,
                        range: effective_range as i32,
                        purpose: ChasePurpose::Skill,
                    },
                }));
        }
        None
    }

    #[must_use]
    pub fn character_use_skill(&self, server_state: &ServerState, tick: u128, character: &mut Character) -> Option<PendingRemoveItems> {
        if !character.is_using_skill() {
            return None;
        }
        if self.waits_for_db_gate(server_state, tick, character) {
            return None;
        }
        if character.skill_in_use().ground.is_some() {
            return self.character_use_ground_skill(server_state, tick, character);
        }
        if let Some((radius, skip_center)) = Self::self_area_of(character) {
            return self.character_use_self_area_skill(server_state, tick, character, radius, skip_center);
        }
        let mut pending_cost = None;
        if character.skill_has_been_used() {
            self.skill_service.after_skill_used(character, tick);
        } else {
            let target = Self::get_target(server_state, character, character.skill_in_use().target);
            let skill_use_response = self.skill_service.do_use_skill(
                character,
                target,
                &self.get_status_snapshot(&character.status, tick),
                self.get_target_status(server_state, character, character.skill_in_use().target, tick)
                    .as_ref(),
                tick,
            );
            if let Some(skill_use_response) = skill_use_response {
                if skill_use_response.sp_cost > 0 || skill_use_response.hp_cost > 0 {
                    let hp = character.status.hp().saturating_sub(skill_use_response.hp_cost);
                    let sp = character.status.sp().saturating_sub(skill_use_response.sp_cost);
                    self.character_service.update_hp_sp(character, hp, sp);
                }
                pending_cost = self
                    .inventory_service
                    .prepare_skill_cost(character, skill_use_response.cost.clone());
                if skill_use_response.heal_to_target > 0 {
                    if skill_use_response.target_id == character.char_id {
                        let max_hp = self.get_status_snapshot(&character.status, tick).max_hp();
                        let hp = character.status.hp().saturating_add(skill_use_response.heal_to_target).min(max_hp);
                        self.character_service.update_hp_sp(character, hp, character.status.sp());
                    } else {
                        self.server_task_queue.add_to_first_index(GameEvent::CharacterHeal(CharacterHeal {
                            char_id: skill_use_response.target_id,
                            amount: skill_use_response.heal_to_target,
                        }));
                    }
                }
                if skill_use_response.skill_type == SkillType::Offensive {
                    let maybe_map_instance = server_state.get_map_instance(character.current_map_name(), character.current_map_instance());
                    let map_instance = maybe_map_instance.as_ref().unwrap();
                    self.apply_damage(
                        *target.unwrap().map_item.object_type(),
                        map_instance,
                        skill_use_response.to_damage(),
                    );
                }
                if !skill_use_response.bonuses_to_self.is_empty() {
                    character.status.temporary_bonuses.merge(skill_use_response.bonuses_to_self);
                    self.server_task_queue
                        .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
                }
                if !skill_use_response.bonuses_to_target.is_empty() {
                    let target_is_character = target.is_some_and(|target| matches!(target.map_item.object_type(), MapItemType::Character));
                    if !target_is_character {
                        return pending_cost;
                    }
                    if skill_use_response.target_id == character.char_id {
                        character.status.temporary_bonuses.merge(skill_use_response.bonuses_to_target);
                        self.server_task_queue
                            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
                    } else {
                        self.server_task_queue.add_to_first_index(GameEvent::CharacterApplyTemporaryBonuses(
                            CharacterApplyTemporaryBonuses {
                                char_id: skill_use_response.target_id,
                                bonuses: skill_use_response.bonuses_to_target,
                            },
                        ));
                    }
                }
            }
        }
        pending_cost
    }

    fn waits_for_db_gate(&self, server_state: &ServerState, tick: u128, character: &Character) -> bool {
        !character.skill_has_been_used()
            && server_state.db_gate_holds(character.char_id)
            && SkillService::has_consumable_cost(
                character.skill_in_use().skill.as_ref(),
                &self.get_status_snapshot(&character.status, tick),
            )
    }

    #[must_use]
    fn character_pending_ground_skill(
        &self,
        server_state: &ServerState,
        tick: u128,
        character: &mut Character,
        pending: PendingSkill,
        x: u16,
        y: u16,
    ) -> Option<PendingRemoveItems> {
        let Ok(skill_enum) = SkillEnum::try_from_value(pending.skill_id) else {
            character.clear_pending_skill();
            return None;
        };
        let Some(skill) = skills::skill_enums::to_object(skill_enum, pending.skill_level) else {
            character.clear_pending_skill();
            return None;
        };
        let source_status = self.get_status_snapshot(&character.status, tick);
        if pending.skill_level > Self::usable_skill_level(character, &source_status, skill_enum) {
            character.clear_pending_skill();
            self.skill_service.send_skill_fail_packet(character, UseSkillFailure::Level);
            return None;
        }
        let effective_range = SkillService::effective_skill_range(character, skill.as_ref());
        let is_in_range = in_attack_range(
            character.x as i32,
            character.y as i32,
            x as i32,
            y as i32,
            effective_range as i32,
        );
        if is_in_range {
            character.clear_pending_skill();
            if character.is_moving() {
                self.character_service.stop_at_nearest_cell(character, tick);
            }
            let skill_use_response =
                self.skill_service
                    .start_use_ground_skill(character, &source_status, pending.skill_id, pending.skill_level, x, y, tick);
            if skill_use_response.is_valid() && skill_use_response.has_no_delay() {
                return self.character_use_skill(server_state, tick, character);
            }
        } else if !character.is_moving() {
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    requested_at: pending.requested_at,
                    kind: MovementKind::Chase {
                        target_id: 0,
                        target_x: x,
                        target_y: y,
                        range: effective_range as i32,
                        purpose: ChasePurpose::Skill,
                    },
                }));
        }
        None
    }

    #[must_use]
    fn character_use_ground_skill(&self, server_state: &ServerState, tick: u128, character: &mut Character) -> Option<PendingRemoveItems> {
        if character.skill_has_been_used() {
            self.skill_service.after_skill_used(character, tick);
            return None;
        }
        if !self.skill_service.is_cast_finished(character, tick) {
            return None;
        }
        let Some((x, y)) = character.skill_in_use().ground else {
            return None;
        };
        let radius = character
            .skill_in_use()
            .skill
            .as_offensive_skill()
            .and_then(|skill| skill.splash_radius())
            .unwrap_or(0);
        let area = AreaCast {
            center: (x, y),
            radius,
            skip_center: false,
            header: AreaHeader::Ground { x, y },
        };
        self.character_use_area_skill(server_state, tick, character, area)
    }

    fn self_area_of(character: &Character) -> Option<(u8, bool)> {
        let skill = &character.skill_in_use().skill;
        if skill.skill_type() != SkillType::Offensive {
            return None;
        }
        match SkillService::offensive_route(skill.as_ref()) {
            OffensiveRoute::SelfArea { radius, skip_center } => Some((radius, skip_center)),
            _ => None,
        }
    }

    #[must_use]
    fn character_use_self_area_skill(
        &self,
        server_state: &ServerState,
        tick: u128,
        character: &mut Character,
        radius: u8,
        skip_center: bool,
    ) -> Option<PendingRemoveItems> {
        if character.skill_has_been_used() {
            self.skill_service.after_skill_used(character, tick);
            return None;
        }
        if !self.skill_service.is_cast_finished(character, tick) {
            return None;
        }
        let area = AreaCast {
            center: (character.x, character.y),
            radius,
            skip_center,
            header: AreaHeader::SelfCast,
        };
        self.character_use_area_skill(server_state, tick, character, area)
    }

    #[must_use]
    fn character_use_area_skill(
        &self,
        server_state: &ServerState,
        tick: u128,
        character: &mut Character,
        area: AreaCast,
    ) -> Option<PendingRemoveItems> {
        let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) else {
            character.clear_skill_in_use();
            return None;
        };
        let view = map_instance.view();
        let mut targets: Vec<GroundSkillTarget> = vec![];
        if let Some(grid) = server_state.fov_grid(
            map_name_without_ext(character.current_map_name()),
            character.current_map_instance(),
        ) {
            grid.for_each_in_square(area.center.0, area.center.1, area.radius as u16, |item, position| {
                if !matches!(item.object_type(), MapItemType::Mob) {
                    return;
                }
                if area.skip_center && (position.x, position.y) == area.center {
                    return;
                }
                if let Some(mob) = view.get_mob(item.id()) {
                    targets.push(GroundSkillTarget {
                        mob_id: item.id(),
                        mob_class: item.client_item_class() as i32,
                        status: StatusSnapshot::clone(&mob.status),
                    });
                }
            });
        }
        let source_status = self.get_status_snapshot(&character.status, tick);
        let Some(used) = self
            .skill_service
            .do_use_area_skill(character, &source_status, &area, &targets, tick)
        else {
            return None;
        };
        if used.sp_cost > 0 || used.hp_cost > 0 {
            let hp = character.status.hp().saturating_sub(used.hp_cost);
            let sp = character.status.sp().saturating_sub(used.sp_cost);
            self.character_service.update_hp_sp(character, hp, sp);
        }
        let pending_cost = self.inventory_service.prepare_skill_cost(character, used.cost);
        for damage in used.damages {
            self.apply_damage(MapItemType::Mob, &map_instance, damage);
        }
        pending_cost
    }

    fn usable_skill_level(character: &Character, source_status: &StatusSnapshot, skill: SkillEnum) -> u8 {
        let learned = character
            .status
            .known_skills
            .iter()
            .filter(|known| known.value == skill)
            .map(|known| known.level);
        let granted = source_status.bonuses_raw().into_iter().filter_map(|bonus| match bonus {
            BonusType::EnableSkillId(id, level) if *id == skill.id() => Some(*level),
            _ => None,
        });
        learned.chain(granted).max().unwrap_or(0)
    }

    // TODO cache per tick
    fn get_target(server_state: &ServerState, character: &Character, target_id: Option<u32>) -> Option<MapItemSnapshot> {
        if let Some(target_id) = target_id {
            server_state.map_item_snapshot(target_id, character.current_map_name(), character.current_map_instance())
        } else {
            None
        }
    }

    // TODO cache per tick
    fn get_target_status(
        &self,
        server_state: &ServerState,
        character: &Character,
        target_id: Option<u32>,
        tick: u128,
    ) -> Option<StatusSnapshot> {
        if let Some(target_id) = target_id {
            let map_item = server_state.map_item(target_id, character.current_map_name(), character.current_map_instance());
            if let Some(map_item) = map_item {
                match map_item.object_type() {
                    MapItemType::Character => {
                        return Some(self.get_status_snapshot(&server_state.get_character_unsafe(target_id).status, tick));
                    }
                    MapItemType::Mob => {
                        return server_state.map_item_mob_status(&map_item, character.current_map_name(), character.current_map_instance());
                    }
                    _ => {
                        return None;
                    }
                }
            }
            None
        } else {
            None
        }
    }

    pub fn character_pickup_item(
        &self,
        server_state: &mut ServerState,
        character: &Character,
        map_item_id: u32,
        map_instance: &MapInstance,
    ) -> Option<PendingAddItems> {
        // Avoid item to be pickup twice
        if server_state.contains_locked_map_item(map_item_id) {
            warn!(
                "Map item {} is planned to be removed from map instance, can't pick it",
                map_item_id
            );
            return None;
        }
        // Limit pickable item on items present in player fov
        if !character.is_map_item_in_fov(map_item_id) {
            warn!(
                "Character {} tried to loot item with map item id {} not in his fov",
                character.char_id, map_item_id
            );
            return None;
        }
        let view = map_instance.view();
        let dropped_item = view.get_dropped_item(map_item_id)?;
        if character.x.abs_diff(dropped_item.x()).max(character.y.abs_diff(dropped_item.y())) > PICKUP_RANGE {
            warn!(
                "Character {} tried to loot item with map item id {} out of pickup range",
                character.char_id, map_item_id
            );
            return None;
        }
        if let Some(owner) = dropped_item.owner_id {
            if owner != character.char_id
                && (get_tick() - dropped_item.dropped_at)
                    < (self
                        .configuration_service
                        .config()
                        .game
                        .mob_dropped_item_locked_to_owner_duration_in_secs as u128
                        * 1000)
            {
                return None;
            }
        }
        let item = self.configuration_service.get_item(dropped_item.item_id);
        let can_carry = u32::try_from(item.weight)
            .ok()
            .and_then(|weight| weight.checked_mul(dropped_item.amount as u32))
            .is_some_and(|total_weight| self.character_service.can_carry_weight(character, total_weight));
        if !can_carry {
            let mut packet_zc_item_pickup_ack = PacketZcItemPickupAck::new();
            packet_zc_item_pickup_ack.set_itid(dropped_item.item_id as u16);
            packet_zc_item_pickup_ack.set_count(dropped_item.amount);
            packet_zc_item_pickup_ack.set_result(2);
            packet_zc_item_pickup_ack.fill_raw();
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    packet_zc_item_pickup_ack.raw,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_item_pickup_ack to client"));
            return None;
        }
        let pending = self.inventory_service.prepare_add_items(
            character,
            CharacterAddItems {
                char_id: character.char_id,
                should_perform_check: true,
                buy_cost: None,
                items: vec![InventoryItemModel::from_item_model(
                    item,
                    dropped_item.amount as i16,
                    dropped_item.is_identified,
                )],
            },
            AddItemsOrigin::Pickup {
                map_item_id,
                map_name: map_instance.key().map_name().clone(),
                map_instance_id: map_instance.key().map_instance(),
                x: dropped_item.x(),
                y: dropped_item.y(),
            },
        )?;
        server_state.insert_locked_map_item(map_item_id);
        Some(pending)
    }

    pub fn resend_inventory(&self, character: &Character) {
        self.inventory_service.send_inventory_list(character);
        self.reload_client_views(character);
    }

    fn reload_client_views(&self, character: &Character) {
        self.inventory_service.reload_equipped_item_sprites(character);
        self.character_service.reload_client_side_status(character);
        self.character_service.reload_client_side_hotkeys(character);
        self.character_service.reload_client_side_camera_view(character);
    }

    pub fn apply_db_job_outcome(
        &self,
        character: Option<&mut Character>,
        map_instance: Option<&MapInstance>,
        outcome: DbJobOutcome,
    ) -> Option<u32> {
        match outcome {
            DbJobOutcome::AddItems { pending, result } => {
                let char_id = pending.add_items.char_id;
                let origin = pending.origin.clone();
                let succeeded = result.is_ok();
                match character {
                    Some(character) => {
                        let _ = self.inventory_service.apply_added_items(character, pending, result);
                    }
                    None => debug!("Skipping item grant for character {char_id} who is no longer in game"),
                }
                match origin {
                    AddItemsOrigin::Event => None,
                    AddItemsOrigin::Pickup {
                        map_item_id,
                        x,
                        y,
                        map_name,
                        map_instance_id,
                        ..
                    } => {
                        if !succeeded {
                            return Some(map_item_id);
                        }
                        self.notify_item_picked_up(char_id, map_name, map_instance_id, x, y);
                        if let Some(map_instance) = map_instance {
                            map_instance.add_to_next_tick(MapEvent::RemoveDroppedItemFromMap(map_item_id));
                        }
                        None
                    }
                }
            }
            DbJobOutcome::RemoveItems { pending, result } => {
                let char_id = pending.remove_items.char_id;
                let succeeded = result.is_ok();
                let origin = pending.origin.clone();
                let dropped_without_character = pending.items.clone();
                let removed = match character {
                    Some(character) => self.inventory_service.apply_removed_items(character, pending, result).ok(),
                    None => {
                        debug!("Skipping item removal for character {char_id} who is no longer in game");
                        succeeded.then_some(dropped_without_character)
                    }
                };
                if let (Some(items), RemoveItemsOrigin::Drop { char_x, char_y, .. }, Some(map_instance)) = (removed, origin, map_instance) {
                    InventoryService::notify_items_dropped(map_instance, char_id, char_x, char_y, items);
                }
                None
            }
            DbJobOutcome::SlotCard { pending, result } => {
                match character {
                    Some(character) => self.inventory_service.apply_slot_card(character, pending, result),
                    None => debug!(
                        "Skipping card slotting for character {} who is no longer in game",
                        pending.args.char_id
                    ),
                }
                None
            }
            DbJobOutcome::ScriptZeny { delta, result } => {
                if let Some(character) = character {
                    self.character_service.apply_script_zeny(character, delta, result);
                }
                None
            }
            DbJobOutcome::SaveOnLeave { .. } => None,
            DbJobOutcome::LoadTemporaryBonuses { result } => {
                if let Some(character) = character {
                    self.character_service.apply_temporary_bonuses_loaded(character, result);
                }
                None
            }
            DbJobOutcome::ReloadInventory { result } => {
                if let Some(character) = character {
                    self.inventory_service.apply_inventory_reload(character, result);
                    self.reload_client_views(character);
                }
                None
            }
        }
    }

    fn notify_item_picked_up(&self, char_id: u32, map_name: String, map_instance_id: u8, x: u16, y: u16) {
        let mut packet_zc_notify_act = PacketZcNotifyAct::new();
        packet_zc_notify_act.set_gid(char_id);
        packet_zc_notify_act.set_action(ActionType::Itempickup.value() as u8);
        packet_zc_notify_act.set_start_time(get_tick_client());
        packet_zc_notify_act.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_name,
                map_instance_id,
                AreaNotificationRangeType::Fov { x, y, exclude_id: None },
                packet_zc_notify_act.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_act to client"));
    }
}
