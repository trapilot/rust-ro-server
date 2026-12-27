use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures::FutureExt;
use tokio::runtime::Runtime;

use crate::repository::{Repository, in_game_context};
use crate::server::model::db_job::{DbJob, DbJobDone, DbJobError, DbJobOutcome};
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::character::character_service::write_characters_save;

pub struct DbJobRunner {
    runtime: Arc<Runtime>,
    repository: Arc<dyn Repository>,
    tasks_queue: Arc<TasksQueue<GameEvent>>,
}

impl DbJobRunner {
    pub fn new(runtime: Arc<Runtime>, repository: Arc<dyn Repository>, tasks_queue: Arc<TasksQueue<GameEvent>>) -> Self {
        Self {
            runtime,
            repository,
            tasks_queue,
        }
    }

    pub fn spawn(&self, char_id: u32, job_id: u64, job: DbJob) {
        let repository = self.repository.clone();
        let tasks_queue = self.tasks_queue.clone();
        let fallback = job.clone();
        self.runtime.spawn(in_game_context(async move {
            let outcome = match AssertUnwindSafe(execute(repository.as_ref(), job)).catch_unwind().await {
                Ok(outcome) => outcome,
                Err(panic) => DbJobOutcome::failed(fallback, DbJobError(panic_message(panic.as_ref()))),
            };
            tasks_queue.add_to_first_index(GameEvent::CharacterDbJobDone(DbJobDone { char_id, job_id, outcome }));
        }));
    }
}

pub async fn execute(repository: &dyn Repository, job: DbJob) -> DbJobOutcome {
    match job {
        DbJob::AddItems(pending) => {
            let result = repository
                .character_inventory_update_add(&pending.updates, pending.add_items.buy_cost)
                .await
                .map_err(DbJobError::from);
            DbJobOutcome::AddItems { pending, result }
        }
        DbJob::RemoveItems(pending) => {
            let result = repository
                .character_inventory_update_remove(pending.remove_items.char_id as i32, &pending.removals, pending.zeny_delta)
                .await
                .map_err(DbJobError::from);
            DbJobOutcome::RemoveItems { pending, result }
        }
        DbJob::SlotCard(pending) => {
            let result = repository
                .character_slot_card(pending.args.char_id as i32, &pending.card, &pending.equipment)
                .await
                .map_err(DbJobError::from);
            DbJobOutcome::SlotCard { pending, result }
        }
        DbJob::ScriptZeny { char_id, delta } => {
            let result = repository.character_zeny_add(char_id as i32, delta).await.map_err(DbJobError::from);
            DbJobOutcome::ScriptZeny { delta, result }
        }
        DbJob::ReloadInventory { char_id } => {
            let result = repository.character_inventory_fetch(char_id as i32).await.map_err(DbJobError::from);
            DbJobOutcome::ReloadInventory { result }
        }
        DbJob::LoadTemporaryBonuses { char_id, account_id } => {
            let result = repository
                .character_load_temporary_bonus(char_id, account_id)
                .await
                .map_err(DbJobError::from);
            DbJobOutcome::LoadTemporaryBonuses { result }
        }
        DbJob::SaveOnLeave { char_id, save, hotkeys } => {
            let save = write_characters_save(repository, save).await.map_err(DbJobError::from);
            let hotkeys = repository.save_hotkeys(char_id, &hotkeys).await.map_err(DbJobError::from);
            DbJobOutcome::SaveOnLeave { save, hotkeys }
        }
    }
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    let message = panic
        .downcast_ref::<&str>()
        .map(|message| message.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string());
    format!("db job panicked: {message}")
}
