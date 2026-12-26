use std::collections::{HashMap, VecDeque};
use std::mem;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use log::{error, warn};
use sqlx::Error;

use crate::server::Server;
use crate::server::model::events::persistence_event::{SavePositionUpdate, StatusUpdate};
use crate::{Map, PersistenceEvent, Repository};

const MAX_PENDING_ORDERED: usize = 65_536;
const INITIAL_BACKOFF: Duration = Duration::from_millis(100);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
pub(crate) const SHUTDOWN_FLUSH_DEADLINE: Duration = Duration::from_secs(10);
const SAFE_SQLSTATES: [&str; 6] = ["40001", "40P01", "53300", "57P01", "57P02", "57P03"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum LifecycleState {
    #[default]
    NotStarted,
    Running,
    Finished,
}

#[derive(Default)]
pub(crate) struct PersistenceLifecycle {
    state: Mutex<LifecycleState>,
    changed: Condvar,
}

impl PersistenceLifecycle {
    fn set(&self, new_state: LifecycleState) {
        *self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = new_state;
        self.changed.notify_all();
    }

    pub(crate) fn is_running(&self) -> bool {
        *self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) == LifecycleState::Running
    }

    pub(crate) fn wait_finished(&self, timeout: Duration) -> bool {
        let state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (state, _) = self
            .changed
            .wait_timeout_while(state, timeout, |state| *state != LifecycleState::Finished)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *state == LifecycleState::Finished
    }
}

struct FinishOnDrop<'a>(&'a PersistenceLifecycle);

impl Drop for FinishOnDrop<'_> {
    fn drop(&mut self) {
        self.0.set(LifecycleState::Finished);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RetryClass {
    Safe,
    Ambiguous,
    Permanent,
}

pub(crate) fn retry_class(error: &Error) -> RetryClass {
    match error {
        Error::PoolTimedOut => RetryClass::Safe,
        Error::Database(database_error) => match database_error.code() {
            Some(code) if code.starts_with("08") || SAFE_SQLSTATES.contains(&code.as_ref()) => RetryClass::Safe,
            _ => RetryClass::Permanent,
        },
        Error::Io(_) | Error::Tls(_) | Error::Protocol(_) | Error::WorkerCrashed => RetryClass::Ambiguous,
        _ => RetryClass::Permanent,
    }
}

#[derive(Default)]
struct Writes {
    positions: HashMap<u32, SavePositionUpdate>,
    statuses: HashMap<(u32, String), StatusUpdate<u32>>,
    ordered: VecDeque<PersistenceEvent>,
}

impl Writes {
    fn is_empty(&self) -> bool {
        self.positions.is_empty() && self.statuses.is_empty() && self.ordered.is_empty()
    }

    fn len(&self) -> usize {
        self.positions.len() + self.statuses.len() + self.ordered.len()
    }
}

#[derive(Default)]
struct PendingWrites {
    writes: Writes,
    stopping: bool,
    dropped_ordered: u64,
}

impl PendingWrites {
    fn add(&mut self, event: PersistenceEvent) {
        match event {
            PersistenceEvent::SaveCharacterPosition(update) => {
                self.writes.positions.insert(update.char_id, update);
            }
            PersistenceEvent::UpdateCharacterStatusU32(update) => {
                self.writes.statuses.insert((update.char_id, update.db_column.clone()), update);
            }
            PersistenceEvent::Shutdown => self.stopping = true,
            ordered_event if self.writes.ordered.len() >= MAX_PENDING_ORDERED => {
                self.dropped_ordered += 1;
                error!(
                    "Persistence backlog is full, dropped {ordered_event:?} ({} dropped so far)",
                    self.dropped_ordered
                );
            }
            ordered_event => self.writes.ordered.push_back(ordered_event),
        }
    }

    fn restore(&mut self, unwritten: Writes) {
        for (char_id, update) in unwritten.positions {
            self.writes.positions.entry(char_id).or_insert(update);
        }
        for (key, update) in unwritten.statuses {
            self.writes.statuses.entry(key).or_insert(update);
        }
        for event in unwritten.ordered.into_iter().rev() {
            self.writes.ordered.push_front(event);
        }
    }
}

#[derive(Default)]
struct SharedWrites {
    pending: Mutex<PendingWrites>,
    changed: Condvar,
}

impl SharedWrites {
    fn lock(&self) -> MutexGuard<'_, PendingWrites> {
        self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn receive(&self, receiver: Receiver<PersistenceEvent>) {
        for event in receiver.iter() {
            let is_shutdown = event == PersistenceEvent::Shutdown;
            self.lock().add(event);
            self.changed.notify_one();
            if is_shutdown {
                return;
            }
        }
        self.lock().stopping = true;
        self.changed.notify_one();
    }
}

enum Next {
    Write(Writes),
    Finished,
}

struct Retry {
    backoff: Duration,
    not_before: Option<Instant>,
}

impl Retry {
    fn new() -> Self {
        Self {
            backoff: INITIAL_BACKOFF,
            not_before: None,
        }
    }

    fn succeeded(&mut self) {
        *self = Self::new();
    }

    fn failed(&mut self) {
        self.not_before = Some(Instant::now() + self.backoff);
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
    }
}

fn wait_for_next_write(shared: &SharedWrites, retry: &Retry, flush_deadline: &mut Option<Instant>) -> Next {
    let mut pending = shared.lock();
    loop {
        let now = Instant::now();
        if pending.stopping && flush_deadline.is_none() {
            *flush_deadline = Some(now + SHUTDOWN_FLUSH_DEADLINE);
        }
        if pending.stopping && pending.writes.is_empty() {
            return Next::Finished;
        }
        if flush_deadline.is_some_and(|deadline| now >= deadline) {
            error!(
                "Persistence flush deadline reached, dropping {} unwritten records",
                pending.writes.len()
            );
            return Next::Finished;
        }
        let retry_due = retry.not_before.is_none_or(|not_before| now >= not_before);
        if !pending.writes.is_empty() && retry_due {
            return Next::Write(mem::take(&mut pending.writes));
        }
        let wake_at = [
            flush_deadline.as_ref().copied(),
            retry.not_before.filter(|_| !pending.writes.is_empty()),
        ]
        .into_iter()
        .flatten()
        .min();
        pending = match wake_at {
            Some(wake_at) => {
                shared
                    .changed
                    .wait_timeout(pending, wake_at.saturating_duration_since(now))
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0
            }
            None => shared.changed.wait(pending).unwrap_or_else(|poisoned| poisoned.into_inner()),
        };
    }
}

fn is_idempotent(event: &PersistenceEvent) -> bool {
    !matches!(
        event,
        PersistenceEvent::IncreaseSkillLevel(_) | PersistenceEvent::DeleteItemsFromInventory(_)
    )
}

async fn write_ordered(repository: &dyn Repository, event: &PersistenceEvent) -> Result<(), Error> {
    match event {
        PersistenceEvent::DeleteItemsFromInventory(delete_items) => repository.character_inventory_consume(delete_items.clone()).await,
        PersistenceEvent::UpdateEquippedItems(equipped) => repository
            .character_inventory_wearable_item_update(equipped.char_id, equipped.items.clone())
            .await
            .map(|_| ()),
        PersistenceEvent::ResetSkills(reset_skills) => {
            repository
                .character_reset_skills(reset_skills.char_id, reset_skills.skills.clone())
                .await
        }
        PersistenceEvent::IncreaseSkillLevel(increase) => {
            repository
                .character_allocate_skill_point(increase.char_id, increase.skill.id() as i32, increase.increment)
                .await
        }
        PersistenceEvent::SaveCameraView { char_id, view } => repository.save_camera_view(*char_id, view).await,
        PersistenceEvent::SaveCharacterPosition(_) | PersistenceEvent::UpdateCharacterStatusU32(_) | PersistenceEvent::Shutdown => Ok(()),
    }
}

async fn write_coalesced_individually(repository: &dyn Repository, writes: Writes) -> Writes {
    let mut unwritten = Writes::default();
    for (char_id, position) in writes.positions {
        let result = repository
            .character_save_position(char_id, Map::name_without_ext(&position.map_name), position.x, position.y)
            .await;
        match result {
            Err(error) if retry_class(&error) != RetryClass::Permanent => {
                unwritten.positions.insert(char_id, position);
            }
            Err(error) => error!("Dropping position of char {char_id}: {error}"),
            Ok(()) => {}
        }
    }
    for (key, status) in writes.statuses {
        let result = repository
            .character_update_status(status.char_id, status.db_column.clone(), status.value)
            .await;
        match result {
            Err(error) if retry_class(&error) != RetryClass::Permanent => {
                unwritten.statuses.insert(key, status);
            }
            Err(error) => error!("Dropping {} of char {}: {error}", status.db_column, status.char_id),
            Ok(()) => {}
        }
    }
    unwritten
}

async fn write_all(repository: &dyn Repository, writes: Writes) -> Writes {
    let Writes {
        positions,
        statuses,
        mut ordered,
    } = writes;
    let batch_positions: Vec<_> = positions.values().cloned().collect();
    let batch_statuses: Vec<_> = statuses.values().cloned().collect();
    let mut unwritten = match repository.characters_apply_updates(&batch_positions, &batch_statuses).await {
        Ok(()) => Writes::default(),
        Err(error) if retry_class(&error) == RetryClass::Permanent => {
            warn!("Batched write failed permanently ({error}), writing records one by one");
            write_coalesced_individually(
                repository,
                Writes {
                    positions,
                    statuses,
                    ordered: VecDeque::new(),
                },
            )
            .await
        }
        Err(error) => {
            warn!("Batched write failed, will retry: {error}");
            Writes {
                positions,
                statuses,
                ordered: VecDeque::new(),
            }
        }
    };
    if !unwritten.positions.is_empty() || !unwritten.statuses.is_empty() {
        unwritten.ordered = ordered;
        return unwritten;
    }
    while let Some(event) = ordered.pop_front() {
        let Err(error) = write_ordered(repository, &event).await else {
            continue;
        };
        match retry_class(&error) {
            RetryClass::Safe => {
                warn!("Write {event:?} failed, will retry: {error}");
                ordered.push_front(event);
                break;
            }
            RetryClass::Ambiguous if is_idempotent(&event) => {
                warn!("Write {event:?} failed with an unknown outcome, will retry: {error}");
                ordered.push_front(event);
                break;
            }
            RetryClass::Ambiguous => error!("Dropping {event:?}, it may or may not have been applied: {error}"),
            RetryClass::Permanent => error!("Dropping {event:?}: {error}"),
        }
    }
    unwritten.ordered = ordered;
    unwritten
}

impl Server {
    pub(crate) fn persistence_thread(
        server_ref: Arc<Server>,
        persistence_event_receiver: Receiver<PersistenceEvent>,
        repository: Arc<dyn Repository>,
    ) {
        let lifecycle = server_ref.persistence_lifecycle();
        lifecycle.set(LifecycleState::Running);
        let _finished = FinishOnDrop(lifecycle);
        let shared = SharedWrites::default();
        thread::scope(|scope| {
            let shared = &shared;
            scope.spawn(move || shared.receive(persistence_event_receiver));
            let mut retry = Retry::new();
            let mut flush_deadline = None;
            while let Next::Write(writes) = wait_for_next_write(shared, &retry, &mut flush_deadline) {
                let unwritten = server_ref.runtime.block_on(write_all(repository.as_ref(), writes));
                if unwritten.is_empty() {
                    retry.succeeded();
                } else {
                    retry.failed();
                    shared.lock().restore(unwritten);
                }
            }
        });
    }
}
