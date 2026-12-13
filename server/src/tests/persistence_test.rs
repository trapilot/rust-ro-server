use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use models::status::{Status, StatusSnapshot};
use models::status_bonus::TemporaryStatusBonuses;
use sqlx::Error;
use tokio::runtime::Runtime;

use crate::repository::{
    CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MentorshipRepository, MobRepository,
    Repository, ScriptVariableRepository,
};
use crate::server::model::events::persistence_event::{CharacterSaveSnapshot, PersistenceEvent, PersistenceFlush, SavePositionUpdate};
use crate::server::model::hotkey::Hotkey;
use crate::server::persistence::run_persistence_loop;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::test_script_vm;

#[derive(Debug, PartialEq, Clone)]
enum Write {
    Position(u32),
    Characters(Vec<(i32, u32)>),
}

#[derive(Default)]
struct RecordingRepository {
    writes: Mutex<Vec<Write>>,
    fail_first_position_write: bool,
    position_attempts: Mutex<u32>,
    characters_update_delay: Duration,
}

impl RecordingRepository {
    fn writes(&self) -> Vec<Write> {
        self.writes.lock().unwrap().clone()
    }
}

impl Repository for RecordingRepository {}
impl MentorshipRepository for RecordingRepository {}
impl InventoryRepository for RecordingRepository {}
impl ItemRepository for RecordingRepository {}
impl LoginRepository for RecordingRepository {}
impl MobRepository for RecordingRepository {}
impl ScriptVariableRepository for RecordingRepository {}

#[async_trait]
impl CharacterRepository for RecordingRepository {
    async fn character_save_position(&self, char_id: u32, _map_name: String, _x: u16, _y: u16) -> Result<(), Error> {
        let mut attempts = self.position_attempts.lock().unwrap();
        *attempts += 1;
        if self.fail_first_position_write && *attempts == 1 {
            return Err(Error::PoolTimedOut);
        }
        self.writes.lock().unwrap().push(Write::Position(char_id));
        Ok(())
    }

    async fn characters_update(
        &self,
        character_statuses: Vec<&Status>,
        _statuses: Vec<StatusSnapshot>,
        char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        thread::sleep(self.characters_update_delay);
        let saved = char_ids
            .into_iter()
            .zip(character_statuses)
            .map(|(char_id, status)| (char_id, status.hp))
            .collect();
        self.writes.lock().unwrap().push(Write::Characters(saved));
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        Ok(())
    }
}

#[async_trait]
impl HotKeyRepository for RecordingRepository {
    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        Ok(())
    }
}

fn position_event(char_id: u32) -> PersistenceEvent {
    PersistenceEvent::SaveCharacterPosition(SavePositionUpdate {
        char_id,
        account_id: 2000000,
        map_name: "prontera.gat".to_string(),
        x: 10,
        y: 20,
    })
}

fn save_event(char_id: u32, hp: u32) -> PersistenceEvent {
    let mut character = create_character();
    character.char_id = char_id;
    character.status.hp = hp;
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    PersistenceEvent::SaveCharacters(vec![CharacterSaveSnapshot {
        char_id,
        account_id: character.account_id,
        status_snapshot: StatusService::instance().to_snapshot(&character.status),
        status: character.status.clone(),
        x: 10,
        y: 20,
        map_name: "prontera".to_string(),
        temporary_bonuses: TemporaryStatusBonuses::default(),
        hotkeys: vec![],
    }])
}

fn drain(repository: &RecordingRepository, events: Vec<PersistenceEvent>) {
    let runtime = Runtime::new().unwrap();
    let (sender, receiver) = sync_channel(64);
    for event in events {
        sender.send(event).unwrap();
    }
    drop(sender);
    run_persistence_loop(&runtime, &receiver, repository, || true);
}

#[test]
fn persistence_continues_after_db_error() {
    // Given
    let repository = RecordingRepository {
        fail_first_position_write: true,
        ..Default::default()
    };
    // When
    drain(&repository, vec![position_event(1), position_event(2)]);
    // Then
    assert_eq!(repository.writes(), vec![Write::Position(2)]);
}

#[test]
fn persistence_later_save_wins() {
    // Given an autosave then the save of the disconnect
    let repository = RecordingRepository::default();
    // When
    drain(&repository, vec![save_event(150000, 10), save_event(150000, 20)]);
    // Then
    assert_eq!(
        repository.writes(),
        vec![Write::Characters(vec![(150000, 10)]), Write::Characters(vec![(150000, 20)])]
    );
}

#[test]
fn flush_acks_after_prior_writes() {
    // Given
    let repository = Arc::new(RecordingRepository {
        characters_update_delay: Duration::from_millis(50),
        ..Default::default()
    });
    let (sender, receiver) = sync_channel(64);
    let persistence = {
        let repository = repository.clone();
        thread::spawn(move || {
            let runtime = Runtime::new().unwrap();
            run_persistence_loop(&runtime, &receiver, repository.as_ref(), || true);
        })
    };
    let (flush, acked) = PersistenceFlush::new();
    // When
    sender.send(save_event(1, 10)).unwrap();
    sender.send(save_event(2, 20)).unwrap();
    sender.send(PersistenceEvent::Flush(flush)).unwrap();
    // Then
    assert_eq!(acked.recv_timeout(Duration::from_secs(5)), Ok(()));
    assert_eq!(repository.writes().len(), 2);
    drop(sender);
    persistence.join().unwrap();
}

#[test]
fn persistence_writes_queued_saves_after_shutdown_flag() {
    // Given two saves queued while the server is already shutting down
    let repository = RecordingRepository::default();
    let runtime = Runtime::new().unwrap();
    let (sender, receiver) = sync_channel(64);
    sender.send(save_event(1, 10)).unwrap();
    sender.send(save_event(2, 20)).unwrap();
    drop(sender);
    // When
    run_persistence_loop(&runtime, &receiver, &repository, || false);
    // Then
    assert_eq!(
        repository.writes(),
        vec![Write::Characters(vec![(1, 10)]), Write::Characters(vec![(2, 20)])]
    );
}

#[test]
fn persistence_loop_exits_on_shutdown_event() {
    // Given only a Shutdown event, with the sender still alive
    let (sender, receiver) = sync_channel(64);
    sender.send(PersistenceEvent::Shutdown).unwrap();
    let (exited_sender, exited) = sync_channel(1);
    thread::spawn(move || {
        let runtime = Runtime::new().unwrap();
        run_persistence_loop(&runtime, &receiver, &RecordingRepository::default(), || true);
        exited_sender.send(()).unwrap();
    });
    // When / Then
    assert_eq!(exited.recv_timeout(Duration::from_secs(5)), Ok(()));
    drop(sender);
}
