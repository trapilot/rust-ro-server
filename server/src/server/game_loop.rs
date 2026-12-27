use std::borrow::Borrow;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::thread::sleep;
use std::time::{Duration, Instant};

use models::enums::skill_enums::SkillEnum;
use movement::path::{in_attack_range, path_search_client_side_algorithm, truncate_path_to_range};
use movement::position::Position;
use packets::packets::{Packet, PacketZcAttackFailureForDistance, PacketZcNotifyMove, PacketZcNotifyPlayerMove};

use crate::PersistenceEvent;
use crate::PersistenceEvent::SaveCharacterPosition;
use crate::repository;
use crate::server::model::db_job::{
    AddItemsOrigin, DbJob, DbJobDone, DbJobOutcome, PendingAddItems, PendingRemoveItems, RemoveItemsOrigin,
};
use crate::server::model::events::client_notification::{AreaNotification, CharNotification, Notification};
use crate::server::model::events::game_event::{CharacterMovement, CharacterRemoveItems, ChasePurpose, GameEvent, MovementKind};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::events::persistence_event::SavePositionUpdate;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{ToMapItem, ToMapItemSnapshot};
use crate::server::model::movement::{Movable, Movement};
use crate::server::persistence::SHUTDOWN_FLUSH_DEADLINE;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::map_instance_view::FovScratch;
use crate::server::state::server::{MAX_DEFERRED_CLIENT_REQUESTS, ServerState, map_name_without_ext};
use crate::server::{STATE_JOB_QUEUE_LEN, Server, StateJob};
use crate::util::cell::MyRefMut;
use crate::util::tick::get_tick;

const MOVEMENT_TICK_RATE: u128 = 20;
const PATH_SEARCH_WARN_THRESHOLD: Duration = Duration::from_millis(5);
pub const GAME_TICK_RATE: u128 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Movement,
    Game,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StepSchedule {
    pub next_movement: u128,
    pub next_game: u128,
}

impl StepSchedule {
    pub(crate) fn starting_at(now: u128) -> Self {
        Self {
            next_movement: now,
            next_game: now,
        }
    }

    pub(crate) fn next_deadline(&self) -> u128 {
        self.next_movement.min(self.next_game)
    }

    pub(crate) fn run_due(&mut self, now: u128, mut run: impl FnMut(Step)) {
        if now >= self.next_movement {
            run(Step::Movement);
            self.next_movement = Self::advance(self.next_movement, MOVEMENT_TICK_RATE, now);
        }
        if now >= self.next_game {
            run(Step::Game);
            self.next_game = Self::advance(self.next_game, GAME_TICK_RATE, now);
        }
    }

    fn advance(next: u128, rate: u128, now: u128) -> u128 {
        let following = next + rate;
        if following <= now { now + rate } else { following }
    }
}

impl Server {
    pub(crate) fn run_due_steps(
        &self,
        now: u128,
        schedule: &mut StepSchedule,
        client_notification_sender: &SyncSender<Notification>,
        persistence_event_sender: &SyncSender<PersistenceEvent>,
    ) {
        schedule.run_due(now, |step| {
            let (origin, rate) = match step {
                Step::Movement => ("movement step", MOVEMENT_TICK_RATE),
                Step::Game => ("game step", GAME_TICK_RATE),
            };
            let started = Instant::now();
            let outcome = catch_unwind(AssertUnwindSafe(|| match step {
                Step::Movement => Self::movement_loop_iteration(self, now, client_notification_sender, persistence_event_sender),
                Step::Game => Self::game_loop_iteration(self, now),
            }));
            if outcome.is_err() {
                self.record_game_thread_panic(origin, now);
            }
            self.publish_directory();
            let time_spent = started.elapsed().as_millis();
            if time_spent + 5 > rate {
                warn!(
                    "Less than 5 milliseconds of sleep, {} is too slow - it took {}ms for a {}ms rate",
                    origin, time_spent, rate
                );
            }
        });
    }

    pub(crate) fn game_thread_loop(
        server_ref: Arc<Server>,
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        jobs: Receiver<StateJob>,
    ) {
        server_ref.bind_game_thread();
        repository::mark_game_thread(true);
        let mut schedule = StepSchedule::starting_at(get_tick());
        while server_ref.is_alive() {
            server_ref.run_due_steps(
                get_tick(),
                &mut schedule,
                &client_notification_sender,
                &persistence_event_sender,
            );
            while server_ref.is_alive() {
                let now = get_tick();
                let deadline = schedule.next_deadline();
                if now >= deadline {
                    // Steps that overrun leave no idle time, so queued jobs would otherwise starve and time out.
                    jobs.try_iter()
                        .take(STATE_JOB_QUEUE_LEN)
                        .for_each(|job| server_ref.run_state_job(job));
                    break;
                }
                let wait = Duration::from_millis((deadline - now) as u64);
                match jobs.recv_timeout(wait) {
                    Ok(job) => server_ref.run_state_job(job),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        sleep(wait);
                        break;
                    }
                }
            }
        }
        drop(jobs);
        server_ref.shutdown_on_game_thread(&persistence_event_sender);
    }

    fn shutdown_on_game_thread(&self, persistence_event_sender: &SyncSender<PersistenceEvent>) {
        self.state()
            .map_instances()
            .values()
            .for_each(|instances| instances.iter().for_each(|instance| instance.shutdown()));
        persistence_event_sender
            .send(PersistenceEvent::Shutdown)
            .unwrap_or_else(|_| error!("Failed to send shutdown to persistence"));
        let lifecycle = self.persistence_lifecycle();
        if lifecycle.is_running() && !lifecycle.wait_finished(SHUTDOWN_FLUSH_DEADLINE + Duration::from_secs(2)) {
            warn!("Persistence thread did not finish flushing before the final save");
        }
        // Queued writes must land first so that the direct save below is the last writer of the char columns.
        let final_save = repository::with_shared_pool(|| {
            let characters = final_save_characters(self.state());
            let save = self.character_service().build_characters_save(&characters, get_tick());
            self.runtime.block_on(self.character_service().write_characters_save(save))
        });
        if let Err(error) = final_save {
            error!("Final character save failed: {error}");
        }
        self.state()
            .sessions()
            .write()
            .unwrap()
            .values()
            .for_each(|session| session.disconnect());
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
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    Self::process_game_event(server_ref, &mut server_state_mut, task, tick)
                }));
                if outcome.is_err() {
                    server_ref.record_game_thread_panic("game event", tick);
                }
            }
        }
        Self::rebuild_fov_grids(&mut server_state_mut);
        let mut fov_scratch = FovScratch::default();
        let mut skill_costs: Vec<(u32, PendingRemoveItems)> = Vec::new();
        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.loaded_from_client_side)
        {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let map_instance = server_ref
                    .state()
                    .get_map_instance(character.current_map_name(), character.current_map_instance());
                if let Some(map_instance) = map_instance {
                    let map_instance_view = map_instance.view();
                    if let Some(grid) = server_ref.state().fov_grid(
                        map_name_without_ext(character.current_map_name()),
                        character.current_map_instance(),
                    ) {
                        server_ref.character_service().load_units_in_fov_with(
                            server_ref.state(),
                            character,
                            &map_instance_view,
                            grid,
                            &mut fov_scratch,
                        );
                    }
                }
                server_ref.server_service.character_attack(server_ref.state(), tick, character);
                let char_id = character.char_id;
                let pending_cost = server_ref
                    .server_service
                    .character_pending_skill(server_ref.state(), tick, character);
                skill_costs.extend(pending_cost.map(|pending| (char_id, pending)));
                let used_cost = server_ref.server_service.character_use_skill(server_ref.state(), tick, character);
                skill_costs.extend(used_cost.map(|pending| (char_id, pending)));
                server_ref.character_service().regen_hp(character, tick);
                server_ref.character_service().regen_sp(character, tick);
            }));
            if outcome.is_err() {
                server_ref.record_game_thread_panic("character pass", tick);
            }
        }
        for (char_id, pending) in skill_costs {
            if server_state_mut.db_gate_holds(char_id) {
                error!("Skill cost of char {} dropped: another db job holds the gate", char_id);
                continue;
            }
            server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::RemoveItems(pending));
        }
        Self::send_mobs_fov_to_instances(server_ref, &mut server_state_mut);
    }

    fn process_game_event(server_ref: &Server, server_state_mut: &mut MyRefMut<ServerState>, task: GameEvent, tick: u128) {
        if let Some(char_id) = task.gated_char_id()
            && server_state_mut.db_gate_holds(char_id)
        {
            if !server_state_mut.defer_on_db_gate(char_id, task) {
                if server_state_mut.first_overflow_on_db_gate(char_id) {
                    warn!(
                        "Dropping client requests of char {char_id}: {MAX_DEFERRED_CLIENT_REQUESTS} are already deferred behind a db job"
                    );
                } else {
                    debug!("Dropped a client request of char {char_id}: deferred queue is full");
                }
            }
            return;
        }
        Self::dispatch_game_event(server_ref, server_state_mut, task, tick)
    }

    fn finish_db_job_done(server_ref: &Server, server_state_mut: &mut MyRefMut<ServerState>, done: DbJobDone, tick: u128) {
        let DbJobDone { char_id, job_id, outcome } = done;
        if server_state_mut.db_gate_job_id(char_id) != Some(job_id) {
            error!("Dropping outcome of unknown db job {job_id} of character {char_id}");
            return;
        }
        if matches!(outcome, DbJobOutcome::SaveOnLeave { .. }) {
            server_ref.finish_leave_save(server_state_mut.as_mut(), char_id, job_id, outcome);
            return;
        }
        let applied = catch_unwind(AssertUnwindSafe(|| {
            let map_instance = Self::map_instance_of_outcome(server_state_mut, &outcome);
            server_ref.server_service.apply_db_job_outcome(
                server_state_mut.characters_mut().get_mut(&char_id),
                map_instance.as_deref(),
                outcome,
            )
        }));
        match applied {
            Ok(Some(map_item_id)) => server_state_mut.remove_locked_map_item(map_item_id),
            Ok(None) => {}
            Err(_) => server_ref.record_game_thread_panic("db job outcome", tick),
        }
        server_state_mut.finish_db_job(char_id, job_id);
        while let Some(event) = server_state_mut.next_deferred(char_id) {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                Self::dispatch_game_event(server_ref, server_state_mut, event, tick)
            }));
            if outcome.is_err() {
                server_ref.record_game_thread_panic("deferred game event", tick);
            }
        }
    }

    fn map_instance_of_outcome(server_state: &ServerState, outcome: &DbJobOutcome) -> Option<Arc<MapInstance>> {
        match outcome {
            DbJobOutcome::AddItems {
                pending:
                    PendingAddItems {
                        origin: AddItemsOrigin::Pickup {
                            map_name, map_instance_id, ..
                        },
                        ..
                    },
                ..
            }
            | DbJobOutcome::RemoveItems {
                pending:
                    PendingRemoveItems {
                        origin:
                            RemoveItemsOrigin::Drop {
                                map_name, map_instance_id, ..
                            },
                        ..
                    },
                ..
            } => server_state.get_map_instance(map_name, *map_instance_id),
            _ => None,
        }
    }

    fn dispatch_game_event(server_ref: &Server, server_state_mut: &mut MyRefMut<ServerState>, task: GameEvent, tick: u128) {
        match task {
            GameEvent::CharacterLeaveGame((char_id, _atype)) => {
                server_ref.disconnect_character(server_state_mut.as_mut(), char_id);
            }
            GameEvent::CharacterJoinGame(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.skill_tree_service().send_skill_tree(character);
                let account_id = character.account_id;
                server_ref.start_db_job(
                    server_state_mut.as_mut(),
                    char_id,
                    DbJob::LoadTemporaryBonuses { char_id, account_id },
                );
            }
            GameEvent::CharacterChangeMap(event) => {
                let existing_instance = server_ref.state().get_map_instance(&event.new_map_name, event.new_instance_id);
                let map_instance = match existing_instance {
                    Some(instance) => instance,
                    None => {
                        let Some(map) = GlobalConfigService::instance().try_get_map(&event.new_map_name) else {
                            error!(
                                "Change map of char {} to unknown map {} dropped",
                                event.char_id, event.new_map_name
                            );
                            return;
                        };
                        let Some(instance) =
                            server_ref
                                .server_service
                                .create_map_instance(server_state_mut.as_mut(), map, event.new_instance_id)
                        else {
                            error!(
                                "Change map of char {} to map {} dropped: instance cannot be created",
                                event.char_id, event.new_map_name
                            );
                            return;
                        };
                        instance
                    }
                };
                let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", event.char_id);
                    return;
                };
                server_ref
                    .character_service()
                    .change_map(map_instance.key(), event.new_position.unwrap(), character);
                let char_map_item = character.to_map_item();
                map_instance.add_to_next_tick(MapEvent::InsertCharToMap(char_map_item));
                server_ref.add_to_next_tick(GameEvent::CharacterResendInventory(character.char_id));
                let account_id = character.account_id;
                server_state_mut.insert_map_item(account_id, char_map_item);
            }
            GameEvent::CharacterRemoveFromMap(character_remove_from_map) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_remove_from_map.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_remove_from_map.char_id
                    );
                    return;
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
                    return;
                };
                character.clear_map_view();
            }
            GameEvent::CharacterLoadedFromClientSide(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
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
                    return;
                };
                server_ref.character_service().change_look(character_look, character)
            }
            GameEvent::CharacterUpdateZeny(zeny_update) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&zeny_update.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", zeny_update.char_id);
                    return;
                };
                let Some(delta) = server_ref.character_service().prepare_script_zeny(character, zeny_update.zeny) else {
                    return;
                };
                server_ref.start_db_job(
                    server_state_mut.as_mut(),
                    zeny_update.char_id,
                    DbJob::ScriptZeny {
                        char_id: zeny_update.char_id,
                        delta,
                    },
                );
            }
            GameEvent::CharacterAddItems(add_items) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&add_items.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", add_items.char_id);
                    return;
                };
                let char_id = add_items.char_id;
                let Some(pending) = server_ref
                    .inventory_service()
                    .prepare_add_items(character, add_items, AddItemsOrigin::Event)
                else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::AddItems(pending));
            }
            GameEvent::CharacterInitInventory(char_id) => {
                if server_state_mut.characters().contains_key(&char_id) {
                    server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::ReloadInventory { char_id });
                } else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                }
            }
            GameEvent::CharacterResendInventory(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.server_service.resend_inventory(character);
            }
            GameEvent::CharacterUpdateWeight(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().notify_weight(character);
            }
            GameEvent::CharacterUseItem(character_user_item) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_user_item.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_user_item.char_id
                    );
                    return;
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
                    return;
                };
                server_ref.character_service().handle_attack_request(character, character_attack);
            }
            GameEvent::CharacterEquipItem(character_equip_item) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_equip_item.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_equip_item.char_id
                    );
                    return;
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
                    return;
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
                    return;
                };
                server_ref.character_service().reload_client_side_status(character);
            }
            GameEvent::CharacterApplyTemporaryBonuses(event) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&event.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", event.char_id);
                    return;
                };
                if character.is_dead() {
                    return;
                }
                character.status.temporary_bonuses.merge(event.bonuses);
                server_ref.add_to_next_tick(GameEvent::CharacterUpdateClientSideStats(event.char_id));
            }
            GameEvent::CharacterChangeLevel(character_change_level) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_change_level.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_change_level.char_id
                    );
                    return;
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
                    return;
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
                    return;
                };
                server_ref
                    .character_service()
                    .change_job(character, character_change_job.job, character_change_job.should_reset_skills);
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
                    return;
                };
                let Some(map_instance) = server_ref
                    .state()
                    .get_map_instance(character.current_map_name(), character.current_map_instance())
                else {
                    warn!(
                        "Character {} tried to pick up an item on an unknown map instance",
                        character.char_id
                    );
                    return;
                };
                let char_id = character.char_id;
                let Some(pending) = server_ref.server_service.character_pickup_item(
                    server_ref.state_mut().as_mut(),
                    character,
                    character_pickup_item.map_item_id,
                    map_instance.as_ref(),
                ) else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::AddItems(pending));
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
                    return;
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
                    return;
                };
                let Ok(skill) = SkillEnum::try_from_value(character_skill_upgrade.skill_id as u32) else {
                    return;
                };
                server_ref.character_service().allocate_skill_point(character, skill);
            }
            GameEvent::CharacterDropItem(character_drop_item) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_drop_item.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_drop_item.char_id
                    );
                    return;
                };
                let char_id = character.char_id;
                let origin = RemoveItemsOrigin::Drop {
                    map_name: character.current_map_name().clone(),
                    map_instance_id: character.current_map_instance(),
                    char_x: character.x,
                    char_y: character.y,
                };
                if server_ref
                    .state()
                    .get_map_instance(character.current_map_name(), character.current_map_instance())
                    .is_none()
                {
                    warn!("Character {char_id} tried to drop an item on an unknown map instance");
                    return;
                }
                let character_remove_items = CharacterRemoveItems {
                    char_id,
                    sell: false,
                    items: vec![character_drop_item],
                    notify_client: true,
                };
                let Some(pending) = server_ref
                    .inventory_service()
                    .prepare_remove_items(character, character_remove_items, origin)
                else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::RemoveItems(pending));
            }
            GameEvent::CharacterSellItems(character_remove_items) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_remove_items.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_remove_items.char_id
                    );
                    return;
                };
                let char_id = character_remove_items.char_id;
                let Some(pending) =
                    server_ref
                        .inventory_service()
                        .prepare_remove_items(character, character_remove_items, RemoveItemsOrigin::Sell)
                else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::RemoveItems(pending));
            }
            GameEvent::CharacterResetSkills(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().reset_skills(character, true);
            }
            GameEvent::CharacterResetStats(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().reset_stats(character);
            }
            GameEvent::CharacterUseSkill(character_use_skill) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_use_skill.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_use_skill.char_id
                    );
                    return;
                };
                let char_id = character_use_skill.char_id;
                let Some(pending) =
                    server_ref
                        .server_service
                        .character_start_use_skill(server_ref.state(), character, character_use_skill, tick)
                else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::RemoveItems(pending));
            }
            GameEvent::CharacterUseSkillToGround(use_skill_to_ground) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&use_skill_to_ground.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        use_skill_to_ground.char_id
                    );
                    return;
                };
                let char_id = use_skill_to_ground.char_id;
                let Some(pending) =
                    server_ref
                        .server_service
                        .character_start_use_skill_to_ground(server_ref.state(), character, use_skill_to_ground, tick)
                else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::RemoveItems(pending));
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
                    return;
                };
                character.status.set_speed(speed);
                server_ref.character_service().reload_client_side_status(character);
            }
            GameEvent::CharacterHotkeyAdd(char_id, hotkey) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().hotkey_add(character, hotkey);
            }
            GameEvent::CharacterHotkeyRemove(char_id, hotkey_index) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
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
                    return;
                };
                let status = StatusService::instance().to_snapshot(&character.status);
                server_ref
                    .character_service()
                    .update_hp_sp(character, status.max_hp(), status.max_sp());
            }
            GameEvent::CharacterHeal(heal) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&heal.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", heal.char_id);
                    return;
                };
                if character.is_dead() || character.status.hp() == 0 {
                    return;
                }
                let status = StatusService::instance().to_snapshot(&character.status);
                let hp = character.status.hp().saturating_add(heal.amount).min(status.max_hp());
                let sp = character.status.sp();
                server_ref.character_service().update_hp_sp(character, hp, sp);
            }
            GameEvent::CharacterSit(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().sit(character, tick);
            }
            GameEvent::CharacterStand(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
                };
                server_ref.character_service().stand(character);
            }
            GameEvent::CharacterCancelMove(char_id) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", char_id);
                    return;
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
                    return;
                };
                server_ref
                    .inventory_service()
                    .send_card_composition_list(character, character_request_card_composition_list);
            }
            GameEvent::CharacterDbJobDone(done) => {
                Self::finish_db_job_done(server_ref, server_state_mut, done, tick);
            }
            GameEvent::CharacterSlotCard(character_slot_card) => {
                let Some(character) = server_state_mut.characters_mut().get_mut(&character_slot_card.char_id) else {
                    debug!(
                        "Skipping event for character {} who is no longer in game",
                        character_slot_card.char_id
                    );
                    return;
                };
                let char_id = character_slot_card.char_id;
                let Some(pending) = server_ref.inventory_service().prepare_slot_card(character, character_slot_card) else {
                    return;
                };
                server_ref.start_db_job(server_state_mut.as_mut(), char_id, DbJob::SlotCard(pending));
            }
        }
    }

    fn rebuild_fov_grids(server_state: &mut ServerState) {
        let mut instances: Vec<Arc<MapInstance>> = server_state
            .characters()
            .values()
            .filter(|character| character.loaded_from_client_side)
            .filter_map(|character| server_state.get_map_instance_from_character(character))
            .collect();
        instances.sort_unstable_by_key(|instance| Arc::as_ptr(instance) as usize);
        instances.dedup_by(|a, b| Arc::ptr_eq(a, b));
        let cell = GlobalConfigService::instance().config().game.player_fov.max(1);
        let generation = server_state.advance_fov_generation();
        for instance in instances {
            let view = instance.view();
            server_state.rebuild_fov_grid(&instance, &view, cell, generation);
        }
    }

    fn send_mobs_fov_to_instances(server_ref: &Server, server_state: &mut ServerState) {
        let mut groups = server_state.take_mobs_fov_groups();
        for (map_name, instances) in server_ref.state().map_instances().iter() {
            if !groups.contains_key(map_name) {
                groups.insert(map_name.clone(), Vec::new());
            }
            let per_instance = groups.get_mut(map_name).unwrap();
            if per_instance.len() < instances.len() {
                per_instance.resize_with(instances.len(), Vec::new);
            }
            for slot in per_instance.iter_mut() {
                slot.clear();
            }
        }
        for character in server_state.characters().values() {
            if let Some(slot) = groups
                .get_mut(map_name_without_ext(character.current_map_name()))
                .and_then(|per_instance| per_instance.get_mut(character.current_map_instance() as usize))
            {
                slot.push(character.to_map_item_snapshot());
            }
        }
        for (map_name, instances) in server_ref.state().map_instances().iter() {
            for instance in instances.iter() {
                let snapshots = groups
                    .get_mut(map_name.as_str())
                    .and_then(|per_instance| per_instance.get_mut(instance.key().map_instance() as usize))
                    .map(std::mem::take)
                    .unwrap_or_default();
                instance.add_to_next_tick(MapEvent::UpdateMobsFov(snapshots));
            }
        }
        server_state.set_mobs_fov_groups(groups);
    }

    pub(crate) fn movement_loop_iteration(
        server_ref: &Server,
        tick: u128,
        client_notification_sender: &SyncSender<Notification>,
        persistence_event_sender: &SyncSender<PersistenceEvent>,
    ) {
        let mut server_state_mut = server_ref.state_mut();
        let mut path_search_time = Duration::ZERO;
        if let Some(tasks) = server_ref.pop_movement_task() {
            for request in coalesce_movement_requests(tasks) {
                let Some(character) = server_state_mut.characters_mut().get_mut(&request.char_id) else {
                    debug!("Skipping event for character {} who is no longer in game", request.char_id);
                    continue;
                };
                if !character.accepts_move_request() || is_superseded(character, &request) {
                    continue;
                }
                if !character.can_move(tick) {
                    server_ref.add_to_next_movement_tick(GameEvent::CharacterMove(request));
                    continue;
                }
                let Some(map_instance) = server_ref.state().get_map_instance_from_character(character) else {
                    continue;
                };
                let in_flight_step = character.peek_movement().copied();
                let origin = in_flight_step
                    .map(|step| (step.position().x, step.position().y))
                    .unwrap_or((character.x(), character.y()));
                let goal = match &request.kind {
                    MovementKind::Walk { destination } => (destination.x, destination.y),
                    MovementKind::Chase { target_x, target_y, .. } => (*target_x, *target_y),
                };
                let search_started_at = Instant::now();
                let mut path = path_search_client_side_algorithm(
                    map_instance.x_size(),
                    map_instance.y_size(),
                    map_instance.cells(),
                    origin.0,
                    origin.1,
                    goal.0,
                    goal.1,
                );
                if let MovementKind::Chase {
                    target_x, target_y, range, ..
                } = &request.kind
                {
                    path = truncate_path_to_range(path, *target_x, *target_y, *range);
                }
                path_search_time += search_started_at.elapsed();
                let Some(last_node) = path.last() else {
                    if let MovementKind::Chase {
                        target_id,
                        target_x,
                        target_y,
                        range,
                        purpose,
                    } = &request.kind
                    {
                        let origin_in_range = in_attack_range(origin.0 as i32, origin.1 as i32, *target_x as i32, *target_y as i32, *range);
                        if !origin_in_range {
                            match purpose {
                                ChasePurpose::Attack => {
                                    character.clear_attack();
                                    send_attack_failure_for_distance(
                                        client_notification_sender,
                                        character.char_id,
                                        (*target_id, *target_x, *target_y),
                                        origin,
                                        *range,
                                    );
                                }
                                ChasePurpose::Skill => character.clear_pending_skill(),
                            }
                        }
                    }
                    continue;
                };
                let destination = Position {
                    x: last_node.x,
                    y: last_node.y,
                    dir: 0,
                };
                if matches!(request.kind, MovementKind::Walk { .. }) {
                    character.clear_attack();
                    character.clear_pending_skill();
                }
                let speed = server_ref.server_service.get_status_snapshot(&character.status, tick).speed();
                let mut steps = Movement::from_path(path, tick);
                match in_flight_step {
                    Some(step) => {
                        if let Some(next) = steps.first_mut() {
                            next.set_move_at(step.move_at() + Movement::delay(speed, next.is_diagonal()));
                        }
                        steps.push(step);
                    }
                    None => {
                        let start = tick.max(character.get_canmove_tick());
                        character.set_last_moved_at(start);
                        if let Some(next) = steps.last_mut() {
                            next.set_move_at(start + Movement::delay(speed, next.is_diagonal()));
                        }
                    }
                }
                character.set_movement(steps);
                let move_start_time = tick as u32;
                let origin = Position {
                    x: origin.0,
                    y: origin.1,
                    dir: 0,
                };
                let move_data = origin.to_move_data(&destination);
                let mut packet_zc_notify_playermove = PacketZcNotifyPlayerMove::new();
                packet_zc_notify_playermove.set_move_start_time(move_start_time);
                packet_zc_notify_playermove.set_move_data(move_data.clone());
                packet_zc_notify_playermove.fill_raw();
                client_notification_sender
                    .send(Notification::Char(CharNotification::new(
                        character.char_id,
                        std::mem::take(packet_zc_notify_playermove.raw_mut()),
                    )))
                    .unwrap_or_else(|_| error!("Failed to send movement notification to client"));
                let mut packet_zc_notify_move = PacketZcNotifyMove::new();
                packet_zc_notify_move.set_move_data(move_data);
                packet_zc_notify_move.set_gid(character.char_id);
                packet_zc_notify_move.set_move_start_time(move_start_time);
                packet_zc_notify_move.fill_raw();
                client_notification_sender
                    .send(Notification::Area(AreaNotification::from_character_exclude_self(
                        character,
                        std::mem::take(packet_zc_notify_move.raw_mut()),
                    )))
                    .unwrap_or_else(|_| error!("Failed to send movement notification to client"));
            }
        }
        if path_search_time > PATH_SEARCH_WARN_THRESHOLD {
            warn!("Movement loop: path search took {}ms in one tick", path_search_time.as_millis());
        }

        let mut characters_arrived = vec![];
        for (_, character) in server_state_mut
            .characters_mut()
            .iter_mut()
            .filter(|(_, character)| character.is_moving())
        {
            let speed = server_ref.server_service.get_status_snapshot(&character.status, tick).speed();
            while character.peek_movement().is_some_and(|step| step.move_at() <= tick) {
                let step = character.pop_movement().unwrap();
                character.set_last_moved_at(step.move_at());
                character.update_position(step.position().x, step.position().y);
                if let Some(map_ref) = server_ref.state().get_map_instance_from_character(character) {
                    let (x, y) = (step.position().x, step.position().y);
                    let warp = if map_ref.is_warp_cell(x, y) {
                        let warp = map_ref.get_warp_at(x, y);
                        if warp.is_none() {
                            warn!("Warp flag without warp at {},{} on {}", x, y, character.current_map_name());
                        }
                        warp
                    } else {
                        None
                    };
                    if let Some(warp) = warp {
                        let scheduled = server_ref.server_service.schedule_warp_to_walkable_cell(
                            server_ref.state_mut().as_mut(),
                            warp.dest_map_name.as_str(),
                            warp.to_x,
                            warp.to_y,
                            character.char_id,
                        );
                        if scheduled {
                            character.clear_movement();
                            break;
                        }
                    }
                }
                match character.peek_mut_movement() {
                    Some(next) => next.set_move_at(step.move_at() + Movement::delay(speed, next.is_diagonal())),
                    None => {
                        characters_arrived.push(character);
                        break;
                    }
                }
            }
        }
        for character in characters_arrived {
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
}

pub(crate) fn final_save_characters(state: &ServerState) -> Vec<&Character> {
    state.characters().values().chain(state.leaving_characters()).collect()
}

fn coalesce_movement_requests(tasks: Vec<GameEvent>) -> Vec<CharacterMovement> {
    let mut requests: Vec<CharacterMovement> = Vec::new();
    let mut index_by_char: HashMap<u32, usize> = HashMap::new();
    for task in tasks {
        let GameEvent::CharacterMove(request) = task else {
            continue;
        };
        match index_by_char.get(&request.char_id) {
            Some(index) => {
                if supersedes(&request, &requests[*index]) {
                    requests[*index] = request;
                }
            }
            None => {
                index_by_char.insert(request.char_id, requests.len());
                requests.push(request);
            }
        }
    }
    requests
}

fn supersedes(candidate: &CharacterMovement, current: &CharacterMovement) -> bool {
    let is_walk = |request: &CharacterMovement| matches!(request.kind, MovementKind::Walk { .. });
    candidate.requested_at > current.requested_at
        || (candidate.requested_at == current.requested_at && (is_walk(candidate) || !is_walk(current)))
}

fn is_superseded(character: &Character, request: &CharacterMovement) -> bool {
    match &request.kind {
        MovementKind::Walk { .. } => {
            let attack_is_newer = character
                .attack
                .as_ref()
                .is_some_and(|attack| attack.requested_at > request.requested_at);
            let skill_is_newer = character
                .pending_skill
                .as_ref()
                .is_some_and(|pending| pending.requested_at > request.requested_at);
            attack_is_newer || skill_is_newer
        }
        MovementKind::Chase {
            purpose: ChasePurpose::Attack,
            ..
        } => character.attack.is_none(),
        MovementKind::Chase {
            purpose: ChasePurpose::Skill,
            ..
        } => character.pending_skill.is_none(),
    }
}

fn send_attack_failure_for_distance(
    client_notification_sender: &SyncSender<Notification>,
    char_id: u32,
    target: (u32, u16, u16),
    origin: (u16, u16),
    range: i32,
) {
    let mut packet = PacketZcAttackFailureForDistance::new();
    packet.set_target_aid(target.0);
    packet.set_target_xpos(target.1 as i16);
    packet.set_target_ypos(target.2 as i16);
    packet.set_x_pos(origin.0 as i16);
    packet.set_y_pos(origin.1 as i16);
    packet.set_current_att_range(range as i16);
    packet.fill_raw();
    client_notification_sender
        .send(Notification::Char(CharNotification::new(
            char_id,
            std::mem::take(packet.raw_mut()),
        )))
        .unwrap_or_else(|_| error!("Failed to send attack failure notification to client"));
}
