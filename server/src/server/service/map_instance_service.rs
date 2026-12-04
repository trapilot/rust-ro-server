use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use models::enums::action::ActionType;
use models::enums::mob::MobMode;
use models::enums::vanish::VanishType;
use models::enums::{EnumWithMaskValueU8, EnumWithNumberValue};
use models::item::DroppedItem;
use movement::position::Position;
use packets::packets::{Packet, PacketZcItemDisappear, PacketZcItemFallEntry, PacketZcNotifyMove, PacketZcNotifyVanish, PacketZcStopMove};

use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::map_instance_loop::MAP_LOOP_TICK_RATE;
use crate::server::model::action::Damage;
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, Notification};
use crate::server::model::events::game_event::{CharacterKillMonster, GameEvent};
use crate::server::model::events::map_event::{CharacterDropItems, MapEvent, MobAttackCharacter, MobDropItems, MobKnockback, MobLocation};
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::MapItemSnapshot;
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::status::StatusFromDb;
use crate::server::model::status_effect::{ApplyOutcome, StatusEffectApplication, StatusInflictRequest, StatusLock, locks_of};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::mob_service::{MobAIAction, MobService};
use crate::server::service::status_effect_notification::{
    StoreChange, UnitOptions, dot_damage_packet, knockback_destination, knockback_immune, opts_of, status_change_packets, walkable_in,
};
use crate::server::service::status_effect_service::{
    InflictTarget, ResistanceReduction, basic_attack_sources, dot_damage_dealt, effective_walk_delay, resolve_inflict,
};
use crate::server::state::map_instance::MapInstanceState;
use crate::server::state::mob::{Mob, MobAction, MobMovement};
use crate::util::packet::{NotifyAct, build_notify_act};
use crate::util::tick::{delayed_tick, get_tick, get_tick_client};

pub struct MapInstanceService {
    client_notification_sender: SyncSender<Notification>,
    configuration_service: &'static GlobalConfigService,
    mob_service: MobService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
}

impl MapInstanceService {
    pub(crate) fn new(
        client_notification_sender: SyncSender<Notification>,
        configuration_service: &'static GlobalConfigService,
        mob_service: MobService,
        server_task_queue: Arc<TasksQueue<GameEvent>>,
    ) -> Self {
        MapInstanceService {
            client_notification_sender,
            configuration_service,
            mob_service,
            server_task_queue,
        }
    }

    pub fn spawn_mobs(&self, map: &Map, map_instance_state: &mut MapInstanceState) {
        for mob_spawn in map.mob_spawns().iter() {
            let spawned = {
                let mob_spawn_track = map_instance_state.mob_spawns_tracks().get(&mob_spawn.id).unwrap();
                if mob_spawn_track.spawned_amount >= mob_spawn.to_spawn_amount {
                    continue;
                }
                if mob_spawn.has_delay() {
                    // TODO check when respawn is planned
                }
                mob_spawn.to_spawn_amount - mob_spawn_track.spawned_amount
            };
            let mut cell: (u16, u16);
            for _ in 0..spawned {
                if mob_spawn.is_fixed_position() {
                    cell = (mob_spawn.x, mob_spawn.y);
                } else {
                    // if mob_spawn.is_zone_constraint() {
                    // TODO implement constraint zone
                    cell = Map::find_random_walkable_cell(map_instance_state.cells(), map.x_size());
                }
                let mob_map_item_id = map_instance_state.map_items_mut().generate_id();
                let mob = Mob::new(
                    mob_map_item_id,
                    cell.0,
                    cell.1,
                    mob_spawn.mob_id,
                    mob_spawn.id,
                    mob_spawn.info.name.clone(),
                    mob_spawn.info.name_english.clone(),
                    mob_spawn.info.damage_motion as u32,
                    StatusFromDb::from_mob_model(&mob_spawn.info),
                    mob_spawn.info.mode as u32,
                    mob_spawn.info.range1 as u16,
                    mob_spawn.info.range3 as u16,
                    mob_spawn.info.atk_delay as u32,
                    mob_spawn.info.atk_motion as u32,
                    mob_spawn.info.atk1 as u16,
                    mob_spawn.info.atk2 as u16,
                );

                debug!("Spawning mob {}", mob_map_item_id);
                map_instance_state.insert_mob(mob);
                // END
                let mob_spawn_track = map_instance_state.mob_spawns_tracks_mut().get_mut(&mob_spawn.id).unwrap();
                mob_spawn_track.increment_spawn();
            }
        }
    }

    pub fn update_mobs_fov(&self, map_instance_state: &mut MapInstanceState, characters: Vec<MapItemSnapshot>) {
        map_instance_state.update_characters(characters);
    }

    pub fn mobs_action(&self, map_instance_state: &mut MapInstanceState, map_instance_task_queue: Arc<TasksQueue<MapEvent>>, tick: u128) {
        let start_time = get_tick_client();
        let mut mob_movements: Vec<MobMovement> = Vec::with_capacity(map_instance_state.mobs().len() / 2);
        let mut mob_attacks: Vec<MobAttackCharacter> = Vec::new();
        let cells = map_instance_state.cells_arc();
        let characters: Vec<MapItemSnapshot> = map_instance_state.characters().to_vec();
        let x_size = map_instance_state.x_size();
        let y_size = map_instance_state.y_size();

        if !characters.is_empty() {
            debug!(
                "mobs_action: {} characters on map {}, {} mobs",
                characters.len(),
                map_instance_state.key().map_name(),
                map_instance_state.mobs().len()
            );
        }

        for mob in map_instance_state.mobs_mut().values_mut() {
            if let Some(action) = self.mob_service.action_ai(mob, &characters, cells.as_ref(), x_size, y_size, tick) {
                match action {
                    MobAIAction::Move(movement) => mob_movements.push(movement),
                    MobAIAction::Attack(attack) => mob_attacks.push(attack),
                }
            }
        }

        for mob_movement in mob_movements {
            let mut packet_zc_notify_move = PacketZcNotifyMove::new(self.configuration_service.packetver());
            packet_zc_notify_move.set_gid(mob_movement.id);
            packet_zc_notify_move.move_data = mob_movement.from.to_move_data(&mob_movement.to);
            packet_zc_notify_move.set_move_start_time(start_time);
            packet_zc_notify_move.fill_raw();
            #[cfg(feature = "debug_mob_movement")]
            {
                info!(
                    "Mob {} moving from {} to {}. Notify area around {},{}",
                    mob_movement.id, mob_movement.from, mob_movement.to, mob_movement.from.x, mob_movement.from.y
                );
            }
            self.client_notification_sender
                .send(Notification::Area(AreaNotification::new(
                    map_instance_state.key().map_name().clone(),
                    map_instance_state.key().map_instance(),
                    AreaNotificationRangeType::Fov {
                        x: mob_movement.from.x,
                        y: mob_movement.from.y,
                        exclude_id: None,
                    },
                    packet_zc_notify_move.raw,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_move to client"));
        }

        for attack in mob_attacks {
            map_instance_task_queue.add_to_first_index(MapEvent::MobAttackCharacter(attack));
        }
    }

    pub fn mob_attack_character(&self, map_instance_state: &MapInstanceState, attack: MobAttackCharacter, tick: u128) {
        let packet = build_notify_act(
            self.configuration_service.packetver(),
            NotifyAct {
                gid: attack.mob_id,
                target_gid: attack.target_char_id,
                action: ActionType::Attack.value() as u8,
                attack_mt: (attack.attack_motion / 2) as i32,
                attacked_mt: (attack.attack_motion / 2) as i32,
                damage: attack.damage as i32,
                count: 1,
            },
        );

        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_instance_state.key().map_name().clone(),
                map_instance_state.key().map_instance(),
                AreaNotificationRangeType::Fov {
                    x: attack.mob_x,
                    y: attack.mob_y,
                    exclude_id: None,
                },
                packet,
            )))
            .unwrap_or_else(|_| error!("Failed to send mob attack notification"));

        let damage_delay = attack.attack_motion as u128 / 2;
        let damage_tick = delayed_tick(damage_delay, GAME_TICK_RATE);
        const PLAYER_DAMAGE_MOTION: u32 = 480;
        self.server_task_queue.add_to_index(
            GameEvent::CharacterDamage(Damage {
                target_id: attack.target_char_id,
                attacker_id: attack.mob_id,
                damage: attack.damage,
                attacked_at: tick + damage_delay,
                damage_motion: PLAYER_DAMAGE_MOTION,
                element: attack.element,
            }),
            damage_tick,
        );
        let cfg = &self.configuration_service.config().game.status_effect_wuxia;
        let sources = basic_attack_sources(cfg, attack.element, &[], attack.damage);
        if !sources.is_empty() {
            // Same index, right behind the damage: the game loop keeps that order.
            self.server_task_queue.add_to_index(
                GameEvent::CharacterInflictStatus(StatusInflictRequest {
                    target_id: attack.target_char_id,
                    attacker_id: attack.mob_id,
                    attacker_level: attack.level,
                    attack_element: attack.element,
                    sources,
                }),
                damage_tick,
            );
        }
    }

    pub fn mob_being_attacked(
        &self,
        map_instance_state: &mut MapInstanceState,
        damage: Damage,
        map_instance_tasks_queue: Arc<TasksQueue<MapEvent>>,
        tick: u128,
    ) {
        let map_key = map_instance_state.key().clone();
        let mobs = map_instance_state.mobs_mut();
        if let Some(mob) = mobs.get_mut(&damage.target_id) {
            if !mob.is_present() {
                return;
            }
            let cfg = &self.configuration_service.config().game.status_effect_wuxia;
            let opts_before = opts_of(&mob.status_effects);
            let broken = mob.status_effects.on_hit_by_element(damage.element, cfg, tick);
            mob.add_attack(damage.attacker_id, damage.damage);
            // A dead mob vanishes, there is nothing left to update.
            if !broken.is_empty() && !mob.should_die() {
                self.notify_mob_status_change(&map_key, mob, opts_before, StoreChange::Removed(&broken), tick);
            }
            mob.last_attacked_at = tick;
            // Transition to flinching state and set attacker as target for retaliation
            mob.transition_to_flinching_with_attacker(damage.attacker_id, tick);
            if mob.should_die() {
                let delay = damage.attacked_at - tick;
                let id = mob.id;
                self.kill_mob(map_instance_state, id, &map_instance_tasks_queue, delay);
            }
        }
    }

    pub fn kill_all_mobs(
        &self,
        map_instance_state: &mut MapInstanceState,
        map_instance_tasks_queue: Arc<TasksQueue<MapEvent>>,
        char_id: u32,
    ) {
        let mut ids: Vec<u32> = Vec::with_capacity(map_instance_state.mobs().len());
        for (id, mob) in map_instance_state.mobs_mut().iter_mut() {
            if !mob.is_present() {
                continue;
            }
            debug!("Killing mob {}", id);
            mob.status.set_hp(0);
            mob.add_attack(char_id, 9999);
            Self::add_to_delayed_tick(
                map_instance_tasks_queue.as_ref(),
                MapEvent::MobDeathClientNotification(MobLocation {
                    mob_id: mob.id,
                    x: mob.x,
                    y: mob.y,
                }),
                0,
            );
            ids.push(*id);
        }
        for id in ids {
            self.mob_die(map_instance_state, id, 0);
        }
    }

    pub fn mob_die(&self, map_instance_state: &mut MapInstanceState, id: u32, delay: u128) {
        let spawn_id = {
            let instance_key = map_instance_state.key().clone();
            let mob = map_instance_state
                .mobs_mut()
                .get_mut(&id)
                .unwrap_or_else(|| panic!("can't find mob with id {}", id));
            let mob_model = self.configuration_service.get_mob(mob.mob_id as i32);
            self.server_task_queue.add_to_index(
                GameEvent::CharacterKillMonster(CharacterKillMonster {
                    char_id: mob.attacker_with_higher_damage(),
                    mob_id: mob.mob_id,
                    mob_x: mob.x,
                    mob_y: mob.y,
                    map_instance_key: instance_key,
                    mob_base_exp: mob_model.exp as u32,
                    mob_job_exp: mob_model.job_exp as u32,
                }),
                delayed_tick(delay, GAME_TICK_RATE),
            );
            mob.set_to_remove();
            mob.spawn_id
        };
        if let Some(spawn) = map_instance_state.mob_spawns_tracks_mut().get_mut(&spawn_id) {
            spawn.decrement_spawn();
        }
    }

    pub fn remove_dead_mobs(&self, map_instance_state: &mut MapInstanceState) {
        let mobs_to_remove = {
            let mobs = map_instance_state.mobs_mut();
            mobs.iter()
                .filter(|(_k, mob)| !mob.is_present())
                .map(|(k, _)| *k)
                .collect::<Vec<u32>>()
        };
        mobs_to_remove.iter().for_each(|mob| {
            debug!("Remove dead mob {}", mob);
            map_instance_state.remove_mob(*mob);
        });
    }

    pub fn mobs_movement(&self, map_instance_state: &mut MapInstanceState, tick: u128) {
        self.remove_dead_mobs(map_instance_state);
        let mobs = map_instance_state.mobs_mut();
        for mob in mobs.values_mut() {
            // Update flinch state - transition to Idle when done
            mob.update_flinch(tick);

            // Skip movement if not moving
            if !mob.is_moving() || !mob.status_effects.can_move() {
                continue;
            }

            let cfg = &self.configuration_service.config().game.status_effect_wuxia;
            let speed = effective_walk_delay(cfg, mob.status.speed(), &mob.status_effects);
            if let Some(movement) = mob.peek_movement() {
                if tick >= movement.move_at() {
                    // Check state machine - skip if flinching
                    if !mob.can_move(tick) || mob.is_flinching() {
                        #[cfg(feature = "debug_mob_movement")]
                        {
                            info!("Mob delayed movement because he is flinching");
                        }
                        continue;
                    }
                    let movement = mob.pop_movement().unwrap();
                    #[cfg(feature = "debug_mob_movement")]
                    {
                        info!("mob {} move {} at {}", mob.id, movement.position(), movement.move_at());
                    }
                    mob.set_last_moved_at(tick);
                    mob.update_position(movement.position().x, movement.position().y);

                    if let Some(next_movement) = mob.peek_mut_movement() {
                        next_movement.set_move_at(tick + Movement::delay(speed, next_movement.is_diagonal()))
                    } else {
                        // Movement complete - transition to Idle
                        mob.update_movement_complete();
                    }
                }
            }
        }
    }

    pub fn mob_apply_status_effect(
        &self,
        map_key: &MapInstanceKey,
        mob: &mut Mob,
        application: StatusEffectApplication,
        tick: u128,
    ) -> ApplyOutcome {
        let opts_before = opts_of(&mob.status_effects);
        let outcome = mob
            .status_effects
            .apply(application, &self.configuration_service.config().game.status_effect_wuxia, tick);
        if matches!(outcome, ApplyOutcome::Applied | ApplyOutcome::Refreshed) {
            self.notify_mob_status_change(map_key, mob, opts_before, StoreChange::Applied(application.effect), tick);
            let locks = locks_of(application.effect);
            if locks & StatusLock::NoMove.as_flag() != 0 {
                let stopped_mid_walk = mob.is_moving();
                mob.clear_movement();
                mob.update_movement_complete();
                if stopped_mid_walk {
                    self.notify_mob_stop(map_key, mob);
                }
            }
            // target_id survives, so the mob resumes on its target once free.
            if locks & StatusLock::NoAttack.as_flag() != 0 && (mob.is_attacking() || mob.is_chasing()) {
                mob.action = MobAction::Idle;
            }
        }
        outcome
    }

    /// Map instance loop thread only.
    pub fn mob_knockback(&self, map_instance_state: &mut MapInstanceState, knockback: MobKnockback) {
        let map_key = map_instance_state.key().clone();
        let (x_size, y_size) = (map_instance_state.x_size(), map_instance_state.y_size());
        let cells = map_instance_state.cells_arc();
        // The hit queued ahead of this can have killed it.
        let alive = |mob: &&mut Mob| mob.is_present() && mob.hp() > 0;
        let Some(mob) = map_instance_state.mobs_mut().get_mut(&knockback.mob_id).filter(alive) else {
            return;
        };
        if knockback_immune(MobMode::is_boss(mob.mode), &[]) {
            return;
        }
        let from = (mob.x, mob.y);
        let walkable = walkable_in(&cells, x_size);
        let (x, y) = knockback_destination(from, knockback.dir, knockback.cells, x_size, y_size, walkable);
        if (x, y) == from {
            return;
        }
        mob.clear_movement();
        mob.update_movement_complete();
        mob.update_position(x, y);
        self.notify_mob_stop(&map_key, mob);
    }

    fn notify_mob_stop(&self, map_key: &MapInstanceKey, mob: &Mob) {
        let mut packet_zc_stop_move = PacketZcStopMove::new(self.configuration_service.packetver());
        packet_zc_stop_move.set_aid(mob.id);
        packet_zc_stop_move.set_x_pos(mob.x as i16);
        packet_zc_stop_move.set_y_pos(mob.y as i16);
        packet_zc_stop_move.fill_raw();
        self.notify_mob_area(map_key, mob.x, mob.y, packet_zc_stop_move.raw);
    }

    /// Map instance loop thread only, before the effects expire.
    pub fn mobs_take_dot_ticks(&self, map_instance_state: &mut MapInstanceState, queue: &TasksQueue<MapEvent>, tick: u128) {
        let cfg = &self.configuration_service.config().game.status_effect_wuxia;
        let due: Vec<_> = map_instance_state
            .mobs_mut()
            .iter_mut()
            .map(|(id, mob)| (*id, mob.status_effects.due_dot_ticks(cfg, tick)))
            .filter(|(_, ticks)| !ticks.is_empty())
            .collect();
        for (mob_id, ticks) in due {
            for (effect, damage, source_id) in ticks {
                let Some(hp) = map_instance_state.mobs().get(&mob_id).map(|mob| mob.hp()) else {
                    break;
                };
                let damage = dot_damage_dealt(cfg, effect, hp, damage);
                self.mob_take_dot_damage(map_instance_state, mob_id, damage, source_id, queue);
            }
        }
    }

    pub fn mob_take_dot_damage(
        &self,
        map_instance_state: &mut MapInstanceState,
        mob_id: u32,
        damage: u32,
        source_id: u32,
        queue: &TasksQueue<MapEvent>,
    ) {
        let map_key = map_instance_state.key().clone();
        // A dead mob stays in the map until the next movement pass.
        let Some(mob) = map_instance_state.mobs_mut().get_mut(&mob_id).filter(|mob| mob.is_present()) else {
            return;
        };
        let dealt = damage.min(mob.hp());
        if dealt > 0 {
            let number = dot_damage_packet(self.configuration_service.packetver(), mob_id, dealt);
            self.notify_mob_area(&map_key, mob.x, mob.y, number);
        }
        mob.add_attack(source_id, damage);
        if mob.should_die() {
            self.kill_mob(map_instance_state, mob_id, queue, 0);
        }
    }

    fn kill_mob(&self, map_instance_state: &mut MapInstanceState, mob_id: u32, queue: &TasksQueue<MapEvent>, delay: u128) {
        let Some(mob) = map_instance_state.mobs().get(&mob_id) else {
            return;
        };
        let location = MobLocation {
            mob_id,
            x: mob.x,
            y: mob.y,
        };
        Self::add_to_delayed_tick(queue, MapEvent::MobDeathClientNotification(location), delay);
        self.mob_die(map_instance_state, mob_id, delay / 2);
    }

    /// Map instance loop thread only.
    pub fn mob_inflict_status(&self, map_instance_state: &mut MapInstanceState, request: &StatusInflictRequest, tick: u128) {
        let map_key = map_instance_state.key().clone();
        let Some((mob, rng)) = map_instance_state.mob_and_status_rng_mut(request.target_id) else {
            return;
        };
        // A hit queued before this request can have killed it.
        if !mob.is_present() {
            return;
        }
        let cfg = &self.configuration_service.config().game.status_effect_wuxia;
        let target = InflictTarget {
            level: self.mob_level(mob),
            element: *mob.status.element(),
            is_boss: MobMode::is_boss(mob.mode),
            bonuses: &[],
            resistance_reduction: ResistanceReduction::of(cfg, &mob.status_effects),
        };
        for application in resolve_inflict(cfg, request, &target, rng) {
            self.mob_apply_status_effect(&map_key, mob, application, tick);
        }
    }

    fn mob_level(&self, mob: &Mob) -> u32 {
        self.configuration_service.get_mob(mob.mob_id as i32).level.max(0) as u32
    }

    pub fn mobs_expire_status_effects(&self, map_instance_state: &mut MapInstanceState, tick: u128) {
        let status_effect_config = &self.configuration_service.config().game.status_effect_wuxia;
        let map_key = map_instance_state.key().clone();
        for mob in map_instance_state.mobs_mut().values_mut() {
            let opts_before = opts_of(&mob.status_effects);
            let removed = mob.status_effects.expire(status_effect_config, tick);
            if !removed.is_empty() && mob.is_present() {
                self.notify_mob_status_change(&map_key, mob, opts_before, StoreChange::Removed(&removed), tick);
            }
        }
    }

    fn notify_mob_status_change(&self, map_key: &MapInstanceKey, mob: &Mob, opts_before: (i16, i16), change: StoreChange, tick: u128) {
        let packets = status_change_packets(
            &self.configuration_service.config().game.status_effect_wuxia,
            self.configuration_service.packetver(),
            mob.id,
            UnitOptions::default(),
            opts_before,
            &mob.status_effects,
            change,
            tick,
        );
        for packet in packets {
            self.notify_mob_area(map_key, mob.x, mob.y, packet);
        }
    }

    fn notify_mob_area(&self, map_key: &MapInstanceKey, x: u16, y: u16, packet: Vec<u8>) {
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_key.map_name().clone(),
                map_key.map_instance(),
                AreaNotificationRangeType::Fov { x, y, exclude_id: None },
                packet,
            )))
            .unwrap_or_else(|_| error!("Failed to send mob notification to area"));
    }

    pub fn mob_die_client_notification(&self, map_instance_state: &MapInstanceState, mob_location: MobLocation) {
        let mut packet_zc_notify_vanish = PacketZcNotifyVanish::new(self.configuration_service.packetver());
        packet_zc_notify_vanish.set_gid(mob_location.mob_id);
        packet_zc_notify_vanish.set_atype(VanishType::Die.value() as u8);
        packet_zc_notify_vanish.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_instance_state.key().map_name().clone(),
                map_instance_state.key().map_instance(),
                AreaNotificationRangeType::Fov {
                    x: mob_location.x,
                    y: mob_location.y,
                    exclude_id: None,
                },
                packet_zc_notify_vanish.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_notify_vanish to client"));
    }

    pub fn mob_drop_items_and_send_packet(&self, map_instance_state: &mut MapInstanceState, mob_drop_items: MobDropItems) {
        let item_to_drop = self.mob_drop_items(map_instance_state, mob_drop_items);
        self.notify_drop_items(map_instance_state, mob_drop_items.mob_x, mob_drop_items.mob_y, item_to_drop);
    }

    pub fn character_drop_items_and_send_packet(&self, map_instance_state: &mut MapInstanceState, char_drop_items: CharacterDropItems) {
        let mut rng = fastrand::Rng::new();
        let mut item_to_drop: Vec<DroppedItem> = vec![];
        for (item, removal_information) in char_drop_items.item_removal_info {
            item_to_drop.push(self.drop_items(
                map_instance_state,
                &mut rng,
                char_drop_items.char_x,
                char_drop_items.char_y,
                item.item_id,
                item.is_identified,
                removal_information.amount as u16,
                Some(char_drop_items.owner_id),
            ));
        }
        self.notify_drop_items(map_instance_state, char_drop_items.char_x, char_drop_items.char_y, item_to_drop);
    }

    pub fn notify_drop_items(&self, map_instance_state: &mut MapInstanceState, x: u16, y: u16, item_to_drop: Vec<DroppedItem>) {
        let mut packets = vec![];
        for item in item_to_drop.iter() {
            let mut packet_zc_item_fall_entry = PacketZcItemFallEntry::new(self.configuration_service.packetver());
            packet_zc_item_fall_entry.set_itid(item.item_id as u16);
            packet_zc_item_fall_entry.set_itaid(item.map_item_id);
            packet_zc_item_fall_entry.set_x_pos(item.location.x as i16);
            packet_zc_item_fall_entry.set_y_pos(item.location.y as i16);
            packet_zc_item_fall_entry.set_sub_x(item.sub_location.x as u8);
            packet_zc_item_fall_entry.set_sub_y(item.sub_location.y as u8);
            packet_zc_item_fall_entry.set_is_identified(item.is_identified);
            packet_zc_item_fall_entry.set_count(item.amount as i16);
            packet_zc_item_fall_entry.fill_raw();
            packets.extend(packet_zc_item_fall_entry.raw);
        }
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_instance_state.key().map_name().clone(),
                map_instance_state.key().map_instance(),
                AreaNotificationRangeType::Fov { x, y, exclude_id: None },
                packets,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_item_fall_entry to client"));
    }

    pub fn mob_drop_items(&self, map_instance_state: &mut MapInstanceState, mob_drop_items: MobDropItems) -> Vec<DroppedItem> {
        let mut rng = fastrand::Rng::new();
        let mob = self.configuration_service.get_mob(mob_drop_items.mob_id as i32);
        let mut item_to_drop: Vec<DroppedItem> = vec![];
        for drop in mob.drops.iter() {
            let drop_rate = if drop.is_card {
                (drop.rate as f32 * self.configuration_service.config().game.drop_rate_card).round() as u16
            } else {
                (drop.rate as f32 * self.configuration_service.config().game.drop_rate).round() as u16
            };
            if drop_rate >= 10000 || rng.u16(1..=10000) > 10000 - drop_rate {
                let item = self.configuration_service.get_item(drop.item_id);
                item_to_drop.push(self.drop_items(
                    map_instance_state,
                    &mut rng,
                    mob_drop_items.mob_x,
                    mob_drop_items.mob_y,
                    drop.item_id,
                    !item.item_type.should_be_identified_when_dropped(),
                    1,
                    Some(mob_drop_items.owner_id),
                ));
            }
        }
        item_to_drop
    }

    #[allow(clippy::too_many_arguments)]
    fn drop_items(
        &self,
        map_instance_state: &mut MapInstanceState,
        rng: &mut fastrand::Rng,
        x: u16,
        y: u16,
        item_id: i32,
        is_identified: bool,
        amount: u16,
        owner_id: Option<u32>,
    ) -> DroppedItem {
        let (random_x, random_y) = Map::find_random_free_cell_around(map_instance_state.cells(), map_instance_state.x_size(), x, y);
        let map_item_id = map_instance_state.map_items_mut().generate_id();
        let dropped_item = DroppedItem {
            map_item_id,
            item_id,
            location: Position {
                x: random_x,
                y: random_y,
                dir: 0,
            },
            sub_location: Position {
                x: rng.u16(0..=3) * 3 + 3,
                y: rng.u16(0..=3) * 3 + 3,
                dir: 0,
            },
            owner_id,
            dropped_at: get_tick(),
            amount,
            is_identified,
        };
        map_instance_state.insert_dropped_item(dropped_item);
        dropped_item
    }

    pub fn remove_dropped_item_from_map(&self, map_instance_state: &mut MapInstanceState, dropped_item_id: u32) {
        if let Some(dropped_item) = map_instance_state.remove_dropped_item(dropped_item_id) {
            let mut packet_zc_item_disappear = PacketZcItemDisappear::new(self.configuration_service.packetver());
            packet_zc_item_disappear.set_itaid(dropped_item_id);
            packet_zc_item_disappear.fill_raw();
            self.client_notification_sender
                .send(Notification::Area(AreaNotification::new(
                    map_instance_state.key().map_name().clone(),
                    map_instance_state.key().map_instance(),
                    AreaNotificationRangeType::Fov {
                        x: dropped_item.x(),
                        y: dropped_item.y(),
                        exclude_id: None,
                    },
                    packet_zc_item_disappear.raw,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_item_disappear to client"));
        }
    }

    /// Lets the game loop unlock the item, so only call it once a view without
    /// the item is published, otherwise it can be picked up twice.
    pub fn notify_item_removed(&self, dropped_item_id: u32) {
        self.server_task_queue
            .add_to_first_index(GameEvent::MapNotifyItemRemoved(dropped_item_id));
    }

    fn add_to_delayed_tick(map_instance_tasks_queue: &TasksQueue<MapEvent>, event: MapEvent, delay: u128) {
        map_instance_tasks_queue.add_to_index(event, delayed_tick(delay, MAP_LOOP_TICK_RATE));
    }
}
