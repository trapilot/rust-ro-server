use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use models::status::{Status, StatusSnapshot};
use movement::Movable;
use packets::packets::{PacketZcAckItemComposition, PacketZcLongParChange, PacketZcPcPurchaseResult};
use packets::packets_parser::parse;
use sqlx::Error;

use crate::repository::model::item_model::InventoryItemModel;
use crate::repository::{
    CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MentorshipRepository, MobRepository,
    Repository, ScriptVariableRepository,
};
use crate::server::Server;
use crate::server::game_loop::WorldClock;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{
    CharacterAddItems, CharacterRemoveItem, CharacterRemoveItems, CharacterSlotCard, CharacterZeny, GameEvent,
};
use crate::server::model::events::inventory_tx::{InsertedInventoryRow, InventoryTx, InventoryTxDone, InventoryTxOutcome};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::events::persistence_event::{InventoryItemUpdate, PersistenceEvent, PersistenceFlush};
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map::MAP_EXT;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::persistence::run_persistence_loop;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::tests::common;
use crate::tests::common::character_helper::{add_items_in_inventory, create_character};
use crate::tests::common::map_instance_helper::create_empty_map_instance;
use crate::tests::world_loop_test::{character_move, server_with_repository};

const CHAR_A: u32 = 150000;
const CHAR_B: u32 = 150001;
const WAIT: Duration = Duration::from_secs(10);

type AddCall = (Vec<InventoryItemUpdate>, Option<(u32, i32)>);
type RemoveCall = (Vec<(InventoryItemModel, CharacterRemoveItem)>, Option<(u32, i32)>);

#[derive(Default)]
struct TxRepository {
    loop_thread: Mutex<Option<ThreadId>>,
    calls_from_loop_thread: AtomicUsize,
    delay_ms_by_char: Mutex<HashMap<u32, u64>>,
    fail: AtomicBool,
    next_row_id: AtomicI32,
    add_calls: Mutex<Vec<AddCall>>,
    remove_calls: Mutex<Vec<RemoveCall>>,
    slot_card_calls: Mutex<Vec<(i32, InventoryItemModel, InventoryItemModel)>>,
    saved_zeny: Mutex<Vec<(i32, u32)>>,
    zeny_trail: Mutex<Vec<(u32, u32)>>,
    db_zeny: Mutex<HashMap<u32, u32>>,
    scripts: Mutex<Vec<(i32, String)>>,
    script_queries: AtomicUsize,
    single_script_queries: AtomicUsize,
}

impl TxRepository {
    fn enter(&self, char_id: Option<u32>) {
        if *self.loop_thread.lock().unwrap() == Some(thread::current().id()) {
            self.calls_from_loop_thread.fetch_add(1, Ordering::SeqCst);
        }
        let delay = char_id
            .and_then(|id| self.delay_ms_by_char.lock().unwrap().get(&id).copied())
            .unwrap_or(0);
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
    }

    fn failure(&self) -> Result<(), Error> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Error::Protocol("mocked failure".to_string()));
        }
        Ok(())
    }

    fn slow_down(&self, char_id: u32, delay_ms: u64) {
        self.delay_ms_by_char.lock().unwrap().insert(char_id, delay_ms);
    }
}

impl Repository for TxRepository {}
impl MentorshipRepository for TxRepository {}
impl LoginRepository for TxRepository {}
impl MobRepository for TxRepository {}
impl ScriptVariableRepository for TxRepository {}

#[async_trait]
impl HotKeyRepository for TxRepository {
    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        Ok(())
    }
}

#[async_trait]
impl CharacterRepository for TxRepository {
    async fn characters_update(
        &self,
        character_statuses: Vec<&Status>,
        _statuses: Vec<StatusSnapshot>,
        char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        let mut saved = self.saved_zeny.lock().unwrap();
        let mut db_zeny = self.db_zeny.lock().unwrap();
        for (status, char_id) in character_statuses.iter().zip(char_ids) {
            saved.push((char_id, status.zeny));
            db_zeny.insert(char_id as u32, status.zeny);
        }
        Ok(())
    }

    async fn character_update_status(&self, _char_id: u32, _db_column: String, _value: u32) -> Result<(), Error> {
        self.enter(None);
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &models::status_bonus::TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn character_load_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
    ) -> Result<models::status_bonus::TemporaryStatusBonuses, Error> {
        self.enter(None);
        Ok(models::status_bonus::TemporaryStatusBonuses::empty())
    }
}

#[async_trait]
impl ItemRepository for TxRepository {
    async fn get_all_item_scripts(&self) -> Result<Vec<(i32, String)>, Error> {
        self.script_queries.fetch_add(1, Ordering::SeqCst);
        Ok(self.scripts.lock().unwrap().clone())
    }

    async fn get_item_script(&self, _item_id: i32) -> Result<String, Error> {
        self.single_script_queries.fetch_add(1, Ordering::SeqCst);
        Err(Error::RowNotFound)
    }
}

#[async_trait]
impl InventoryRepository for TxRepository {
    async fn character_inventory_update_add(
        &self,
        inventory_update_items: &[InventoryItemUpdate],
        zeny: Option<(u32, i32)>,
    ) -> Result<Vec<InsertedInventoryRow>, Error> {
        let char_id = inventory_update_items.first().map(|item| item.char_id as u32);
        self.enter(char_id);
        self.failure()?;
        self.add_calls.lock().unwrap().push((inventory_update_items.to_vec(), zeny));
        if let Some((zeny_after, zeny_char_id)) = zeny {
            self.db_zeny.lock().unwrap().insert(zeny_char_id as u32, zeny_after);
            self.zeny_trail.lock().unwrap().push((zeny_char_id as u32, zeny_after));
        }
        Ok(inventory_update_items
            .iter()
            .map(|item| InsertedInventoryRow {
                id: self.next_row_id.fetch_add(1, Ordering::SeqCst) + 1,
                item_id: item.item_id,
                unique_id: if item.stackable { 0 } else { item.unique_id },
            })
            .collect())
    }

    async fn character_inventory_update_remove(
        &self,
        inventory_update_items: &Vec<(InventoryItemModel, CharacterRemoveItem)>,
        zeny: Option<(u32, i32)>,
    ) -> Result<(), Error> {
        let char_id = inventory_update_items.first().map(|(_, removal)| removal.char_id);
        self.enter(char_id);
        self.failure()?;
        self.remove_calls.lock().unwrap().push((inventory_update_items.clone(), zeny));
        if let Some((zeny_after, zeny_char_id)) = zeny {
            self.db_zeny.lock().unwrap().insert(zeny_char_id as u32, zeny_after);
            self.zeny_trail.lock().unwrap().push((zeny_char_id as u32, zeny_after));
        }
        Ok(())
    }

    async fn character_slot_card(
        &self,
        char_id: i32,
        card_inventory_item: &InventoryItemModel,
        equipment_inventory_item: &InventoryItemModel,
    ) -> Result<i32, Error> {
        self.enter(Some(char_id as u32));
        self.failure()?;
        self.slot_card_calls
            .lock()
            .unwrap()
            .push((char_id, card_inventory_item.clone(), equipment_inventory_item.clone()));
        Ok(0)
    }

    async fn character_inventory_fetch(&self, _char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
        self.enter(None);
        Ok(vec![])
    }
}

struct Env {
    server: Arc<Server>,
    repository: Arc<TxRepository>,
    persistence_sender: SyncSender<PersistenceEvent>,
    notifications: Option<Receiver<Notification>>,
    received: Mutex<Vec<(u32, Vec<u8>)>>,
    worker: Option<JoinHandle<()>>,
    clock: Mutex<WorldClock>,
}

impl Env {
    fn new() -> Self {
        let repository = Arc::new(TxRepository::default());
        *repository.loop_thread.lock().unwrap() = Some(thread::current().id());
        let (persistence_sender, persistence_events) = sync_channel::<PersistenceEvent>(2048);
        let (server, _tasks_queue, _notification_sender, notifications) =
            server_with_repository(repository.clone(), persistence_sender.clone(), persistence_sender.clone());
        let worker = {
            let server = server.clone();
            let repository = repository.clone();
            thread::spawn(move || {
                run_persistence_loop(server.runtime(), &persistence_events, repository.as_ref(), &|event| {
                    server.add_to_next_tick(event)
                })
            })
        };
        Env {
            server,
            repository,
            persistence_sender,
            notifications: Some(notifications),
            received: Default::default(),
            worker: Some(worker),
            clock: Default::default(),
        }
    }

    fn discard_notifications_in_background(&mut self) {
        let notifications = self.notifications.take().unwrap();
        thread::spawn(move || while notifications.recv().is_ok() {});
    }

    fn with_characters(characters: &[(u32, u32)]) -> Self {
        let env = Self::new();
        for (char_id, zeny) in characters {
            env.add_character(*char_id, *zeny);
        }
        env
    }

    fn add_character(&self, char_id: u32, zeny: u32) {
        let mut character = create_character();
        character.char_id = char_id;
        character.account_id = char_id + 1_000_000;
        character.loaded_from_client_side = false;
        character.change_zeny(zeny);
        self.server.state_mut().insert_character(character);
    }

    fn give(&self, char_id: u32, aegis_name: &str, amount: i16) -> usize {
        let mut state = self.server.state_mut();
        let character = state.characters_mut().get_mut(&char_id).unwrap();
        let index = add_items_in_inventory(character, aegis_name, amount);
        let id = 700 + index as i32;
        character.inventory[index].as_mut().unwrap().id = id;
        index
    }

    fn send(&self, event: GameEvent) {
        self.server.add_to_next_tick(event);
    }

    fn tick(&self) {
        Server::game_loop_iteration(&self.server, 0);
    }

    fn flush(&self) {
        let (flush, ack) = PersistenceFlush::new();
        self.persistence_sender.send(PersistenceEvent::Flush(flush)).unwrap();
        ack.recv_timeout(WAIT).expect("persistence thread did not drain its queue");
    }

    /// Drains the persistence FIFO, then lets the loop apply what came back.
    fn settle(&self) {
        for _ in 0..12 {
            self.flush();
            self.tick();
        }
    }

    fn world_iteration(&self, tick: u128) {
        let (notification_sender, _notifications) = sync_channel::<Notification>(16);
        let (persistence_sender, _persistence_events) = sync_channel::<PersistenceEvent>(16);
        Server::world_loop_iteration(
            &self.server,
            tick,
            &mut self.clock.lock().unwrap(),
            &notification_sender,
            &persistence_sender,
        );
    }

    fn with_character<R>(&self, char_id: u32, read: impl FnOnce(&Character) -> R) -> R {
        let state = self.server.state();
        read(state.get_character(char_id).unwrap())
    }

    fn zeny(&self, char_id: u32) -> u32 {
        self.with_character(char_id, |character| character.get_zeny())
    }

    fn bag(&self, char_id: u32) -> Vec<InventoryItemModel> {
        self.with_character(char_id, |character| character.inventory.iter().flatten().cloned().collect())
    }

    fn is_gated(&self, char_id: u32) -> bool {
        self.server.state().is_inventory_gated(char_id)
    }

    fn collect_packets(&self) {
        let mut received = self.received.lock().unwrap();
        let Some(notifications) = &self.notifications else { return };
        for notification in notifications.try_iter() {
            if let Notification::Char(notification) = notification {
                received.push((notification.char_id(), notification.serialized_packet().clone()));
            }
        }
    }

    fn purchase_results(&self, char_id: u32) -> Vec<u8> {
        self.collect_packets();
        let packetver = self.server.packetver();
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, _)| *id == char_id)
            .filter_map(|(_, raw)| {
                parse(raw, packetver)
                    .as_any()
                    .downcast_ref::<PacketZcPcPurchaseResult>()
                    .map(|packet| packet.result)
            })
            .collect()
    }

    fn zeny_packets(&self, char_id: u32) -> Vec<i32> {
        self.collect_packets();
        let packetver = self.server.packetver();
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, _)| *id == char_id)
            .filter_map(|(_, raw)| {
                parse(raw, packetver)
                    .as_any()
                    .downcast_ref::<PacketZcLongParChange>()
                    .map(|packet| packet.amount)
            })
            .collect()
    }

    fn composition_acks(&self, char_id: u32) -> Vec<u8> {
        self.collect_packets();
        let packetver = self.server.packetver();
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, _)| *id == char_id)
            .filter_map(|(_, raw)| {
                parse(raw, packetver)
                    .as_any()
                    .downcast_ref::<PacketZcAckItemComposition>()
                    .map(|packet| packet.result)
            })
            .collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.persistence_sender.send(PersistenceEvent::Shutdown).ok();
        if let Some(worker) = self.worker.take() {
            worker.join().ok();
        }
    }
}

fn item_named(aegis_name: &str, amount: i16) -> InventoryItemModel {
    common::before_all();
    let item = GlobalConfigService::instance().get_item_by_name(aegis_name);
    InventoryItemModel::from_item_model(item, amount, true)
}

fn price_buy(aegis_name: &str) -> u32 {
    common::before_all();
    GlobalConfigService::instance().get_item_by_name(aegis_name).price_buy.unwrap() as u32
}

fn add_items_event(char_id: u32, buy: bool, items: Vec<InventoryItemModel>) -> GameEvent {
    GameEvent::CharacterAddItems(CharacterAddItems {
        char_id,
        should_perform_check: true,
        buy,
        items,
    })
}

fn sell_event(char_id: u32, index: usize, amount: i16, price: i32) -> GameEvent {
    GameEvent::CharacterSellItems(CharacterRemoveItems {
        char_id,
        sell: true,
        items: vec![CharacterRemoveItem {
            char_id,
            index,
            amount,
            price,
        }],
        notify_client: true,
    })
}

fn drop_event(char_id: u32, index: usize, amount: i16) -> GameEvent {
    GameEvent::CharacterDropItem(CharacterRemoveItem {
        char_id,
        index,
        amount,
        price: 0,
    })
}

fn slot_card_event(char_id: u32, card_index: usize, equip_index: usize) -> GameEvent {
    GameEvent::CharacterSlotCard(CharacterSlotCard {
        char_id,
        card_index,
        equip_index,
    })
}

fn register_map_instance_of(env: &Env, char_id: u32) -> Arc<TasksQueue<MapEvent>> {
    let map_events = Arc::new(TasksQueue::new());
    let (notification_sender, _notifications) = sync_channel::<Notification>(16);
    let instance = create_empty_map_instance(notification_sender, map_events.clone());
    instance.publish_view();
    let map_name = env.with_character(char_id, |character| {
        character.current_map_name().trim_end_matches(MAP_EXT).to_string()
    });
    env.server
        .state_mut()
        .map_instances_mut()
        .insert(map_name, vec![Arc::new(instance)]);
    map_events
}

// ---- G: gate ----

#[test]
fn s6_gate_released_after_done() {
    // Given a character whose first add is still in the database
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.repository.slow_down(CHAR_A, 100);
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.tick();
    assert!(env.is_gated(CHAR_A));
    // When the database answers
    env.settle();
    // Then the gate is open again and the next add dispatches at once
    assert!(!env.is_gated(CHAR_A));
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.tick();
    assert!(env.is_gated(CHAR_A));
    env.settle();
    assert_eq!(env.bag(CHAR_A).iter().map(|item| item.amount).sum::<i16>(), 2);
}

#[test]
fn s6_gate_cleared_on_leave() {
    // Given a character with a tx in flight and an event waiting behind it
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.repository.slow_down(CHAR_A, 200);
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.tick();
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.tick();
    assert!(env.is_gated(CHAR_A));
    // When the character leaves
    env.server.disconnect_character(CHAR_A);
    // Then no gate is left behind for a later session of the same character
    assert!(!env.is_gated(CHAR_A));
    env.add_character(CHAR_A, 0);
    env.settle();
    assert!(env.bag(CHAR_A).is_empty());
    assert!(!env.is_gated(CHAR_A));
}

// ---- A: add ----

#[test]
fn s6_add_merges_stackables() {
    // Given a stack already in the bag
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    let index = env.give(CHAR_A, "Red_Potion", 4);
    // When one event adds the same stackable twice and the bag already holds it
    env.send(add_items_event(
        CHAR_A,
        false,
        vec![item_named("Red_Potion", 2), item_named("Red_Potion", 3)],
    ));
    env.settle();
    // Then the database gets one increment of 5 and the bag one stack of 9 that
    // kept its row id
    let adds = env.repository.add_calls.lock().unwrap();
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0].0.len(), 1);
    assert_eq!(adds[0].0[0].amount, 5);
    drop(adds);
    let bag = env.bag(CHAR_A);
    assert_eq!(bag.len(), 1);
    assert_eq!(bag[0].amount, 9);
    assert_eq!(bag[0].id, 700 + index as i32);
}

#[test]
fn s6_add_buy_insufficient_zeny() {
    // Given less zeny than the price
    let potion_price = price_buy("Red_Potion");
    let env = Env::with_characters(&[(CHAR_A, potion_price * 2 - 1)]);
    // When buying two
    env.send(add_items_event(CHAR_A, true, vec![item_named("Red_Potion", 2)]));
    env.settle();
    // Then the client is refused, nothing is written and nothing is gated
    assert_eq!(env.purchase_results(CHAR_A), vec![1]);
    assert_eq!(env.zeny(CHAR_A), potion_price * 2 - 1);
    assert!(env.bag(CHAR_A).is_empty());
    assert!(env.repository.add_calls.lock().unwrap().is_empty());
    assert!(!env.is_gated(CHAR_A));
}

#[test]
fn s6_add_buy_failure_restores_zeny() {
    // Given a database that rejects the transaction
    let env = Env::with_characters(&[(CHAR_A, 1000)]);
    env.repository.fail.store(true, Ordering::SeqCst);
    // When buying two
    env.send(add_items_event(CHAR_A, true, vec![item_named("Red_Potion", 2)]));
    env.settle();
    // Then the zeny is given back, the item is not delivered and the client is told
    assert_eq!(env.zeny(CHAR_A), 1000);
    assert!(env.bag(CHAR_A).is_empty());
    assert_eq!(env.purchase_results(CHAR_A), vec![1]);
    assert_eq!(env.zeny_packets(CHAR_A).last(), Some(&1000));
    assert!(!env.is_gated(CHAR_A));
}

// ---- R: remove ----

#[test]
fn s6_remove_sell_failure_restores() {
    // Given a database that rejects the transaction
    let env = Env::with_characters(&[(CHAR_A, 100)]);
    env.give(CHAR_A, "Jellopy", 5);
    env.repository.fail.store(true, Ordering::SeqCst);
    // When selling two
    env.send(sell_event(CHAR_A, 0, 2, 50));
    env.settle();
    // Then the credit is taken back and the bag is untouched
    assert_eq!(env.zeny(CHAR_A), 100);
    assert_eq!(env.bag(CHAR_A)[0].amount, 5);
    assert_eq!(env.purchase_results(CHAR_A), vec![1]);
    assert_eq!(env.zeny_packets(CHAR_A).last(), Some(&100));
}

#[test]
fn s6_remove_drop_on_done_only() {
    // Given a knife in the bag and an instance to drop it in
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.give(CHAR_A, "Knife", 1);
    let map_events = register_map_instance_of(&env, CHAR_A);
    env.repository.slow_down(CHAR_A, 150);
    // When dropping it
    env.send(drop_event(CHAR_A, 0, 1));
    env.tick();
    // Then nothing reaches the map while the database works
    let before_done: Vec<MapEvent> = std::iter::from_fn(|| map_events.pop()).flatten().collect();
    assert!(
        !before_done.iter().any(|event| matches!(event, MapEvent::CharDropItems(_))),
        "{before_done:?}"
    );
    assert_eq!(env.bag(CHAR_A).len(), 1);
    // And the map gets the drop once the database confirmed it
    env.settle();
    assert!(env.bag(CHAR_A).is_empty());
    let dropped: Vec<MapEvent> = std::iter::from_fn(|| map_events.pop()).flatten().collect();
    assert!(
        dropped
            .iter()
            .any(|event| matches!(event, MapEvent::CharDropItems(drop) if drop.owner_id == CHAR_A)),
        "{dropped:?}"
    );
}

// ---- C: card ----

#[test]
fn s6_card_applied_on_done() {
    // Given a card and an equipment with a free slot
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.give(CHAR_A, "Wilow_Card", 1);
    env.give(CHAR_A, "Sunglasses_", 1);
    env.repository.slow_down(CHAR_A, 150);
    // When slotting
    env.send(slot_card_event(CHAR_A, 0, 1));
    env.tick();
    // Then the card is still in the bag and the client has no answer yet
    assert_eq!(env.bag(CHAR_A).len(), 2);
    assert!(env.composition_acks(CHAR_A).is_empty());
    // And the database confirmation applies it: card consumed, slot filled, success
    // sent
    env.settle();
    let bag = env.bag(CHAR_A);
    assert_eq!(bag.len(), 1);
    assert_ne!(bag[0].card0, 0);
    assert_eq!(env.composition_acks(CHAR_A), vec![0]);
    assert_eq!(env.repository.slot_card_calls.lock().unwrap().len(), 1);
}

// ---- P: persistence ----

#[test]
fn s6_persist_done_on_error() {
    // Given a failing database behind the persistence loop
    let repository = Arc::new(TxRepository::default());
    repository.fail.store(true, Ordering::SeqCst);
    let (sender, events) = sync_channel::<PersistenceEvent>(8);
    let completed: Arc<Mutex<Vec<GameEvent>>> = Default::default();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let tx = InventoryTx::Add {
        char_id: CHAR_A,
        items: vec![item_named("Red_Potion", 1)],
        buy: false,
        zeny_before: 0,
        zeny_after: None,
    };
    sender.send(PersistenceEvent::InventoryTx(tx.clone())).unwrap();
    sender.send(PersistenceEvent::Shutdown).unwrap();
    // When the loop handles it
    let sink = completed.clone();
    run_persistence_loop(&runtime, &events, repository.as_ref(), &move |event| {
        sink.lock().unwrap().push(event)
    });
    // Then the loop still gets its Done, carrying the error
    let completed = completed.lock().unwrap();
    assert_eq!(completed.len(), 1);
    match &completed[0] {
        GameEvent::InventoryTxDone(InventoryTxDone { tx: done_tx, result }) => {
            assert_eq!(done_tx, &tx);
            assert!(
                matches!(result, Err(message) if message.contains("mocked failure")),
                "{result:?}"
            );
        }
        other => panic!("unexpected event {other:?}"),
    }
}

// ---- E: enter ----

fn new_character_with_bag() -> crate::server::model::events::game_event::NewCharacter {
    let mut status = create_character().status;
    status.zeny = 10;
    let mut knife = item_named("Knife", 1);
    knife.id = 41;
    knife.unique_id = 99;
    let mut potions = item_named("Red_Potion", 3);
    potions.id = 42;
    crate::server::model::events::game_event::NewCharacter {
        name: "Entering".to_string(),
        char_id: CHAR_B,
        account_id: CHAR_B + 1_000_000,
        status,
        x: 150,
        y: 150,
        dir: 0,
        map_name: "prontera".to_string(),
        sex: 1,
        hotkeys: vec![],
        inventory: vec![knife, potions],
        temporary_bonuses: Default::default(),
    }
}

#[test]
fn s6_enter_loads_off_loop() {
    // Given a selected character that arrives with its bag
    let env = Env::new();
    let (enter, entered) = crate::server::model::events::game_event::CharacterEnterServer::new(new_character_with_bag());
    // When the loop enters it and runs the join
    env.send(GameEvent::CharacterEnterServer(enter));
    env.tick();
    env.send(GameEvent::CharacterJoinGame(CHAR_B));
    env.send(GameEvent::CharacterInitInventory(CHAR_B));
    env.tick();
    // Then the bag is there and the loop never called the repository
    entered.recv_timeout(WAIT).unwrap();
    let bag = env.bag(CHAR_B);
    assert_eq!(bag.len(), 2);
    assert!(bag.iter().any(|item| item.id == 42 && item.amount == 3));
    assert_eq!(env.repository.calls_from_loop_thread.load(Ordering::SeqCst), 0);
    assert!(!env.is_gated(CHAR_B));
}

#[test]
fn s6_enter_map_change_sends_from_memory() {
    // Given a character in the world with a bag that exists only in memory
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.give(CHAR_A, "Red_Potion", 3);
    // When the client asks for its inventory again (map change)
    env.send(GameEvent::CharacterInitInventory(CHAR_A));
    env.tick();
    // Then the bag is neither re-read from the database nor lost
    assert_eq!(env.repository.calls_from_loop_thread.load(Ordering::SeqCst), 0);
    let bag = env.bag(CHAR_A);
    assert_eq!(bag.len(), 1);
    assert_eq!(bag[0].amount, 3);
    assert!(!env.is_gated(CHAR_A));
}

// ---- S: scripts ----

#[test]
fn s6_script_preloaded_no_db() {
    // Given an item script stored in the database
    let env = Env::new();
    env.repository.scripts.lock().unwrap().push((501, "bonus bStr, 10;".to_string()));
    // When the server preloads at boot and the script is then looked up
    env.server.item_service().preload_item_scripts(env.server.runtime());
    let first = env.server.item_service().get_item_script(501).is_some();
    let second = env.server.item_service().get_item_script(501).is_some();
    let unknown = env.server.item_service().get_item_script(502).is_none();
    // Then it is served from memory: one bulk query, none per lookup
    assert!(first && second && unknown);
    assert_eq!(env.repository.script_queries.load(Ordering::SeqCst), 1);
    assert_eq!(env.repository.single_script_queries.load(Ordering::SeqCst), 0);
    assert_eq!(env.repository.calls_from_loop_thread.load(Ordering::SeqCst), 0);
}

#[test]
fn s6_done_for_missing_character_is_ignored() {
    // Given a Done arriving after its character left
    let env = Env::new();
    env.send(GameEvent::InventoryTxDone(InventoryTxDone {
        tx: InventoryTx::Add {
            char_id: CHAR_B,
            items: vec![item_named("Red_Potion", 1)],
            buy: false,
            zeny_before: 0,
            zeny_after: None,
        },
        result: Ok(InventoryTxOutcome::Added(vec![])),
    }));
    // When the loop runs
    env.tick();
    // Then nothing panics and no gate appears
    assert!(!env.is_gated(CHAR_B));
}

// ---- INV-1: no repository call on the world loop ----

#[test]
fn s6_loop_no_repository_call_on_owner() {
    // Given a character with a bag, a card and an equipment
    let env = Env::with_characters(&[(CHAR_A, 1000)]);
    env.give(CHAR_A, "Jellopy", 5);
    env.give(CHAR_A, "Knife", 1);
    env.give(CHAR_A, "Wilow_Card", 1);
    env.give(CHAR_A, "Sunglasses_", 1);
    // When every kind of inventory operation runs through the loop
    env.send(add_items_event(CHAR_A, true, vec![item_named("Red_Potion", 1)]));
    env.send(sell_event(CHAR_A, 0, 1, 5));
    env.send(drop_event(CHAR_A, 1, 1));
    env.send(slot_card_event(CHAR_A, 2, 3));
    env.send(GameEvent::CharacterInitInventory(CHAR_A));
    env.send(GameEvent::CharacterUpdateZeny(CharacterZeny {
        char_id: CHAR_A,
        zeny: 777,
    }));
    env.settle();
    // Then the world loop thread never touched the repository
    assert_eq!(env.repository.calls_from_loop_thread.load(Ordering::SeqCst), 0);
    assert!(!env.is_gated(CHAR_A));
    assert_eq!(env.zeny(CHAR_A), 777);
    assert!(!env.repository.add_calls.lock().unwrap().is_empty());
    assert!(!env.repository.remove_calls.lock().unwrap().is_empty());
    assert!(!env.repository.slot_card_calls.lock().unwrap().is_empty());
}

#[test]
fn s6_loop_slow_db_does_not_stall_others() {
    // Given a database that needs 500 ms for character A and a second character B
    let env = Env::with_characters(&[(CHAR_A, 0), (CHAR_B, 0)]);
    env.repository.slow_down(CHAR_A, 500);
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    // When the loop dispatches A's transaction and B starts walking
    let mut slowest = Duration::ZERO;
    let mut timed_iteration = |tick: u128| {
        let started = Instant::now();
        env.world_iteration(tick);
        slowest = slowest.max(started.elapsed());
    };
    timed_iteration(0);
    env.server.add_to_next_movement_tick(character_move(CHAR_B));
    let mut iterations_until_moving = 0;
    for tick in [40, 80, 120] {
        timed_iteration(tick);
        iterations_until_moving += 1;
        if env.with_character(CHAR_B, |character| character.is_moving()) {
            break;
        }
    }
    // Then B moved within 3 iterations, no iteration took more than 100 ms, A is
    // still waiting
    assert!(env.with_character(CHAR_B, |character| character.is_moving()));
    assert!(iterations_until_moving <= 3);
    assert!(slowest <= Duration::from_millis(100), "slowest iteration {slowest:?}");
    assert!(env.is_gated(CHAR_A));
    env.settle();
    assert_eq!(env.bag(CHAR_A).len(), 1);
}

// ---- INV-2: per-character ordering ----

#[test]
fn s6_gate_defers_in_order() {
    // Given three adds for the same character in one iteration
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.send(add_items_event(CHAR_A, false, vec![item_named("Jellopy", 1)]));
    env.send(add_items_event(CHAR_A, false, vec![item_named("Knife", 1)]));
    // When the loop handles them one database answer at a time
    env.tick();
    assert!(env.is_gated(CHAR_A));
    assert!(env.bag(CHAR_A).is_empty());
    let mut bag_sizes = vec![];
    for _ in 0..3 {
        env.flush();
        env.tick();
        bag_sizes.push(env.bag(CHAR_A).len());
    }
    // Then they reached the database one after another, in order, each one released
    // by the previous Done
    assert_eq!(bag_sizes, vec![1, 2, 3]);
    let sent_order: Vec<i32> = env
        .repository
        .add_calls
        .lock()
        .unwrap()
        .iter()
        .map(|(items, _)| items[0].item_id)
        .collect();
    let expected_order: Vec<i32> = ["Red_Potion", "Jellopy", "Knife"]
        .iter()
        .map(|name| item_named(name, 1).item_id)
        .collect();
    assert_eq!(sent_order, expected_order);
    assert!(!env.is_gated(CHAR_A));
}

#[test]
fn s6_gate_other_chars_unaffected() {
    // Given character A waiting for a slow database and an update behind it
    let env = Env::with_characters(&[(CHAR_A, 0), (CHAR_B, 0)]);
    env.repository.slow_down(CHAR_A, 200);
    env.send(add_items_event(CHAR_A, false, vec![item_named("Red_Potion", 1)]));
    env.send(GameEvent::CharacterUpdateZeny(CharacterZeny {
        char_id: CHAR_A,
        zeny: 500,
    }));
    // When character B has the same kind of event in the same iteration
    env.send(GameEvent::CharacterUpdateZeny(CharacterZeny {
        char_id: CHAR_B,
        zeny: 777,
    }));
    env.tick();
    // Then B is served at once while A's update waits for A's transaction
    assert_eq!(env.zeny(CHAR_B), 777);
    assert!(!env.is_gated(CHAR_B));
    assert_eq!(env.zeny(CHAR_A), 0);
    assert!(env.is_gated(CHAR_A));
    env.settle();
    assert_eq!(env.zeny(CHAR_A), 500);
    assert_eq!(env.bag(CHAR_A).len(), 1);
}

// ---- INV-3: zeny is memory-first and the persisted value follows ----

#[test]
fn s6_add_buy_debits_memory_first() {
    // Given a buyer with 1000 zeny and a database that needs time
    let potion_price = price_buy("Red_Potion");
    let env = Env::with_characters(&[(CHAR_A, 1000)]);
    env.repository.slow_down(CHAR_A, 150);
    // When buying two potions
    env.send(add_items_event(CHAR_A, true, vec![item_named("Red_Potion", 2)]));
    env.tick();
    // Then the memory zeny is debited before the database answered and the bag is
    // still empty
    let expected_zeny = 1000 - 2 * potion_price;
    assert_eq!(env.zeny(CHAR_A), expected_zeny);
    assert!(env.bag(CHAR_A).is_empty());
    assert!(env.purchase_results(CHAR_A).is_empty());
    // And once confirmed the items arrive and the database was given the same zeny
    env.settle();
    assert_eq!(env.bag(CHAR_A)[0].amount, 2);
    assert_eq!(env.zeny(CHAR_A), expected_zeny);
    assert_eq!(
        env.repository.add_calls.lock().unwrap()[0].1,
        Some((expected_zeny, CHAR_A as i32))
    );
    assert_eq!(env.purchase_results(CHAR_A), vec![0]);
    assert_eq!(env.zeny_packets(CHAR_A).last(), Some(&(expected_zeny as i32)));
}

#[test]
fn s6_remove_sell_credits_memory_first() {
    // Given a seller with 100 zeny and five jellopies
    let env = Env::with_characters(&[(CHAR_A, 100)]);
    env.give(CHAR_A, "Jellopy", 5);
    env.repository.slow_down(CHAR_A, 150);
    // When selling two for 30 each
    env.send(sell_event(CHAR_A, 0, 2, 30));
    env.tick();
    // Then the credit is in memory right away while the bag is untouched
    assert_eq!(env.zeny(CHAR_A), 160);
    assert_eq!(env.bag(CHAR_A)[0].amount, 5);
    // And once confirmed the bag shrinks and the database got the same zeny
    env.settle();
    assert_eq!(env.bag(CHAR_A)[0].amount, 3);
    assert_eq!(env.zeny(CHAR_A), 160);
    assert_eq!(env.repository.remove_calls.lock().unwrap()[0].1, Some((160, CHAR_A as i32)));
    assert_eq!(env.purchase_results(CHAR_A), vec![0]);
    assert_eq!(env.zeny_packets(CHAR_A).last(), Some(&160));
}

#[test]
fn s6_persist_snapshot_sees_post_tx_zeny() {
    // Given a buy in flight and an autosave due right after it
    let potion_price = price_buy("Red_Potion");
    let env = Env::with_characters(&[(CHAR_A, 1000)]);
    env.server
        .state_mut()
        .characters_mut()
        .get_mut(&CHAR_A)
        .unwrap()
        .loaded_from_client_side = true;
    env.repository.slow_down(CHAR_A, 100);
    env.send(add_items_event(CHAR_A, true, vec![item_named("Red_Potion", 1)]));
    env.tick();
    // When the autosave snapshot is taken while the transaction is still running
    env.server.autosave_characters(0);
    env.settle();
    // Then the snapshot carries the debited zeny and the database ends with the
    // same value
    let expected_zeny = 1000 - potion_price;
    let saved = env.repository.saved_zeny.lock().unwrap().clone();
    assert_eq!(saved, vec![(CHAR_A as i32, expected_zeny)]);
    assert_eq!(env.repository.db_zeny.lock().unwrap()[&CHAR_A], expected_zeny);
    assert_eq!(env.zeny(CHAR_A), expected_zeny);
}

// ---- INV-4: new items carry the database ids ----

#[test]
fn s6_add_assigns_db_ids() {
    // Given a character that receives a stack and two knives
    let env = Env::with_characters(&[(CHAR_A, 0)]);
    env.send(add_items_event(
        CHAR_A,
        false,
        vec![item_named("Red_Potion", 3), item_named("Knife", 1), item_named("Knife", 1)],
    ));
    // When the database confirmed the insert
    env.settle();
    // Then every item in the bag carries the row id returned by the database and
    // each knife its own unique id
    let adds = env.repository.add_calls.lock().unwrap().clone();
    let sent_unique_ids: Vec<i64> = adds[0].0.iter().filter(|item| !item.stackable).map(|item| item.unique_id).collect();
    assert_eq!(sent_unique_ids.len(), 2);
    assert!(sent_unique_ids.iter().all(|unique_id| *unique_id != 0));
    assert_ne!(sent_unique_ids[0], sent_unique_ids[1]);
    let bag = env.bag(CHAR_A);
    assert_eq!(bag.len(), 3);
    assert!(bag.iter().all(|item| item.id > 0));
    let mut knife_unique_ids: Vec<i64> = bag
        .iter()
        .filter(|item| item.item_id == item_named("Knife", 1).item_id)
        .map(|item| item.unique_id)
        .collect();
    knife_unique_ids.sort_unstable();
    let mut expected = sent_unique_ids.clone();
    expected.sort_unstable();
    assert_eq!(knife_unique_ids, expected);
    let ids: std::collections::BTreeSet<i32> = bag.iter().map(|item| item.id).collect();
    assert_eq!(ids.len(), 3);
    // And selling one of them reaches the database with that row id, not 0
    let knife_index = env.with_character(CHAR_A, |character| {
        character
            .inventory
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|item| item.item_id == item_named("Knife", 1).item_id))
            .unwrap()
    });
    let knife_row_id = env.with_character(CHAR_A, |character| character.inventory[knife_index].as_ref().unwrap().id);
    env.send(sell_event(CHAR_A, knife_index, 1, 10));
    env.settle();
    let removals = env.repository.remove_calls.lock().unwrap().clone();
    assert_eq!(removals[0].0[0].0.id, knife_row_id);
    assert_ne!(knife_row_id, 0);
}

// ---- X1: stress ----

struct StressModel {
    zeny: u32,
    potions: i16,
    knives: usize,
    trail: Vec<u32>,
}

fn stress_events(char_id: u32, seed: u64) -> (Vec<GameEvent>, StressModel) {
    let mut model = StressModel {
        zeny: 1_000_000,
        potions: 5,
        knives: 0,
        trail: vec![],
    };
    let mut state = seed;
    let mut events = vec![];
    for _ in 0..100 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        match (state >> 33) % 4 {
            0 => {
                model.zeny -= price_buy("Red_Potion");
                model.potions += 1;
                model.trail.push(model.zeny);
                events.push(add_items_event(char_id, true, vec![item_named("Red_Potion", 1)]));
            }
            1 if model.potions >= 2 => {
                model.zeny += 7;
                model.potions -= 1;
                model.trail.push(model.zeny);
                events.push(sell_event(char_id, 0, 1, 7));
            }
            1 | 2 => {
                model.knives += 1;
                events.push(add_items_event(char_id, false, vec![item_named("Knife", 1)]));
            }
            _ => {
                model.zeny -= 2 * price_buy("Red_Potion");
                model.potions += 2;
                model.trail.push(model.zeny);
                events.push(add_items_event(char_id, true, vec![item_named("Red_Potion", 2)]));
            }
        }
    }
    (events, model)
}

#[test]
fn s6_stress_inventory_ops_consistent() {
    // Given 20 characters, each with a potion stack, and a database taking 0 to 5
    // ms per transaction
    let started = Instant::now();
    let char_ids: Vec<u32> = (0..20).map(|index| CHAR_A + index).collect();
    let mut env = Env::new();
    env.discard_notifications_in_background();
    let mut per_thread: Vec<Vec<GameEvent>> = vec![vec![]; 8];
    let mut models = HashMap::new();
    for (index, char_id) in char_ids.iter().enumerate() {
        env.add_character(*char_id, 1_000_000);
        env.give(*char_id, "Red_Potion", 5);
        env.repository.slow_down(*char_id, (index % 6) as u64);
        let (events, model) = stress_events(*char_id, 7919 * (index as u64 + 1));
        per_thread[index % 8].extend(events);
        models.insert(*char_id, model);
    }
    // When 8 threads post 2000 operations while the world loop runs
    let producers: Vec<JoinHandle<()>> = per_thread
        .into_iter()
        .map(|events| {
            let server = env.server.clone();
            thread::spawn(move || {
                for event in events {
                    server.add_to_next_tick(event);
                    thread::yield_now();
                }
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(18);
    loop {
        env.tick();
        thread::sleep(Duration::from_millis(1));
        let producing = producers.iter().any(|producer| !producer.is_finished());
        if !producing && char_ids.iter().all(|char_id| !env.is_gated(*char_id)) {
            env.settle();
            if char_ids.iter().all(|char_id| !env.is_gated(*char_id)) {
                break;
            }
        }
        assert!(Instant::now() < deadline, "operations did not drain in time");
    }
    for producer in producers {
        producer.join().unwrap();
    }
    // Then every character ended with the zeny and items its own ordered operations
    // produce, and the database saw the same zeny trail
    let trail = env.repository.zeny_trail.lock().unwrap().clone();
    for char_id in &char_ids {
        let model = &models[char_id];
        assert_eq!(env.zeny(*char_id), model.zeny, "zeny of {char_id}");
        let bag = env.bag(*char_id);
        let potions: i16 = bag
            .iter()
            .filter(|item| item.item_id == item_named("Red_Potion", 1).item_id)
            .map(|item| item.amount)
            .sum();
        let knives = bag.iter().filter(|item| item.item_id == item_named("Knife", 1).item_id).count();
        assert_eq!(potions, model.potions, "potions of {char_id}");
        assert_eq!(knives, model.knives, "knives of {char_id}");
        assert!(bag.iter().all(|item| item.id > 0), "row ids of {char_id}");
        let db_trail: Vec<u32> = trail.iter().filter(|(id, _)| id == char_id).map(|(_, zeny)| *zeny).collect();
        assert_eq!(db_trail, model.trail, "zeny trail of {char_id}");
        assert_eq!(
            env.repository.db_zeny.lock().unwrap().get(char_id).copied().unwrap_or(model.zeny),
            model.zeny
        );
        assert!(!env.is_gated(*char_id));
    }
    assert!(started.elapsed() < Duration::from_secs(20), "took {:?}", started.elapsed());
}
