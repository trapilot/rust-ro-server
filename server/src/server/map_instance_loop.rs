use std::sync::Arc;
use std::thread;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::server::connection::{exit_on_critical_panic, run_critical};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::map_instance::MapInstance;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::util::tick::get_tick;

pub struct MapInstanceLoop;

pub const MOVEMENT_TICK_RATE: u128 = 20;
pub const MAP_LOOP_TICK_RATE: u128 = 40;

impl MapInstanceLoop {
    pub fn start_map_instance_thread(map_instance: Arc<MapInstance>, map_instance_service: MapInstanceService) {
        info!("Start thread for {}", map_instance.name());
        // MapInstanceState has no lock: this must stay the only thread of the instance
        // touching it, others read the published view.
        thread::Builder::new()
            .name(format!("map_instance_{}_loop_thread", map_instance.name()))
            .spawn(move || {
                let thread_name = format!("map_instance_{}_loop_thread", map_instance.name());
                run_critical(&thread_name, &exit_on_critical_panic, move || {
                    map_instance.bind_loop_thread();
                    let mut last_mobs_spawn = Instant::now();
                    let mut last_mobs_action = Instant::now();
                    let mut last_task_pop: Option<Instant> = None;
                    loop {
                        if !map_instance.is_alive() {
                            break;
                        }
                        let tick = get_tick();
                        let now = Instant::now();
                        Self::mobs_iteration(&map_instance, &map_instance_service, tick);
                        if !map_instance.state().mob_movement_paused()
                            && last_mobs_action.elapsed().as_millis()
                                >= (GlobalConfigService::instance().config().game.mob_action_refresh_frequency * 1000.0) as u128
                        {
                            let map_instance_state = map_instance.state_mut().as_mut();
                            map_instance_service.mobs_action(map_instance_state, map_instance.task_queue(), tick);
                            last_mobs_action = now;
                        }
                        if last_mobs_spawn.elapsed().as_millis()
                            >= (GlobalConfigService::instance().config().game.mob_spawn_refresh_frequency * 1000.0) as u128
                        {
                            map_instance_service.spawn_mobs(map_instance.map(), map_instance.state_mut().as_mut());
                            last_mobs_spawn = now;
                        }

                        // Delayed events are queued with delayed_tick(delay, MAP_LOOP_TICK_RATE),
                        // so a queue index has to last that long even though the loop runs faster.
                        let tasks = if last_task_pop.is_none_or(|last| now.duration_since(last).as_millis() >= MAP_LOOP_TICK_RATE) {
                            last_task_pop = Some(now);
                            map_instance.pop_task()
                        } else {
                            None
                        };
                        if let Some(tasks) = tasks {
                            for task in tasks {
                                Self::handle_event(&map_instance, &map_instance_service, task, tick);
                            }
                        }
                        map_instance.publish_view();
                        let time_spent = now.elapsed();
                        // Sub-millisecond precision: a short iteration would make the pop gate above
                        // skip a turn.
                        let sleep_duration = Duration::from_millis(MOVEMENT_TICK_RATE as u64).saturating_sub(time_spent);
                        if sleep_duration.as_millis() < 5 {
                            warn!(
                                "Less than 5 milliseconds of sleep, map_instance_{}_loop is too slow - {}ms because game loop took {}ms",
                                map_instance.name(),
                                sleep_duration.as_millis(),
                                time_spent.as_millis()
                            );
                        }
                        sleep(sleep_duration);
                    }
                    info!("Shutdown map_instance_{}_loop_thread", map_instance.name());
                });
            })
            .unwrap();
    }

    pub(crate) fn mobs_iteration(map_instance: &MapInstance, map_instance_service: &MapInstanceService, tick: u128) {
        let mut map_instance_state = map_instance.state_mut();
        map_instance_service.mobs_take_dot_ticks(map_instance_state.as_mut(), &map_instance.task_queue(), tick);
        // Must precede this iteration's events: an immunity earned now already rejects
        // them.
        map_instance_service.mobs_expire_status_effects(map_instance_state.as_mut(), tick);
        map_instance_service.mobs_movement(map_instance_state.as_mut(), tick);
    }

    pub(crate) fn handle_event(map_instance: &MapInstance, map_instance_service: &MapInstanceService, event: MapEvent, tick: u128) {
        match event {
            #[cfg(test)]
            MapEvent::Inspect(inspection) => (inspection.0)(map_instance.state().as_ref()),
            MapEvent::MobApplyStatusEffect(event) => {
                let mut map_instance_state = map_instance.state_mut();
                let map_key = map_instance_state.key().clone();
                if let Some(mob) = map_instance_state.mobs_mut().get_mut(&event.mob_id).filter(|mob| mob.is_present()) {
                    map_instance_service.mob_apply_status_effect(&map_key, mob, event.application, tick);
                }
            }
            MapEvent::MobInflictStatus(request) => {
                map_instance_service.mob_inflict_status(map_instance.state_mut().as_mut(), &request, tick);
            }
            MapEvent::MobKnockback(knockback) => {
                map_instance_service.mob_knockback(map_instance.state_mut().as_mut(), knockback);
            }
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
                map_instance.publish_view();
                map_instance_service.notify_item_removed(dropped_item_id);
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
            MapEvent::MobAttackCharacter(attack) => {
                let map_instance_state = map_instance.state();
                map_instance_service.mob_attack_character(map_instance_state.as_ref(), attack, tick);
            }
        }
    }
}
