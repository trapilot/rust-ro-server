#![allow(dead_code)]
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use tokio::runtime::Runtime;

use crate::server::Server;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::inventory_tx::{InsertedInventoryRow, InventoryTx, InventoryTxDone, InventoryTxOutcome};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::script::skill::ScriptSkillService;
use crate::server::service::battle_service::{BattleResultMode, BattleService};
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::item_service::ItemService;
use crate::server::service::script_service::ScriptService;
use crate::server::service::server_service::ServerService;
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::tests::common;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{ServerBuilder, TestContext, create_mpsc, test_script_vm};

pub(crate) struct ServerServiceTestContext {
    test_context: TestContext,
    client_notification_sender: SyncSender<Notification>,
    pub(crate) server_task_queue: Arc<TasksQueue<GameEvent>>,
    movement_task_queue: Arc<TasksQueue<GameEvent>>,
    status_service: &'static StatusService,
    pub(crate) server: Server,
    runtime: Arc<Runtime>,
}

impl ServerServiceTestContext {
    pub fn runtime(&self) -> &Runtime {
        self.runtime.as_ref()
    }

    fn complete_added_items(&self, character: &mut Character) {
        let mut next_row_id = 10_000;
        let events = self.test_context.received_persistence_events();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !events
            .lock()
            .unwrap()
            .iter()
            .any(|event| matches!(event, PersistenceEvent::InventoryTx(_)))
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let txs: Vec<InventoryTx> = events
            .lock()
            .unwrap()
            .drain(..)
            .filter_map(|event| match event {
                PersistenceEvent::InventoryTx(tx) => Some(tx),
                _ => None,
            })
            .collect();
        for tx in txs {
            let rows = match &tx {
                InventoryTx::Add { items, .. } => items
                    .iter()
                    .map(|item| {
                        next_row_id += 1;
                        InsertedInventoryRow {
                            id: next_row_id,
                            item_id: item.item_id,
                            unique_id: item.unique_id,
                        }
                    })
                    .collect(),
                _ => vec![],
            };
            self.server.inventory_service().on_tx_done(
                InventoryTxDone {
                    tx,
                    result: Ok(InventoryTxOutcome::Added(rows)),
                },
                character,
                None,
            );
        }
    }
}

pub(crate) fn before_each() -> ServerServiceTestContext {
    before_each_with_latch(0)
}

fn before_each_with_latch(latch_size: usize) -> ServerServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let server_task_queue = Arc::new(TasksQueue::new());
    let movement_task_queue = Arc::new(TasksQueue::new());
    let count_down_latch = CountDownLatch::new(latch_size);
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    let repository = Arc::new(MockedRepository);
    let server_service = ServerService::new(
        client_notification_sender.clone(),
        GlobalConfigService::instance(),
        server_task_queue.clone(),
        movement_task_queue.clone(),
        test_script_vm(),
        InventoryService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            GlobalConfigService::instance(),
            server_task_queue.clone(),
        ),
        BattleService::new(
            client_notification_sender.clone(),
            StatusService::instance(),
            GlobalConfigService::instance(),
            BattleResultMode::Normal,
        ),
        SkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            BattleService::new(
                client_notification_sender.clone(),
                StatusService::instance(),
                GlobalConfigService::instance(),
                BattleResultMode::Normal,
            ),
            StatusService::instance(),
            GlobalConfigService::instance(),
        )
        .force_no_delay(),
        StatusService::instance(),
        ScriptService::new(
            client_notification_sender.clone(),
            GlobalConfigService::instance(),
            repository.clone(),
            server_task_queue.clone(),
            test_script_vm(),
        ),
        CharacterService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            GlobalConfigService::instance(),
            SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance()),
            StatusService::instance(),
            server_task_queue.clone(),
        ),
        SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance()),
        ItemService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            test_script_vm(),
            GlobalConfigService::instance(),
        ),
        ScriptSkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            GlobalConfigService::instance(),
        ),
    );

    let runtime = Arc::new(Runtime::new().unwrap());
    let server = ServerBuilder::new(GlobalConfigService::instance().config(), server_service, runtime.clone())
        .tasks_queue(server_task_queue.clone())
        .build();
    ServerServiceTestContext {
        client_notification_sender: client_notification_sender.clone(),
        test_context: TestContext::new(
            client_notification_sender.clone(),
            client_notification_receiver,
            persistence_event_sender.clone(),
            persistence_event_receiver,
            count_down_latch,
        ),
        server_task_queue: server_task_queue.clone(),
        movement_task_queue: movement_task_queue.clone(),
        status_service: StatusService::instance(),
        runtime,
        server,
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::{mem, thread};

    use models::enums::bonus::BonusType;
    use models::enums::skill_enums::SkillEnum;
    use models::item::DroppedItem;
    use models::status::KnownSkill;
    use models::status_bonus::{StatusBonus, StatusBonuses};
    use movement::position::Position;
    use packets::packets::{PacketZcMsgStateChange, PacketZcMsgStateChangeNoTimer};

    use crate::server::Server;
    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::game_event::{
        CharacterChangeMap, CharacterRemoveFromMap, CharacterUseSkill, CharacterWarp, GameEvent,
    };
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::map_instance::{MapInstance, MapInstanceKey};
    use crate::server::model::map_item::ToMapItem;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::server::state::character::Character;
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, assert_vecs_equal, has_sent_notification, task_queue_contains_event_at_tick,
    };
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::map_instance_helper::create_empty_map_instance;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::common::server_helper::create_empty_server_state;
    use crate::tests::common::sync_helper::LATCH_TIMEOUT;
    use crate::tests::server_service_test::{ServerServiceTestContext, before_each};
    use crate::util::tick::get_tick;
    use crate::{assert_sent_packet_in_current_packetver, assert_vec_equals};

    #[test]
    fn character_pickup_item_should_add_item_to_character_inventory_when_item_in_fov() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let map_item_id = 1000;
        let item = DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0).unwrap();
        assert_eq!(item_from_inventory.item_id, 501);
        assert_eq!(item_from_inventory.amount, 2);
    }

    #[test]
    fn character_pickup_item_should_add_item_to_character_inventory_and_keep_is_identified_status_from_item_drop() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let red_potion_map_item_id = 1000;
        let clover_map_item_id = 1001;
        let knife_map_item_id = 1002;
        let red_potion = DroppedItem {
            map_item_id: red_potion_map_item_id,
            item_id: GlobalConfigService::instance().get_item_id_from_name("Red_Potion") as i32,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        let clover = DroppedItem {
            map_item_id: clover_map_item_id,
            item_id: GlobalConfigService::instance().get_item_id_from_name("Clover") as i32,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        let knife = DroppedItem {
            map_item_id: knife_map_item_id,
            item_id: GlobalConfigService::instance().get_item_id_from_name("Knife") as i32,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 1,
            is_identified: false,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(red_potion.to_map_item());
        map_instance.state_mut().insert_dropped_item(red_potion);
        character_state.map_view.insert(clover.to_map_item());
        map_instance.state_mut().insert_dropped_item(clover);
        character_state.map_view.insert(knife.to_map_item());
        map_instance.state_mut().insert_dropped_item(knife);
        map_instance.publish_view();
        // When
        context.server.server_service().character_pickup_item(
            &mut server_state,
            &mut character_state,
            red_potion_map_item_id,
            &map_instance,
        );
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, clover_map_item_id, &map_instance);
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, knife_map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0).unwrap();
        assert_eq!(
            item_from_inventory.item_id,
            GlobalConfigService::instance().get_item_id_from_name("Red_Potion") as i32
        );
        assert!(item_from_inventory.is_identified);
        let item_from_inventory = character_state.get_item_from_inventory(1).unwrap();
        assert_eq!(
            item_from_inventory.item_id,
            GlobalConfigService::instance().get_item_id_from_name("Clover") as i32
        );
        assert!(item_from_inventory.is_identified);
        let item_from_inventory = character_state.get_item_from_inventory(2).unwrap();
        assert_eq!(
            item_from_inventory.item_id,
            GlobalConfigService::instance().get_item_id_from_name("Knife") as i32
        );
        assert!(!item_from_inventory.is_identified);
    }

    #[test]
    fn character_pickup_item_should_prevent_pickup_when_item_not_in_fov() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let map_item_id = 1000;
        map_instance.state_mut().insert_dropped_item(DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        });
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_none());
    }

    #[test]
    fn character_pickup_item_should_prevent_pickup_when_item_is_still_locked_by_another_player() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let map_item_id = 1000;
        let item = DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: Some(15001),
            dropped_at: get_tick() - 10,
            amount: 2,
            is_identified: true,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_none());
    }

    #[test]
    fn character_pickup_item_should_pickup_when_item_is_no_longer_locked_by_another_player() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let map_item_id = 1000;
        let item = DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: Some(15001),
            dropped_at: get_tick()
                - 10
                - (GlobalConfigService::instance()
                    .config()
                    .game
                    .mob_dropped_item_locked_to_owner_duration_in_secs as u128
                    * 1000),
            amount: 2,
            is_identified: true,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_some());
    }

    #[test]
    fn character_pickup_item_should_remove_map_item_from_map_instance() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), task_queue.clone());
        let map_item_id = 1000;
        let item = DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        assert!(map_instance.state().get_map_item(map_item_id).is_some());
        assert!(map_instance.state().get_dropped_item(map_item_id).is_some());
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_some());
        task_queue_contains_event_at_tick::<MapEvent>(task_queue, MapEvent::RemoveDroppedItemFromMap(map_item_id), 0);
    }

    #[test]
    fn character_pickup_item_should_be_at_most_called_once() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), Arc::new(TasksQueue::new()));
        let map_item_id = 1000;
        let item = DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        // Add dropped item in character fov
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0).unwrap();
        assert_eq!(item_from_inventory.item_id, 501);
        assert_eq!(item_from_inventory.amount, 2);
    }

    fn dropped_red_potions(map_item_id: u32) -> DroppedItem {
        DroppedItem {
            map_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        }
    }

    // PL-52 S8
    #[test]
    fn character_pickup_item_should_pickup_the_item_published_in_the_view() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), task_queue.clone());
        let item = dropped_red_potions(1000);
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        // Gone from the state only: pickup has to rely on the view alone.
        map_instance.state_mut().remove_dropped_item(item.map_item_id);
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, item.map_item_id, &map_instance);
        context.complete_added_items(&mut character_state);
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0).unwrap();
        assert_eq!((item_from_inventory.item_id, item_from_inventory.amount), (501, 2));
        assert!(server_state.contains_locked_map_item(item.map_item_id));
        task_queue_contains_event_at_tick::<MapEvent>(task_queue, MapEvent::RemoveDroppedItemFromMap(item.map_item_id), 0);
    }

    // PL-52 S9
    #[test]
    fn character_pickup_item_should_ignore_an_item_not_published_yet() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), task_queue.clone());
        let item = dropped_red_potions(1000);
        character_state.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut character_state, item.map_item_id, &map_instance);
        // Then
        assert!(character_state.get_item_from_inventory(0).is_none());
        assert!(!server_state.contains_locked_map_item(item.map_item_id));
        assert!(task_queue.is_empty());
    }

    // PL-52 S7
    #[test]
    fn character_pickup_item_should_not_duplicate_an_item_already_removed_from_the_map() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut first_character = create_character();
        let mut second_character = create_character();
        second_character.char_id += 1;
        let map_task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), map_task_queue.clone());
        let item = dropped_red_potions(1000);
        first_character.map_view.insert(item.to_map_item());
        second_character.map_view.insert(item.to_map_item());
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut first_character, item.map_item_id, &map_instance);
        context.complete_added_items(&mut first_character);
        assert!(first_character.get_item_from_inventory(0).is_some());
        let server_task_queue = Arc::new(TasksQueue::new());
        let map_instance_service = MapInstanceService::new(
            context.client_notification_sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(context.client_notification_sender.clone(), GlobalConfigService::instance()),
            server_task_queue.clone(),
        );
        // The map loop removes the item, then the game loop handles its notification.
        for event in map_task_queue.pop().unwrap() {
            MapInstanceLoop::handle_event(&map_instance, &map_instance_service, event, 0);
        }
        assert_eq!(
            server_task_queue.pop(),
            Some(vec![GameEvent::MapNotifyItemRemoved(item.map_item_id)])
        );
        server_state.remove_locked_map_item(item.map_item_id);
        // When
        context
            .server
            .server_service()
            .character_pickup_item(&mut server_state, &mut second_character, item.map_item_id, &map_instance);
        // Then
        assert!(second_character.get_item_from_inventory(0).is_none());
        assert!(!server_state.contains_locked_map_item(item.map_item_id));
        assert!(map_task_queue.is_empty());
    }

    #[test]
    fn character_use_support_skill_should_apply_bonuses_and_send_add_bonuses_packet() {
        // Given
        let mut context = before_each();
        let character = create_character();
        let char_id = character.char_id;
        context.server.state_mut().insert_character(character);
        #[derive(Clone)]
        struct TestResult {
            skill: KnownSkill,
            expected_bonuses: StatusBonuses,
        }
        let scenario = vec![
            TestResult {
                skill: KnownSkill {
                    value: SkillEnum::AlBlessing,
                    level: 10,
                },
                expected_bonuses: StatusBonuses::new(vec![
                    StatusBonus::new(BonusType::Dex(10)),
                    StatusBonus::new(BonusType::Str(10)),
                    StatusBonus::new(BonusType::Int(10)),
                ]),
            },
            TestResult {
                skill: KnownSkill {
                    value: SkillEnum::AlIncagi,
                    level: 10,
                },
                expected_bonuses: StatusBonuses::new(vec![
                    StatusBonus::new(BonusType::Agi(12)),
                    StatusBonus::new(BonusType::SpeedPercentage(25)),
                ]),
            },
        ];
        // When

        let mut server_state_mut = context.server.state_mut();
        let mut tick = 0;
        for scenarii in scenario {
            context.test_context.reset_increment_latch();
            context.test_context.clear_sent_packet();
            let character = server_state_mut.characters_mut().get_mut(&char_id).unwrap();
            character.status.hp = 1000;
            character.status.base_level = 99;
            character.status.sp = 200;
            context.server.server_service().character_start_use_skill(
                context.server.state(),
                character,
                CharacterUseSkill {
                    char_id,
                    target_id: char_id,
                    skill_id: scenarii.skill.value.id(),
                    skill_level: scenarii.skill.level,
                },
                tick,
            );
            tick += 100;
            Server::game_loop_iteration(&context.server, tick);
            context.test_context.wait_for_sent_packet(
                PacketZcMsgStateChange::packet_id(GlobalConfigService::instance().packetver()),
                GlobalConfigService::instance().packetver(),
                LATCH_TIMEOUT,
            );
            assert_sent_packet_in_current_packetver!(
                context,
                NotificationExpectation::of_char(
                    character.char_id,
                    vec![SentPacket::with_count(
                        PacketZcMsgStateChange::packet_id(GlobalConfigService::instance().packetver()),
                        1
                    )]
                )
            );
        }
        // Then
        let character = mem::take(&mut server_state_mut.characters_mut().get_mut(&char_id)).unwrap();
        assert!(!character.status.temporary_bonuses.is_empty());
        assert_vec_equals!(
            character.status.temporary_bonuses.to_vec(),
            vec![
                StatusBonus::new(BonusType::Dex(110)),
                StatusBonus::new(BonusType::Str(10)),
                StatusBonus::new(BonusType::Int(10)),
                StatusBonus::new(BonusType::Agi(12)),
                StatusBonus::new(BonusType::SpeedPercentage(25))
            ]
        );

        // Then after skills duration, temporary bonuses have expired, a packet is sent
        // to client
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        Server::game_loop_iteration(&context.server, tick + 240 * 1000); // 240s is duration of inc agi and blessing

        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(
                    PacketZcMsgStateChangeNoTimer::packet_id(GlobalConfigService::instance().packetver()),
                    1
                )]
            )
        );
    }

    const CHAR_ID: u32 = 150000;
    const MOB_ID: u32 = 300123;
    const ATTACK_TICK: u128 = 100_000;

    fn insert_empty_instance(context: &ServerServiceTestContext) -> Arc<MapInstance> {
        let map_instance = Arc::new(create_empty_map_instance(
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        context
            .server
            .state_mut()
            .map_instances_mut()
            .insert("empty".to_string(), vec![map_instance.clone()]);
        map_instance
    }

    /// Not loaded from client side, so the game loop only runs the queued
    /// events.
    fn character_on_map(map_name: &str) -> Character {
        let mut character = create_character();
        character.map_instance_key = MapInstanceKey::new(map_name.to_string(), 0);
        character.loaded_from_client_side = false;
        character.x = 50;
        character.y = 50;
        character
    }

    fn publish_mob(map_instance: &MapInstance, x: u16, y: u16) {
        let mut mob = create_mob(MOB_ID, "PORING");
        mob.x = x;
        mob.y = y;
        mob.status.set_hp(33);
        map_instance.state_mut().insert_mob(mob);
        map_instance.publish_view();
    }

    fn warp_event(map_name: &str, x: u16, y: u16) -> GameEvent {
        GameEvent::CharacterWarp(CharacterWarp {
            char_id: CHAR_ID,
            map_name: map_name.to_string(),
            x,
            y,
        })
    }

    #[test]
    fn off_loop_warp_missing_character_is_ignored() {
        // Given
        let context = before_each();
        insert_empty_instance(&context);
        context.server.add_to_next_tick(warp_event("empty", 10, 12));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(context.server_task_queue.pop(), None);
    }

    #[test]
    fn off_loop_warp_unknown_map_is_ignored() {
        // Given
        let context = before_each();
        context.server.state_mut().insert_character(character_on_map("empty"));
        context.server.add_to_next_tick(warp_event("no_such_map", 10, 12));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(context.server_task_queue.pop(), None);
        assert!(context.server.state().map_instances().is_empty());
    }

    #[test]
    fn attack_view_missing_mob_clears_attack() {
        // Given
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        let mut character = character_on_map("empty");
        character.set_attack(MOB_ID, true, 0);
        // When
        context
            .server
            .server_service()
            .character_attack(context.server.state(), ATTACK_TICK, &mut character);
        // Then
        assert!(!character.is_attacking());
        assert!(map_instance.pop_task().is_none());
        assert!(context.movement_task_queue.pop().is_none());
    }

    #[test]
    fn attack_view_missing_instance_clears_attack() {
        // Given a target found in state while the attacker's map has no instance
        const OTHER_CHAR_ID: u32 = CHAR_ID + 1;
        let context = before_each();
        let mut other = character_on_map("empty");
        other.char_id = OTHER_CHAR_ID;
        context.server.state_mut().insert_character(other);
        for target_id in [OTHER_CHAR_ID, MOB_ID] {
            let mut character = character_on_map("nowhere");
            character.set_attack(target_id, true, 0);
            // When
            context
                .server
                .server_service()
                .character_attack(context.server.state(), ATTACK_TICK, &mut character);
            // Then
            assert!(!character.is_attacking(), "target {target_id}");
        }
        assert!(context.movement_task_queue.pop().is_none());
    }

    #[test]
    fn attack_view_out_of_range_moves_toward_mob() {
        // Given
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        publish_mob(&map_instance, 60, 50);
        // The state moves on without publishing.
        map_instance
            .state_mut()
            .mobs_mut()
            .get_mut(&MOB_ID)
            .unwrap()
            .update_position(61, 50);
        let mut character = character_on_map("empty");
        character.set_attack(MOB_ID, true, 0);
        // When
        context
            .server
            .server_service()
            .character_attack(context.server.state(), ATTACK_TICK, &mut character);
        // Then
        let tasks = context.movement_task_queue.pop().expect("a movement should be queued");
        assert_eq!(tasks.len(), 1);
        let GameEvent::CharacterMove(movement) = &tasks[0] else {
            panic!("expected CharacterMove, got {:?}", tasks[0]);
        };
        assert_eq!(movement.char_id, CHAR_ID);
        assert_eq!((movement.destination.x, movement.destination.y), (60, 50));
        assert!(map_instance.pop_task().is_none());
    }

    #[test]
    fn attack_view_target_status_edge_cases() {
        // Given
        const OTHER_CHAR_ID: u32 = CHAR_ID + 1;
        let context = before_each();
        insert_empty_instance(&context);
        let mut other = character_on_map("empty");
        other.char_id = OTHER_CHAR_ID;
        other.status.str = 77;
        context.server.state_mut().insert_character(other);
        let character = character_on_map("empty");
        let target_status = |character: &Character, target_id: Option<u32>| {
            context
                .server
                .server_service()
                .get_target_status(context.server.state(), character, target_id, ATTACK_TICK)
        };
        // Then
        assert!(target_status(&character, None).is_none());
        assert!(target_status(&character, Some(MOB_ID)).is_none());
        assert!(target_status(&character_on_map("nowhere"), Some(MOB_ID)).is_none());
        assert_eq!(
            target_status(&character, Some(OTHER_CHAR_ID)).map(|status| status.str()),
            Some(77)
        );
    }

    #[test]
    fn off_loop_warp_request_only_queues_event() {
        // Given
        let context = before_each();
        // When
        context.server.server_service().request_warp("prontera", 150, 150, CHAR_ID);
        // Then
        assert_eq!(context.server_task_queue.pop(), Some(vec![warp_event("prontera", 150, 150)]));
        assert_eq!(context.server_task_queue.pop(), None);
        assert!(!context.server.state().map_instances().contains_key("prontera"));
    }

    #[test]
    fn off_loop_warp_loop_arm_queues_leave_before_change_map() {
        // Given
        let context = before_each();
        insert_empty_instance(&context);
        context.server.state_mut().insert_character(character_on_map("empty"));
        context.server.add_to_next_tick(warp_event("empty", 10, 12));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(
            context.server_task_queue.pop(),
            Some(vec![
                GameEvent::CharacterClearFov(CHAR_ID),
                GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                    char_id: CHAR_ID,
                    map_name: "empty.gat".to_string(),
                    instance_id: 0,
                }),
            ])
        );
        assert_eq!(context.server_task_queue.pop(), Some(vec![]));
        assert_eq!(
            context.server_task_queue.pop(),
            Some(vec![GameEvent::CharacterChangeMap(CharacterChangeMap {
                char_id: CHAR_ID,
                new_map_name: "empty".to_string(),
                new_instance_id: 0,
                new_position: Some(Position { x: 10, y: 12, dir: 3 }),
            })])
        );
        assert_eq!(context.server_task_queue.pop(), None);
    }

    #[test]
    fn attack_view_character_attack_reads_view_once() {
        // Given
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        publish_mob(&map_instance, 51, 50);
        let mut character = character_on_map("empty");
        character.set_attack(MOB_ID, false, 0);
        let view_reads = map_instance.view_reads();
        // When
        context
            .server
            .server_service()
            .character_attack(context.server.state(), ATTACK_TICK, &mut character);
        // Then
        assert_eq!(map_instance.view_reads() - view_reads, 1);
        let tasks = map_instance.pop_task().expect("damage should be queued");
        assert!(
            matches!(tasks.as_slice(), [MapEvent::MobDamage(damage)] if damage.target_id == MOB_ID && damage.attacker_id == CHAR_ID),
            "{tasks:?}"
        );
    }

    #[test]
    fn attack_view_target_status_reads_view_once() {
        // Given
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        publish_mob(&map_instance, 51, 50);
        let character = character_on_map("empty");
        let view_reads = map_instance.view_reads();
        // When
        let status = context
            .server
            .server_service()
            .get_target_status(context.server.state(), &character, Some(MOB_ID), ATTACK_TICK);
        // Then
        assert_eq!(map_instance.view_reads() - view_reads, 1);
        assert_eq!(status.map(|status| status.hp()), Some(33));
    }

    // The warp is queued one tick after its request, so these can now run after
    // a `CharacterLeaveGame` that was already pending.
    #[test]
    fn off_loop_warp_steps_after_character_left_are_ignored() {
        // Given
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        context.server.add_to_next_tick(GameEvent::CharacterClearFov(CHAR_ID));
        context
            .server
            .add_to_next_tick(GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                char_id: CHAR_ID,
                map_name: "empty.gat".to_string(),
                instance_id: 0,
            }));
        context.server.add_to_next_tick(GameEvent::CharacterChangeMap(CharacterChangeMap {
            char_id: CHAR_ID,
            new_map_name: "empty".to_string(),
            new_instance_id: 0,
            new_position: Some(Position { x: 10, y: 12, dir: 3 }),
        }));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then only the loop's own mob FOV update reached the instance
        let map_events = map_instance.pop_task().unwrap_or_default();
        assert!(
            matches!(map_events.as_slice(), [MapEvent::UpdateMobsFov(characters)] if characters.is_empty()),
            "{map_events:?}"
        );
        assert_eq!(context.server_task_queue.pop(), None);
    }

    #[test]
    fn attack_view_stress_mob_removed_concurrently() {
        // Given a writer standing in for the map instance loop
        let context = before_each();
        let map_instance = insert_empty_instance(&context);
        let mut mob = create_mob(MOB_ID, "PORING");
        mob.x = 51;
        mob.y = 50;
        let stop = Arc::new(AtomicBool::new(false));
        let (started_sender, started) = mpsc::sync_channel(1);
        let writer = thread::spawn({
            let map_instance = map_instance.clone();
            let stop = stop.clone();
            move || {
                while !stop.load(Ordering::Relaxed) {
                    map_instance.state_mut().insert_mob(mob.clone());
                    map_instance.publish_view();
                    map_instance.state_mut().remove_mob(MOB_ID);
                    map_instance.publish_view();
                    started_sender.try_send(()).ok();
                }
            }
        });
        started.recv().unwrap();
        let mut character = character_on_map("empty");
        // When
        for attempt in 1..=20_000_u128 {
            if !character.is_attacking() {
                character.set_attack(MOB_ID, true, 0);
            }
            context
                .server
                .server_service()
                .character_attack(context.server.state(), attempt * ATTACK_TICK, &mut character);
            map_instance.pop_task();
        }
        // Then
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
    }
}
