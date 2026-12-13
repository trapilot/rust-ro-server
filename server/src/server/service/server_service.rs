use std::cell::RefCell;
use std::collections::HashSet;
use std::mem;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::SyncSender;

use configuration::configuration::StatusEffectConfig;
use models::enums::action::ActionType;
use models::enums::element::Element;
use models::enums::skill::SkillType;
use models::enums::skill_enums::SkillEnum;
use models::enums::{EnumWithMaskValueU8, EnumWithNumberValue};
use models::status::{Status, StatusSnapshot};
use models::status_bonus::BonusExpiry;
use movement::position::Position;
use packets::packets::{Packet, PacketZcDispel, PacketZcMsgStateChangeNoTimer};
use rathena_script_lang_interpreter::lang::vm::Vm;
use tokio::runtime::Runtime;

use crate::MAP_DIR;
use crate::repository::model::item_model::InventoryItemModel;
use crate::server::boot::map_loader::MapLoader;
use crate::server::map_instance_loop::MapInstanceLoop;
use crate::server::model::action::Damage;
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::game_event::{
    CharacterAddItems, CharacterChangeMap, CharacterMovement, CharacterRemoveFromMap, CharacterUseSkill, CharacterWarp, GameEvent,
};
use crate::server::model::events::inventory_tx::TxDispatched;
use crate::server::model::events::map_event::{MapEvent, MobKnockback};
use crate::server::model::map::{Map, RANDOM_CELL};
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{CHARACTER_MAX_MAP_ITEM_ID, MAP_INSTANCE_MAX_MAP_ITEM_ID, MapItemSnapshot, MapItemType, MapItems};
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::path::{manhattan_distance, path_search_client_side_algorithm};
use crate::server::model::status_effect::{
    ApplyOutcome, InflictSource, StatusEffectApplication, StatusInflictRequest, StatusLock, locks_of,
};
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
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_effect_notification::{
    StoreChange, character_unit_options, dot_damage_packet, knockback_dir, opts_of, status_change_packets,
};
use crate::server::service::status_effect_service::{
    InflictTarget, ResistanceReduction, apply_stat_down, basic_attack_sources, dot_damage_dealt, effective_aspd, effective_walk_delay,
    move_mode_walk_delay, resolve_inflict, snapshot_bonuses, when_hit_sources,
};
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;
use crate::util::packet::{NotifyAct, build_notify_act};
use crate::util::tick::get_tick;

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
    #[allow(clippy::too_many_arguments)]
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

    pub fn create_map_instance(&self, server_state: &mut ServerState, map: &'static Map, instance_id: u8) -> Arc<MapInstance> {
        info!(
            "create map instance: {} x_size: {}, y_size {}, length: {}",
            map.name(),
            map.x_size(),
            map.y_size(),
            map.length()
        );
        let start_sequence = CHARACTER_MAX_MAP_ITEM_ID + server_state.map_instances().len() as u32 * MAP_INSTANCE_MAX_MAP_ITEM_ID;
        let mut map_items = MapItems::new(start_sequence);

        let mut cells = MapLoader::generate_cells(map.name(), map.length() as usize, unsafe { MAP_DIR });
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
        map_instance_ref
    }

    /// Safe from any thread: it only queues, the game loop does the warp.
    pub fn request_warp(&self, destination_map: &str, x: u16, y: u16, char_id: u32) {
        self.server_task_queue.add_to_first_index(GameEvent::CharacterWarp(CharacterWarp {
            char_id,
            map_name: destination_map.to_string(),
            x,
            y,
        }));
    }

    /// Game loop thread only (or before the server runs), other threads use
    /// `request_warp`.
    pub(crate) fn schedule_warp_to_walkable_cell(
        &self,
        server_state: &mut ServerState,
        destination_map: &str,
        x: u16,
        y: u16,
        char_id: u32,
    ) {
        let Some(character) = server_state.get_character(char_id) else {
            warn!("Can't warp character {char_id}, it is not in server state");
            return;
        };
        let leave_current_map = CharacterRemoveFromMap {
            char_id,
            map_name: character.current_map_name().clone(),
            instance_id: character.current_map_instance(),
        };

        let map_name: String = Map::name_without_ext(destination_map);
        let map_instance = match server_state.get_map_instance(&map_name, 0) {
            Some(map_instance) => map_instance,
            None => {
                let Some(map) = self.configuration_service.maps().get(&map_name) else {
                    warn!("Can't warp character {char_id}, map {map_name} does not exist");
                    return;
                };
                self.create_map_instance(server_state, map, 0)
            }
        };

        self.server_task_queue.add_to_first_index(GameEvent::CharacterClearFov(char_id));
        self.server_task_queue
            .add_to_index(GameEvent::CharacterRemoveFromMap(leave_current_map), 0);
        debug!("Char enter on map {}", map_name);
        let (x, y) = if x == RANDOM_CELL.0 && y == RANDOM_CELL.1 {
            let walkable_cell = Map::find_random_walkable_cell(map_instance.cells(), map_instance.x_size());
            (walkable_cell.0, walkable_cell.1)
        } else {
            (x, y)
        };

        self.server_task_queue.add_to_index(
            GameEvent::CharacterChangeMap(CharacterChangeMap {
                char_id,
                new_map_name: destination_map.to_owned(),
                new_instance_id: map_instance.id(),
                new_position: Some(Position { x, y, dir: 3 }),
            }),
            2,
        );
    }

    pub fn character_attack(&self, server_state: &ServerState, tick: u128, character: &mut Character) {
        if !character.is_attacking() {
            return;
        }
        if !character.status_effects.can_attack() {
            character.clear_attack();
            return;
        }

        let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) else {
            character.clear_attack();
            return;
        };
        // The map loop publishes new views at any time: one view for the whole
        // attack, so a target found here can't vanish between two lookups.
        let view = map_instance.view();
        let Some(map_item) = server_state.map_item_in_view(character.attack().target, &map_instance, &view) else {
            character.clear_attack();
            return;
        };
        let Some(target_position) = server_state.map_item_x_y_in_view(&map_item, &map_instance, &view) else {
            character.clear_attack();
            return;
        };
        let range = character.status.attack_range();
        let is_in_range = range as i16 >= manhattan_distance(character.x, character.y, target_position.x, target_position.y) as i16 - 1;
        if !is_in_range && !character.is_moving() {
            let path = path_search_client_side_algorithm(
                map_instance.x_size(),
                map_instance.y_size(),
                map_instance.cells(),
                character.x,
                character.y,
                target_position.x,
                target_position.y,
            );
            let path = Movement::from_path(path, tick);
            let current_position = Position {
                x: character.x,
                y: character.y,
                dir: 0,
            };
            debug!(
                "Too far from target, moving from {} toward it: {}",
                current_position, target_position
            );
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    start_at: tick,
                    destination: target_position,
                    current_position,
                    path,
                    cancel_attack: false,
                }));
        } else if is_in_range {
            if character.is_moving() {
                self.character_service.cancel_movement(character, tick);
            }
            let Some(snapshot) = server_state.map_item_snapshot_in_view(map_item.id(), &view) else {
                character.clear_attack();
                return;
            };
            let mut maybe_damage = None;
            let mut on_hit_sources = vec![];
            if matches!(*map_item.object_type(), MapItemType::Mob) {
                let Some(mob_status) = server_state.map_item_mob_status_in_view(&map_item, &view) else {
                    character.clear_attack();
                    return;
                };
                let source_status = self.character_snapshot(character, tick);
                maybe_damage = self
                    .battle_service
                    .basic_attack(character, snapshot, &source_status, &mob_status, tick);
                if let Some(damage) = maybe_damage {
                    on_hit_sources = basic_attack_sources(
                        self.status_effect_config(),
                        damage.element,
                        &snapshot_bonuses(&source_status),
                        damage.damage,
                    );
                }
            }
            if let Some(damage) = maybe_damage {
                self.apply_damage(*map_item.object_type(), &map_instance, damage);
                self.queue_mob_inflict(&map_instance, character, damage.target_id, damage.element, on_hit_sources);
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
                                let mut packet_zc_msg_state_change =
                                    PacketZcMsgStateChangeNoTimer::new(self.configuration_service.packetver());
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

    /// Game loop thread only.
    pub fn character_apply_status_effect(
        &self,
        _server_state: &ServerState,
        character: &mut Character,
        application: StatusEffectApplication,
        tick: u128,
    ) -> ApplyOutcome {
        let opts_before = opts_of(&character.status_effects);
        let outcome = character
            .status_effects
            .apply(application, &self.configuration_service.config().game.status_effect, tick);
        if matches!(outcome, ApplyOutcome::Applied | ApplyOutcome::Refreshed) {
            self.notify_character_status_change(character, opts_before, StoreChange::Applied(application.effect), tick);
            let locks = locks_of(application.effect);
            if locks != 0 {
                self.character_service.end_posture(character);
            }
            if locks & StatusLock::NoMove.as_flag() != 0 && character.is_moving() {
                self.character_service.cancel_movement(character, tick);
                character.update_movement_complete();
            }
            if locks & StatusLock::NoAttack.as_flag() != 0 {
                character.clear_attack();
            }
            if locks & StatusLock::NoSkill.as_flag() != 0 {
                if character.skill_in_use.as_ref().is_some_and(|skill| skill.used_at_tick.is_none()) {
                    self.interrupt_cast(character);
                }
                character.clear_pending_skill();
            }
        }
        outcome
    }

    /// Game loop thread only.
    pub fn character_expire_status_effects(&self, character: &mut Character, tick: u128) {
        let opts_before = opts_of(&character.status_effects);
        let removed = character.status_effects.expire(self.status_effect_config(), tick);
        if !removed.is_empty() {
            self.notify_character_status_change(character, opts_before, StoreChange::Removed(&removed), tick);
        }
    }

    fn notify_character_status_change(&self, character: &Character, opts_before: (i16, i16), change: StoreChange, tick: u128) {
        let packets = status_change_packets(
            self.status_effect_config(),
            self.configuration_service.packetver(),
            character.char_id,
            character_unit_options(character),
            opts_before,
            &character.status_effects,
            change,
            tick,
        );
        self.character_service.notify_status_area(character, packets);
    }

    /// Tells only the character, so call it before the map change.
    pub fn character_clear_status_effects_for_map_change(&self, character: &mut Character, tick: u128) {
        let opts_before = opts_of(&character.status_effects);
        let removed = character.status_effects.clear_all();
        let packets = status_change_packets(
            self.status_effect_config(),
            self.configuration_service.packetver(),
            character.char_id,
            character_unit_options(character),
            opts_before,
            &character.status_effects,
            StoreChange::Removed(&removed),
            tick,
        );
        self.character_service.notify_status_self(character, packets);
    }

    pub fn character_snapshot(&self, character: &Character, tick: u128) -> StatusSnapshot {
        let mut snapshot = self.get_status_snapshot(&character.status, tick);
        let cfg = self.status_effect_config();
        let move_mode_percent = character
            .move_mode
            .speed_percent(&self.configuration_service.config().game.move_mode);
        let speed = move_mode_walk_delay(snapshot.speed(), move_mode_percent);
        snapshot.set_speed(effective_walk_delay(cfg, speed, &character.status_effects));
        snapshot.set_aspd(effective_aspd(cfg, snapshot.aspd(), &character.status_effects));
        apply_stat_down(cfg, &mut snapshot, &character.status_effects);
        snapshot
    }

    /// Game loop thread only.
    pub fn character_inflict_status(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        request: &StatusInflictRequest,
        rng: &mut fastrand::Rng,
        tick: u128,
    ) {
        if character.status.hp() == 0 {
            return;
        }
        let snapshot = self.character_snapshot(character, tick);
        let bonuses = snapshot_bonuses(&snapshot);
        let target = InflictTarget {
            level: character.status.base_level,
            element: *snapshot.element(),
            is_boss: false,
            bonuses: &bonuses,
            resistance_reduction: ResistanceReduction::of(self.status_effect_config(), &character.status_effects),
        };
        for application in resolve_inflict(self.status_effect_config(), request, &target, rng) {
            self.character_apply_status_effect(server_state, character, application, tick);
        }
    }

    /// Game loop thread only, before the effects expire.
    pub fn character_take_dot_ticks(&self, character: &mut Character, tick: u128) {
        let cfg = self.status_effect_config();
        for (effect, damage, _) in character.status_effects.due_dot_ticks(cfg, tick) {
            let hp = character.status.hp();
            if hp == 0 {
                break;
            }
            let damage = dot_damage_dealt(cfg, effect, hp, damage).min(hp);
            if damage == 0 {
                continue;
            }
            let number = dot_damage_packet(self.configuration_service.packetver(), character.char_id, damage);
            self.character_service.notify_status_area(character, vec![number]);
            if self.character_service.take_dot_damage(character, damage) {
                break;
            }
        }
    }

    /// Game loop thread only.
    pub fn character_take_hit(&self, server_state: &ServerState, character: &mut Character, damage: Damage, tick: u128) {
        // Death already cleared the effects, nothing more can happen to the corpse.
        if character.status.hp() == 0 {
            return;
        }
        self.character_service.end_posture(character);
        if character.is_moving() {
            self.character_service.cancel_movement(character, tick);
        }
        character.clear_pending_skill();
        character.timing.set_canmove_tick(tick + damage.damage_motion as u128);
        let opts_before = opts_of(&character.status_effects);
        let broken = character
            .status_effects
            .on_hit_by_element(damage.element, self.status_effect_config(), tick);
        if !broken.is_empty() {
            self.notify_character_status_change(character, opts_before, StoreChange::Removed(&broken), tick);
        }
        let died = self.character_service.take_damage(character, damage.damage);
        if died {
            // TODO: Handle character death - respawn logic,
            // etc.
            return;
        }
        self.reflect_when_hit(server_state, character, damage, tick);
    }

    /// `bAddEffWhenHit`: the attacking mob's map loop does the roll.
    fn reflect_when_hit(&self, server_state: &ServerState, character: &Character, damage: Damage, tick: u128) {
        let bonuses = snapshot_bonuses(&self.character_snapshot(character, tick));
        let sources = when_hit_sources(self.status_effect_config(), &bonuses, damage.damage);
        if sources.is_empty() {
            return;
        }
        if let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) {
            self.queue_mob_inflict(&map_instance, character, damage.attacker_id, Element::Neutral, sources);
        }
    }

    fn interrupt_cast(&self, character: &mut Character) {
        character.clear_skill_in_use();
        let mut packet_zc_dispel = PacketZcDispel::new(self.configuration_service.packetver());
        packet_zc_dispel.set_aid(character.char_id);
        packet_zc_dispel.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::from_character(
                character,
                mem::take(packet_zc_dispel.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_dispel to client"));
    }

    fn status_effect_config(&self) -> &'static StatusEffectConfig {
        &self.configuration_service.config().game.status_effect
    }

    /// Call right after queuing the hit's damage: the map loop keeps that
    /// order.
    fn queue_mob_inflict(
        &self,
        map_instance: &MapInstance,
        character: &Character,
        target_id: u32,
        attack_element: Element,
        sources: Vec<InflictSource>,
    ) {
        if sources.is_empty() {
            return;
        }
        map_instance.add_to_next_tick(MapEvent::MobInflictStatus(StatusInflictRequest {
            target_id,
            attacker_id: character.char_id,
            attacker_level: character.status.base_level,
            attack_element,
            sources,
        }));
    }

    /// Call after the hit's damage and status roll are queued.
    pub fn queue_mob_knockback(&self, map_instance: &MapInstance, character: &Character, target: MapItemSnapshot, damage_to_target: i32) {
        if damage_to_target <= 0 {
            return;
        }
        let cells = self.skill_knockback_cells(character);
        let Some(dir) = knockback_dir((character.x, character.y), (target.position.x, target.position.y)) else {
            return;
        };
        if cells == 0 {
            return;
        }
        map_instance.add_to_next_tick(MapEvent::MobKnockback(MobKnockback {
            mob_id: target.map_item.id(),
            attacker_id: character.char_id,
            dir,
            cells,
        }));
    }

    fn skill_knockback_cells(&self, character: &Character) -> u8 {
        let skill = &character.skill_in_use().skill;
        let config = self.configuration_service.get_skill_config(skill.id());
        let configured = config
            .knockback_per_level()
            .as_ref()
            .and_then(|per_level| per_level.get((skill.level() as usize).checked_sub(1)?))
            .or(config.knockback().as_ref())
            .copied()
            .unwrap_or(0);
        let max_cells = self.status_effect_config().entry("Knockback").and_then(|entry| entry.max_cells);
        configured.min(max_cells.unwrap_or(0) as u32) as u8
    }

    fn apply_damage(&self, map_item_type: MapItemType, map_instance: &Arc<MapInstance>, damage: Damage) {
        if matches!(map_item_type, MapItemType::Mob) {
            map_instance.add_to_next_tick(MapEvent::MobDamage(damage));
        }
    }

    pub fn get_status_snapshot(&self, status: &Status, _tick: u128) -> StatusSnapshot {
        self.status_service.to_snapshot(status)
    }

    pub fn character_start_use_skill(
        &self,
        server_state: &ServerState,
        character: &mut Character,
        character_use_skill: CharacterUseSkill,
        tick: u128,
    ) {
        if character.is_using_skill() || !character.status_effects.can_use_skill() {
            return;
        }
        let target = Self::get_target(server_state, character, Some(character_use_skill.target_id));
        if target.is_none() {
            return;
        }
        let target_snapshot = target.as_ref().unwrap();

        let skill_enum = SkillEnum::from_id(character_use_skill.skill_id);
        let skill = skills::skill_enums::to_object(skill_enum, character_use_skill.skill_level);
        if skill.is_none() {
            return;
        }
        let skill = skill.unwrap();
        self.character_service.end_posture(character);
        let skill_range = skill.range();
        let effective_range = if skill_range < 0 {
            character.status.attack_range() as i8
        } else {
            skill_range
        };

        let is_in_range = effective_range as i16
            >= manhattan_distance(character.x, character.y, target_snapshot.position.x, target_snapshot.position.y) as i16 - 1;

        if !is_in_range {
            if character.is_moving() {
                self.character_service.cancel_movement(character, tick);
            }
            character.set_pending_skill(
                character_use_skill.target_id,
                character_use_skill.skill_id,
                character_use_skill.skill_level,
            );
            let maybe_map_instance = server_state.get_map_instance(character.current_map_name(), character.current_map_instance());
            let map_instance = maybe_map_instance.as_ref().unwrap();
            let path = path_search_client_side_algorithm(
                map_instance.x_size(),
                map_instance.y_size(),
                map_instance.cells(),
                character.x,
                character.y,
                target_snapshot.position.x,
                target_snapshot.position.y,
            );
            let path = Movement::from_path(path, tick);
            let current_position = Position {
                x: character.x,
                y: character.y,
                dir: 0,
            };
            self.movement_task_queue
                .add_to_first_index(GameEvent::CharacterMove(CharacterMovement {
                    char_id: character.char_id,
                    start_at: tick,
                    destination: target_snapshot.position,
                    current_position,
                    path,
                    cancel_attack: false,
                }));
            return;
        }

        if character.is_moving() {
            self.character_service.cancel_movement(character, tick);
        }
        let source_status = self.character_snapshot(character, tick);
        let skill_use_response = self.skill_service.start_use_skill(
            character,
            target,
            &source_status,
            self.get_target_status(server_state, character, Some(character_use_skill.target_id), tick)
                .as_ref(),
            character_use_skill.skill_id,
            character_use_skill.skill_level,
            tick,
        );
        if skill_use_response.is_valid() && skill_use_response.has_no_delay() {
            self.character_use_skill(server_state, tick, character);
        }
    }

    pub fn character_pending_skill(&self, server_state: &ServerState, tick: u128, character: &mut Character) {
        if !character.has_pending_skill() {
            return;
        }
        if !character.status_effects.can_use_skill() {
            character.clear_pending_skill();
            return;
        }
        let pending = *character.pending_skill();
        let target = Self::get_target(server_state, character, Some(pending.target_id));
        if target.is_none() {
            character.clear_pending_skill();
            return;
        }
        let target_snapshot = target.as_ref().unwrap();

        let skill_enum = SkillEnum::from_id(pending.skill_id);
        let skill = skills::skill_enums::to_object(skill_enum, pending.skill_level);
        if skill.is_none() {
            character.clear_pending_skill();
            return;
        }
        let skill = skill.unwrap();
        let skill_range = skill.range();
        let effective_range = if skill_range < 0 {
            character.status.attack_range() as i8
        } else {
            skill_range
        };

        let is_in_range = effective_range as i16
            >= manhattan_distance(character.x, character.y, target_snapshot.position.x, target_snapshot.position.y) as i16 - 1;

        if is_in_range {
            character.clear_pending_skill();
            if character.is_moving() {
                self.character_service.cancel_movement(character, tick);
            }
            let source_status = self.character_snapshot(character, tick);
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
                self.character_use_skill(server_state, tick, character);
            }
        }
    }

    pub fn character_use_skill(&self, server_state: &ServerState, tick: u128, character: &mut Character) {
        if !character.is_using_skill() {
            return;
        }
        if character.skill_has_been_used() {
            self.skill_service.after_skill_used(character, tick);
        } else {
            let target = Self::get_target(server_state, character, character.skill_in_use().target);
            let source_status = self.character_snapshot(character, tick);
            let skill_use_response = self.skill_service.do_use_skill(
                character,
                target,
                &source_status,
                self.get_target_status(server_state, character, character.skill_in_use().target, tick)
                    .as_ref(),
                tick,
            );
            if let Some(skill_use_response) = skill_use_response {
                if skill_use_response.skill_type == SkillType::Offensive {
                    let maybe_map_instance = server_state.get_map_instance(character.current_map_name(), character.current_map_instance());
                    let map_instance = maybe_map_instance.as_ref().unwrap();
                    let target_type = *target.unwrap().map_item.object_type();
                    let damage = skill_use_response.to_damage();
                    self.apply_damage(target_type, map_instance, damage);
                    if matches!(target_type, MapItemType::Mob) {
                        self.queue_mob_inflict(
                            map_instance,
                            character,
                            damage.target_id,
                            damage.element,
                            skill_use_response.status_on_hit,
                        );
                        self.queue_mob_knockback(map_instance, character, target.unwrap(), skill_use_response.damage_to_target);
                    }
                }
                if !skill_use_response.bonuses.is_empty() {
                    character.status.temporary_bonuses.merge(skill_use_response.bonuses);
                    self.server_task_queue
                        .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
                }
            }
        }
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
    pub(crate) fn get_target_status(
        &self,
        server_state: &ServerState,
        character: &Character,
        target_id: Option<u32>,
        tick: u128,
    ) -> Option<StatusSnapshot> {
        let target_id = target_id?;
        if let Some(target) = server_state.characters().get(&target_id) {
            return Some(self.get_status_snapshot(&target.status, tick));
        }
        let map_instance = server_state.get_map_instance(character.current_map_name(), character.current_map_instance())?;
        let view = map_instance.view();
        let map_item = server_state.map_item_in_view(target_id, &map_instance, &view)?;
        server_state.map_item_mob_status_in_view(&map_item, &view)
    }

    pub fn character_pickup_item(
        &self,
        server_state: &mut ServerState,
        character: &mut Character,
        map_item_id: u32,
        map_instance: &MapInstance,
    ) -> TxDispatched {
        // Avoid item to be pickup twice
        if server_state.contains_locked_map_item(map_item_id) {
            warn!(
                "Map item {} is planned to be removed from map instance, can't pick it",
                map_item_id
            );
            return TxDispatched::No;
        }
        // Limit pickable item on items present in player fov
        if character.is_map_item_in_fov(map_item_id) {
            let published_item = map_instance.view().get_dropped_item(map_item_id).copied();
            if let Some(dropped_item) = published_item {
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
                        return TxDispatched::No;
                    }
                }
                server_state.insert_locked_map_item(map_item_id);
                let item = self.configuration_service.get_item(dropped_item.item_id);
                let dispatched = self.inventory_service.add_items_in_inventory(
                    CharacterAddItems {
                        char_id: character.char_id,
                        should_perform_check: true,
                        buy: false,
                        items: vec![InventoryItemModel::from_item_model(
                            item,
                            dropped_item.amount as i16,
                            dropped_item.is_identified,
                        )],
                    },
                    character,
                );
                let packet_zc_notify_act = build_notify_act(
                    self.configuration_service.packetver(),
                    NotifyAct {
                        gid: character.char_id,
                        action: ActionType::Itempickup.value() as u8,
                        ..Default::default()
                    },
                );
                self.client_notification_sender
                    .send(Notification::Area(AreaNotification::new(
                        map_instance.key().map_name().clone(),
                        map_instance.key().map_instance(),
                        AreaNotificationRangeType::Fov {
                            x: dropped_item.x(),
                            y: dropped_item.y(),
                            exclude_id: None,
                        },
                        packet_zc_notify_act,
                    )))
                    .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_act to client"));
                map_instance.add_to_next_tick(MapEvent::RemoveDroppedItemFromMap(map_item_id));
                return dispatched;
            }
            TxDispatched::No
        } else {
            warn!(
                "Character {} tried to loot item with map item id {} not in his fov",
                character.char_id, map_item_id
            );
            TxDispatched::No
        }
    }
}
