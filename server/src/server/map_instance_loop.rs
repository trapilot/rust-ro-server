use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::sleep;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::server::model::events::map_event::MapEvent;
use crate::server::model::map_instance::MapInstance;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::util::tick::get_tick;

pub struct MapInstanceLoop;

pub const MOVEMENT_TICK_RATE: u128 = 20;
pub const MAP_LOOP_TICK_RATE: u128 = 40;

impl MapInstanceLoop {
    pub fn start_map_instance_thread(map_instance: Arc<MapInstance>, map_instance_service: MapInstanceService) -> JoinHandle<()> {
        info!("Start thread for {}", map_instance.name());
        thread::Builder::new()
            .name(format!("map_instance_{}_loop_thread", map_instance.name()))
            .spawn(move || {
                map_instance.bind_owner_thread();
                let mut last_map_step: Option<Instant> = None;
                let mut last_mobs_spawn = Instant::now();
                let mut last_mobs_action = Instant::now();
                loop {
                    if !map_instance.is_alive() {
                        break;
                    }
                    let tick = get_tick();
                    let now = Instant::now();
                    Self::isolate(&map_instance, "mobs_movement_step", tick, || {
                        map_instance_service.mobs_movement_step(map_instance.state_mut().as_mut(), tick);
                    });
                    let map_step_due = last_map_step.is_none_or(|last| now.duration_since(last).as_millis() >= MAP_LOOP_TICK_RATE);
                    if map_step_due {
                        last_map_step = Some(now);
                        if !map_instance.state().mob_movement_paused()
                            && last_mobs_action.elapsed().as_millis()
                                >= (GlobalConfigService::instance().config().game.mob_action_refresh_frequency * 1000.0) as u128
                        {
                            last_mobs_action = now;
                            Self::isolate(&map_instance, "mobs_action", tick, || {
                                let map_instance_state = map_instance.state_mut().as_mut();
                                map_instance_service.mobs_action(map_instance_state, map_instance.task_queue(), tick);
                            });
                        }
                        if last_mobs_spawn.elapsed().as_millis()
                            >= (GlobalConfigService::instance().config().game.mob_spawn_refresh_frequency * 1000.0) as u128
                        {
                            last_mobs_spawn = now;
                            Self::isolate(&map_instance, "spawn_mobs", tick, || {
                                map_instance_service.spawn_mobs(map_instance.map(), map_instance.state_mut().as_mut());
                            });
                        }
                        if let Some(tasks) = map_instance.pop_task() {
                            Self::handle_map_events(&map_instance, &map_instance_service, tasks, tick);
                        }
                    }
                    Self::isolate(&map_instance, "publish_view", tick, || map_instance.publish_view());
                    Self::isolate(&map_instance, "flush_removed_item_notifications", tick, || {
                        map_instance_service.flush_removed_item_notifications(map_instance.state_mut().as_mut());
                    });
                    let time_spent = get_tick() - tick;
                    let sleep_duration = (MOVEMENT_TICK_RATE as i128 - time_spent as i128).max(0) as u64;
                    if sleep_duration < 5 {
                        warn!(
                            "Less than 5 milliseconds of sleep, map_instance_{}_loop is too slow - {}ms because game loop took {}ms",
                            map_instance.name(),
                            sleep_duration,
                            time_spent
                        );
                    }
                    sleep(Duration::from_millis(sleep_duration));
                }
                info!("Shutdown map_instance_{}_loop_thread", map_instance.name());
            })
            .unwrap()
    }

    fn isolate(map_instance: &MapInstance, origin: &str, tick: u128, step: impl FnOnce()) {
        if catch_unwind(AssertUnwindSafe(step)).is_err() {
            map_instance.record_panic(origin, tick);
        }
    }

    pub(crate) fn handle_map_events(
        map_instance: &MapInstance,
        map_instance_service: &MapInstanceService,
        tasks: Vec<MapEvent>,
        tick: u128,
    ) {
        for task in tasks {
            Self::isolate(map_instance, "map event", tick, || {
                Self::handle_map_event(map_instance, map_instance_service, task, tick)
            });
        }
    }

    fn handle_map_event(map_instance: &MapInstance, map_instance_service: &MapInstanceService, task: MapEvent, tick: u128) {
        match task {
            MapEvent::UpdateMobsFov(characters) => {
                let map_instance_state = map_instance.state_mut().as_mut();
                map_instance_service.update_mobs_fov(map_instance_state, characters);
            }
            MapEvent::MobDamage(damage) => {
                let mut map_instance_state = map_instance.state_mut();
                map_instance_service.mob_being_attacked(map_instance_state.as_mut(), damage, map_instance.task_queue(), tick);
            }
            MapEvent::MobDeathClientNotification(mob_location) => {
                let map_instance_state = map_instance.state();
                map_instance_service.mob_die_client_notification(map_instance_state.as_ref(), mob_location);
            }
            MapEvent::RemoveCharFromMap(char_id) => {
                map_instance.state_mut().remove_item_with_id(char_id);
            }
            MapEvent::InsertCharToMap(map_item) => {
                map_instance.state_mut().insert_item(map_item);
            }
            MapEvent::MobDropItems(mob_drop_items) => {
                map_instance_service.mob_drop_items_and_send_packet(map_instance.state_mut().as_mut(), mob_drop_items);
            }
            MapEvent::RemoveDroppedItemFromMap(dropped_item_id) => {
                map_instance_service.remove_dropped_item_from_map(map_instance.state_mut().as_mut(), dropped_item_id);
            }
            MapEvent::CharDropItems(character_drop_items) => {
                map_instance_service.character_drop_items_and_send_packet(map_instance.state_mut().as_mut(), character_drop_items);
            }
            MapEvent::AdminKillAllMobs(char_id) => {
                map_instance_service.kill_all_mobs(map_instance.state_mut().as_mut(), map_instance.task_queue(), char_id);
            }
            MapEvent::AdminTogglePauseMobMovement => {
                let map_instance_state = map_instance.state_mut().as_mut();
                map_instance_state.set_mob_movement_paused(!map_instance_state.mob_movement_paused());
            }
            MapEvent::MobStatusRequest(request) => {
                let map_instance_state = map_instance.state();
                map_instance_service.mob_status_request(map_instance_state.as_ref(), request);
            }
            MapEvent::MobAttackCharacter(attack) => {
                let map_instance_state = map_instance.state();
                map_instance_service.mob_attack_character(map_instance_state.as_ref(), attack, tick);
            }
        }
    }
}
