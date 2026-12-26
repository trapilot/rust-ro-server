use std::ops::Deref;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use models::enums::EnumWithNumberValue;
use models::enums::action::ActionType;
use models::enums::vanish::VanishType;
use models::item::DroppedItem;
use movement::position::Position;
use packets::packets::{
    Packet, PacketZcItemDisappear, PacketZcItemFallEntry, PacketZcMobStatus, PacketZcNotifyAct, PacketZcNotifyMove, PacketZcNotifyVanish,
};

use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::map_instance_loop::MAP_LOOP_TICK_RATE;
use crate::server::model::action::Damage;
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterKillMonster, GameEvent};
use crate::server::model::events::map_event::{
    CharacterDropItems, MapEvent, MobAttackCharacter, MobDropItems, MobLocation, MobStatusRequest,
};
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::MapItemSnapshot;
use crate::server::model::mob_spawn::MobSpawn;
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::status::StatusFromDb;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::mob_service::{MobAIAction, MobService};
use crate::server::state::map_instance::MapInstanceState;
use crate::server::state::mob::{Mob, MobMovement};
use crate::util::tick::{delayed_tick, get_tick, get_tick_client};

const MAX_ZONE_SPAWN_ATTEMPTS: usize = 50;

pub fn clamp_mob_level(level: i32) -> i16 {
    level.clamp(0, i16::MAX as i32) as i16
}

pub fn mob_status_packet(mob: &Mob, level: i16) -> PacketZcMobStatus {
    let mut packet = PacketZcMobStatus::new();
    packet.set_gid(mob.id);
    packet.set_level(level);
    packet.set_hp(mob.status.hp());
    packet.set_max_hp(mob.status.max_hp());
    packet.fill_raw();
    packet
}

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
        self.spawn_mobs_at(map, map_instance_state, get_tick());
    }

    pub fn spawn_mobs_at(&self, map: &Map, map_instance_state: &mut MapInstanceState, tick: u128) {
        let mut rng = fastrand::Rng::new();
        for mob_spawn in map.mob_spawns().iter() {
            let spawned = {
                let mob_spawn_track = map_instance_state.mob_spawns_tracks_mut().get_mut(&mob_spawn.id).unwrap();
                mob_spawn_track.mob_respawn_at.retain(|respawn_at| *respawn_at > tick);
                let pending = mob_spawn_track.mob_respawn_at.len() as i16;
                (mob_spawn.to_spawn_amount - mob_spawn_track.spawned_amount - pending).max(0)
            };
            for _ in 0..spawned {
                let cell = Self::spawn_cell(map_instance_state, mob_spawn, &mut rng);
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

    fn spawn_cell(map_instance_state: &MapInstanceState, mob_spawn: &MobSpawn, rng: &mut fastrand::Rng) -> (u16, u16) {
        let (x_size, y_size) = (map_instance_state.x_size(), map_instance_state.y_size());
        let cells = map_instance_state.cells();
        let clamped_center = (
            mob_spawn.x.min(x_size.saturating_sub(1)),
            mob_spawn.y.min(y_size.saturating_sub(1)),
        );
        if !mob_spawn.is_fixed_position() {
            return Map::find_random_walkable_cell(cells, x_size).unwrap_or(clamped_center);
        }
        if mob_spawn.is_zone_constraint() {
            let (min_x, max_x) = (
                mob_spawn.x.saturating_sub(mob_spawn.x_size),
                (mob_spawn.x as u32 + mob_spawn.x_size as u32),
            );
            let (min_y, max_y) = (
                mob_spawn.y.saturating_sub(mob_spawn.y_size),
                (mob_spawn.y as u32 + mob_spawn.y_size as u32),
            );
            let max_x = max_x.min(x_size.saturating_sub(1) as u32) as u16;
            let max_y = max_y.min(y_size.saturating_sub(1) as u32) as u16;
            for _ in 0..MAX_ZONE_SPAWN_ATTEMPTS {
                let cell = (rng.u16(min_x.min(max_x)..=max_x), rng.u16(min_y.min(max_y)..=max_y));
                if Map::is_walkable_cell(cells, x_size, y_size, cell.0, cell.1) {
                    return cell;
                }
            }
        } else if Map::is_walkable_cell(cells, x_size, y_size, mob_spawn.x, mob_spawn.y) {
            return (mob_spawn.x, mob_spawn.y);
        }
        Map::find_nearest_walkable_cell(cells, x_size, y_size, mob_spawn.x, mob_spawn.y).unwrap_or(clamped_center)
    }

    pub fn update_mobs_fov(&self, map_instance_state: &mut MapInstanceState, characters: Vec<MapItemSnapshot>) {
        map_instance_state.update_characters(characters);
    }

    pub fn mobs_action(&self, map_instance_state: &mut MapInstanceState, map_instance_task_queue: Arc<TasksQueue<MapEvent>>, tick: u128) {
        let start_time = get_tick_client();
        let mut mob_movements: Vec<MobMovement> = Vec::with_capacity(map_instance_state.mobs().len() / 2);
        let mut mob_attacks: Vec<MobAttackCharacter> = Vec::new();
        let cells = map_instance_state.cells().clone();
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
            let mut packet_zc_notify_move = PacketZcNotifyMove::new();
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
        let mut packet = PacketZcNotifyAct::new();
        packet.set_gid(attack.mob_id);
        packet.set_target_gid(attack.target_char_id);
        packet.set_action(ActionType::Attack.value() as u8);
        packet.set_attack_mt((attack.attack_motion / 2) as i32);
        packet.set_attacked_mt((attack.attack_motion / 2) as i32);
        packet.set_damage(attack.damage.min(i16::MAX as u32) as i16);
        packet.set_count(1);
        packet.set_start_time(get_tick_client());
        packet.fill_raw();

        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_instance_state.key().map_name().clone(),
                map_instance_state.key().map_instance(),
                AreaNotificationRangeType::Fov {
                    x: attack.mob_x,
                    y: attack.mob_y,
                    exclude_id: None,
                },
                packet.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send mob attack notification"));

        let damage_delay = attack.attack_motion as u128 / 2;
        const PLAYER_DAMAGE_MOTION: u32 = 480;
        self.server_task_queue.add_to_index(
            GameEvent::CharacterDamage(Damage {
                target_id: attack.target_char_id,
                attacker_id: attack.mob_id,
                damage: attack.damage,
                attacked_at: tick + damage_delay,
                damage_motion: PLAYER_DAMAGE_MOTION,
            }),
            delayed_tick(damage_delay, GAME_TICK_RATE),
        );
    }

    fn notify_mob_status(&self, map_instance_key: &MapInstanceKey, mob: &Mob) {
        let level = clamp_mob_level(self.configuration_service.get_mob(mob.mob_id as i32).level);
        let packet = mob_status_packet(mob, level);
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                map_instance_key.map_name().clone(),
                map_instance_key.map_instance(),
                AreaNotificationRangeType::Fov {
                    x: mob.x,
                    y: mob.y,
                    exclude_id: None,
                },
                packet.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send mob status notification"));
    }

    pub fn mob_being_attacked(
        &self,
        map_instance_state: &mut MapInstanceState,
        damage: Damage,
        map_instance_tasks_queue: Arc<TasksQueue<MapEvent>>,
        tick: u128,
    ) {
        let map_instance_key = map_instance_state.key().clone();
        let mobs = map_instance_state.mobs_mut();
        if let Some(mob) = mobs.get_mut(&damage.target_id) {
            if !mob.is_present() {
                return;
            }
            mob.add_attack(damage.attacker_id, damage.damage);
            if damage.damage > 0 {
                self.notify_mob_status(&map_instance_key, mob);
            }
            mob.last_attacked_at = tick;
            // Transition to flinching state and set attacker as target for retaliation
            mob.transition_to_flinching_with_attacker(damage.attacker_id, tick);
            if mob.should_die() {
                let delay = damage.attacked_at.saturating_sub(tick);
                let id = mob.id;
                Self::add_to_delayed_tick(
                    map_instance_tasks_queue.as_ref(),
                    MapEvent::MobDeathClientNotification(MobLocation {
                        mob_id: mob.id,
                        x: mob.x,
                        y: mob.y,
                    }),
                    delay,
                );
                self.mob_die(map_instance_state, id, delay / 2, tick);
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
            self.mob_die(map_instance_state, id, 0, get_tick());
        }
    }

    pub fn mob_die(&self, map_instance_state: &mut MapInstanceState, id: u32, delay: u128, tick: u128) {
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
            if spawn.fixed_delay_in_ms > 0 {
                let variance = match spawn.random_variance_delay_in_ms {
                    0 => 0,
                    max => fastrand::u32(0..max),
                };
                spawn.mob_respawn_at.push(tick + spawn.fixed_delay_in_ms as u128 + variance as u128);
            }
        }
    }

    pub fn mob_status_request(&self, map_instance_state: &MapInstanceState, request: MobStatusRequest) {
        let Some(mob) = map_instance_state.get_mob(request.mob_id).filter(|mob| mob.is_present()) else {
            debug!("Mob status requested for unknown mob {}", request.mob_id);
            return;
        };
        let level = clamp_mob_level(self.configuration_service.get_mob(mob.mob_id as i32).level);
        let packet = mob_status_packet(mob, level);
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(request.char_id, packet.raw)))
            .unwrap_or_else(|_| error!("Failed to send mob status notification"));
    }

    pub fn mobs_movement_step(&self, map_instance_state: &mut MapInstanceState, tick: u128) {
        self.remove_dead_mobs(map_instance_state);
        let mobs = map_instance_state.mobs_mut();
        for mob in mobs.values_mut() {
            // Update flinch state - transition to Idle when done
            mob.update_flinch(tick);

            // Skip movement if not moving
            if !mob.is_moving() {
                continue;
            }

            let speed = mob.status.speed();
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

    pub fn mob_die_client_notification(&self, map_instance_state: &MapInstanceState, mob_location: MobLocation) {
        let mut packet_zc_notify_vanish = PacketZcNotifyVanish::new();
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
            let mut packet_zc_item_fall_entry = PacketZcItemFallEntry::new();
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
                let Some(item) = self.configuration_service.get_item_safe(drop.item_id) else {
                    warn!("Mob {} drops unknown item {}, skipping", mob_drop_items.mob_id, drop.item_id);
                    continue;
                };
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
        let (random_x, random_y) = Map::find_random_free_cell_around(
            map_instance_state.cells(),
            map_instance_state.x_size(),
            map_instance_state.y_size(),
            x,
            y,
            rng,
        );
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
            let mut packet_zc_item_disappear = PacketZcItemDisappear::new();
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
        map_instance_state.push_removed_item_notification(dropped_item_id);
    }

    pub fn flush_removed_item_notifications(&self, map_instance_state: &mut MapInstanceState) {
        for dropped_item_id in map_instance_state.take_removed_item_notifications() {
            self.server_task_queue
                .add_to_first_index(GameEvent::MapNotifyItemRemoved(dropped_item_id));
        }
    }

    fn add_to_delayed_tick(map_instance_tasks_queue: &TasksQueue<MapEvent>, event: MapEvent, delay: u128) {
        map_instance_tasks_queue.add_to_index(event, delayed_tick(delay, MAP_LOOP_TICK_RATE));
    }
}
