#![allow(dead_code)]
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use tokio::runtime::Runtime;

use crate::server::Server;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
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
use crate::tests::common;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{ServerBuilder, TestContext, create_mpsc, test_script_vm};

pub(crate) struct ServerServiceTestContext {
    pub(crate) test_context: TestContext,
    pub(crate) client_notification_sender: SyncSender<Notification>,
    pub(crate) server_task_queue: Arc<TasksQueue<GameEvent>>,
    pub(crate) movement_task_queue: Arc<TasksQueue<GameEvent>>,
    pub(crate) status_service: &'static StatusService,
    pub(crate) server: Server,
    pub(crate) runtime: Arc<Runtime>,
}

impl ServerServiceTestContext {
    pub fn runtime(&self) -> &Runtime {
        self.runtime.as_ref()
    }
}

pub(crate) fn before_each() -> ServerServiceTestContext {
    before_each_with_latch(0)
}

fn before_each_with_latch(latch_size: usize) -> ServerServiceTestContext {
    before_each_with_repository(latch_size, MockedRepository::default())
}

pub(crate) fn before_each_with_repository(latch_size: usize, repository: MockedRepository) -> ServerServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let server_task_queue = Arc::new(TasksQueue::new());
    let movement_task_queue = Arc::new(TasksQueue::new());
    let count_down_latch = CountDownLatch::new(latch_size);
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    let repository = Arc::new(repository);
    let server_service = ServerService::new(
        client_notification_sender.clone(),
        GlobalConfigService::instance(),
        server_task_queue.clone(),
        movement_task_queue.clone(),
        test_script_vm(),
        InventoryService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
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
            repository.clone(),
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
        .shared_repository(repository.clone())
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
    use std::mem;
    use std::sync::Arc;
    use std::time::Duration;

    use models::enums::bonus::BonusType;
    use models::enums::cell::CellType;
    use models::enums::element::Element;
    use models::enums::item::EquipmentLocation;
    use models::enums::skill_enums::SkillEnum;
    use models::enums::weapon::WeaponType;
    use models::enums::{EnumWithMaskValueU16, EnumWithMaskValueU64};
    use models::item::DroppedItem;
    use models::item::WearWeapon;
    use models::status::{KnownSkill, StatusSnapshot};
    use models::status_bonus::{StatusBonus, StatusBonuses};
    use movement::Movement;
    use movement::path::path_search_client_side_algorithm;
    use movement::position::Position;
    use packets::packets::{Packet, PacketZcItemPickupAck, PacketZcMsgStateChange, PacketZcMsgStateChange2};

    use crate::server::Server;
    use crate::server::model::events::game_event::{
        CharacterChangeMap, CharacterMovement, CharacterRemoveFromMap, CharacterUseSkill, ChasePurpose, GameEvent, MovementKind,
    };
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::map::Map;
    use crate::server::model::map_instance::MapInstance;
    use crate::server::model::map_item::{ToMapItem, ToMapItemSnapshot};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::server::state::character::{Character, CharacterAction};
    use crate::server::state::server::ServerState;
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, assert_vecs_equal, has_sent_notification, task_queue_contains_event_at_tick,
    };
    use crate::tests::common::character_helper::{
        add_item_in_inventory, add_items_in_inventory, create_character, create_character_at, equip_item_from_name,
    };
    use crate::tests::common::db_job_helper::pickup_item_now;
    use crate::tests::common::map_instance_helper::{
        create_empty_map_instance, create_named_map_instance, create_named_map_instance_with_cells,
    };
    use crate::tests::common::mob_helper::create_mob_at_position;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::common::server_helper::create_empty_server_state;
    use crate::tests::server_service_test::{ServerServiceTestContext, before_each, before_each_with_repository};
    use crate::util::tick::get_tick;
    use crate::{assert_sent_packet_in_current_packetver, assert_vec_equals, status_snapshot};

    #[test]
    fn character_pickup_item_should_add_item_to_character_inventory_when_item_in_fov() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character_at(50, 50);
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
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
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
        let mut character_state = create_character_at(50, 50);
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
        map_instance.publish_view();
        character_state.map_view.insert(clover.to_map_item());
        map_instance.state_mut().insert_dropped_item(clover);
        map_instance.publish_view();
        character_state.map_view.insert(knife.to_map_item());
        map_instance.state_mut().insert_dropped_item(knife);
        map_instance.publish_view();
        // When
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            red_potion_map_item_id,
            &map_instance,
        );
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            clover_map_item_id,
            &map_instance,
        );
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            knife_map_item_id,
            &map_instance,
        );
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
        let mut character_state = create_character_at(50, 50);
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
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_none());
    }

    #[test]
    fn character_pickup_item_should_prevent_pickup_when_item_is_still_locked_by_another_player() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character_at(50, 50);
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
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_none());
    }

    #[test]
    fn character_pickup_item_should_pickup_when_item_is_no_longer_locked_by_another_player() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character_at(50, 50);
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
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0);
        assert!(item_from_inventory.is_some());
    }

    #[test]
    fn character_pickup_item_should_remove_map_item_from_map_instance() {
        // Given
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let mut character_state = create_character_at(50, 50);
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
        map_instance.publish_view();
        assert!(map_instance.state().get_map_item(map_item_id).is_some());
        assert!(map_instance.state().get_dropped_item(map_item_id).is_some());
        // When
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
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
        let mut character_state = create_character_at(50, 50);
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
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
        pickup_item_now(
            &context.server,
            &mut server_state,
            &mut character_state,
            map_item_id,
            &map_instance,
        );
        // Then
        let item_from_inventory = character_state.get_item_from_inventory(0).unwrap();
        assert_eq!(item_from_inventory.item_id, 501);
        assert_eq!(item_from_inventory.amount, 2);
    }

    const PICKUP_X: u16 = 50;
    const PICKUP_Y: u16 = 50;
    const DROPPED_ITEM_ID: u32 = 1000;

    fn dropped_item(map_item_id: u32, item_name: &str, amount: u16) -> DroppedItem {
        DroppedItem {
            map_item_id,
            item_id: GlobalConfigService::instance().get_item_id_from_name(item_name) as i32,
            location: Position {
                x: PICKUP_X,
                y: PICKUP_Y,
                dir: 0,
            },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount,
            is_identified: true,
        }
    }

    fn drop_in_fov_and_publish(map_instance: &MapInstance, characters: &mut [&mut Character], item: DroppedItem) {
        for character in characters.iter_mut() {
            character.map_view.insert(item.to_map_item());
        }
        map_instance.state_mut().insert_dropped_item(item);
        map_instance.publish_view();
    }

    fn pickup_ack_results(context: &ServerServiceTestContext) -> Vec<u8> {
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        context
            .test_context
            .get_sent_packet(vec![PacketZcItemPickupAck::PACKET_ID])
            .iter()
            .map(|packet| cast!(packet, PacketZcItemPickupAck).result)
            .collect()
    }

    fn fill_inventory_with_free_slots(character: &mut Character, slots: usize) {
        for _ in 0..slots {
            add_item_in_inventory(character, "Muramasa_C");
        }
    }

    struct PickupFixture {
        context: ServerServiceTestContext,
        server_state: ServerState,
        character: Character,
        map_instance: MapInstance,
        map_task_queue: Arc<TasksQueue<MapEvent>>,
    }

    fn pickup_fixture(context: ServerServiceTestContext, item_name: &str, amount: u16) -> PickupFixture {
        let map_task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), map_task_queue.clone());
        let mut character = create_character_at(PICKUP_X, PICKUP_Y);
        drop_in_fov_and_publish(
            &map_instance,
            &mut [&mut character],
            dropped_item(DROPPED_ITEM_ID, item_name, amount),
        );
        PickupFixture {
            context,
            server_state: create_empty_server_state(),
            character,
            map_instance,
            map_task_queue,
        }
    }

    impl PickupFixture {
        fn pickup(&mut self) {
            pickup_item_now(
                &self.context.server,
                &mut self.server_state,
                &mut self.character,
                DROPPED_ITEM_ID,
                &self.map_instance,
            );
        }

        fn assert_item_left_on_ground(&self) {
            assert!(self.map_task_queue.is_empty(), "no RemoveDroppedItemFromMap expected");
            assert!(!self.server_state.contains_locked_map_item(DROPPED_ITEM_ID));
        }
    }

    #[test]
    fn character_pickup_item_should_reject_item_out_of_range() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Red_Potion", 2);
        fixture.character.x = PICKUP_X + 5;
        // When
        fixture.pickup();
        // Then
        assert!(fixture.character.get_item_from_inventory(0).is_none());
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_pickup_item_within_range() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Red_Potion", 2);
        fixture.character.x = PICKUP_X + 2;
        fixture.character.y = PICKUP_Y - 2;
        // When
        fixture.pickup();
        // Then
        assert_eq!(fixture.character.get_item_from_inventory(0).unwrap().amount, 2);
        assert!(!fixture.map_task_queue.is_empty());
    }

    #[test]
    fn character_pickup_item_should_ignore_item_just_beyond_range() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Red_Potion", 2);
        fixture.character.x = PICKUP_X + 3;
        // When
        fixture.pickup();
        // Then
        assert!(fixture.character.get_item_from_inventory(0).is_none());
        assert!(pickup_ack_results(&fixture.context).is_empty());
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_reject_when_overweight() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Red_Potion", 2);
        let jellopy_weight = GlobalConfigService::instance().get_item_by_name("Jellopy").weight as u32;
        let capacity = (fixture.context.server.character_service().max_weight(&fixture.character) as f32 * 0.9) as u32;
        add_items_in_inventory(&mut fixture.character, "Jellopy", (capacity / jellopy_weight) as i16 - 1);
        let potion_weight = GlobalConfigService::instance().get_item_by_name("Red_Potion").weight as u32;
        assert!(
            !fixture
                .context
                .server
                .character_service()
                .can_carry_weight(&fixture.character, potion_weight * 2)
        );
        let slots_used = fixture.character.inventory.iter().flatten().count();
        // When
        fixture.pickup();
        // Then
        assert_eq!(fixture.character.inventory.iter().flatten().count(), slots_used);
        assert_eq!(pickup_ack_results(&fixture.context), vec![2]);
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_reject_when_inventory_full() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Dark_Ashes", 2);
        fill_inventory_with_free_slots(&mut fixture.character, 100);
        // When
        fixture.pickup();
        // Then
        assert_eq!(fixture.character.inventory.iter().flatten().count(), 100);
        assert_eq!(pickup_ack_results(&fixture.context), vec![4]);
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_stack_on_existing_item_when_inventory_full() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Dark_Ashes", 2);
        fill_inventory_with_free_slots(&mut fixture.character, 99);
        let potion_index = add_items_in_inventory(&mut fixture.character, "Dark_Ashes", 5);
        // When
        fixture.pickup();
        // Then
        assert_eq!(fixture.character.get_item_from_inventory(potion_index).unwrap().amount, 7);
        assert!(!fixture.map_task_queue.is_empty());
    }

    #[test]
    fn character_pickup_item_should_reject_stack_over_limit() {
        // Given
        let mut fixture = pickup_fixture(before_each(), "Dark_Ashes", 10);
        let potion_index = add_items_in_inventory(&mut fixture.character, "Dark_Ashes", 29995);
        // When
        fixture.pickup();
        // Then
        assert_eq!(fixture.character.get_item_from_inventory(potion_index).unwrap().amount, 29995);
        assert_eq!(pickup_ack_results(&fixture.context), vec![5]);
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_keep_item_on_ground_when_database_fails() {
        // Given
        let context = before_each_with_repository(
            0,
            MockedRepository {
                fail_inventory_add: true,
                ..Default::default()
            },
        );
        let mut fixture = pickup_fixture(context, "Red_Potion", 2);
        // When
        fixture.pickup();
        // Then
        assert!(fixture.character.get_item_from_inventory(0).is_none());
        assert_eq!(pickup_ack_results(&fixture.context), vec![1]);
        fixture.assert_item_left_on_ground();
    }

    #[test]
    fn character_pickup_item_should_not_double_pickup_before_view_publish() {
        // Given
        let context = before_each();
        let map_task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.client_notification_sender.clone(), map_task_queue.clone());
        let mob_service = MobService::new(context.client_notification_sender.clone(), GlobalConfigService::instance());
        let map_instance_service = MapInstanceService::new(
            context.client_notification_sender.clone(),
            GlobalConfigService::instance(),
            mob_service,
            context.server_task_queue.clone(),
        );
        let mut server_state = create_empty_server_state();
        let mut character_a = create_character_at(PICKUP_X, PICKUP_Y);
        let mut character_b = create_character_at(PICKUP_X, PICKUP_Y);
        drop_in_fov_and_publish(
            &map_instance,
            &mut [&mut character_a, &mut character_b],
            dropped_item(DROPPED_ITEM_ID, "Red_Potion", 2),
        );
        let pickup = |server_state: &mut ServerState, character: &mut Character| {
            pickup_item_now(&context.server, server_state, character, DROPPED_ITEM_ID, &map_instance);
        };
        // When
        pickup(&mut server_state, &mut character_a);
        map_instance_service.remove_dropped_item_from_map(map_instance.state_mut().as_mut(), DROPPED_ITEM_ID);
        while let Some(events) = context.server_task_queue.pop() {
            for event in events {
                if let GameEvent::MapNotifyItemRemoved(map_item_id) = event {
                    server_state.remove_locked_map_item(map_item_id);
                }
            }
        }
        pickup(&mut server_state, &mut character_b);
        // Then
        assert_eq!(character_a.get_item_from_inventory(0).unwrap().amount, 2);
        assert!(character_b.get_item_from_inventory(0).is_none());
    }

    #[test]
    fn character_use_support_skill_should_apply_bonuses_and_send_add_bonuses_packet() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let char_id = character.char_id;
        context
            .server
            .state_mut()
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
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
            character.status.sp = 1000;
            character.status.known_skills.push(scenarii.skill);
            let source_status = status_snapshot!(context, character);
            let target_status = status_snapshot!(context, character);
            context.server.server_service().character_start_use_skill(
                context.server.state(),
                character,
                CharacterUseSkill {
                    char_id,
                    target_id: char_id,
                    skill_id: scenarii.skill.value.id(),
                    skill_level: scenarii.skill.level,
                    requested_at: tick,
                },
                tick,
            );
            tick += 100;
            Server::game_loop_iteration(&context.server, tick);
            context
                .test_context
                .increment_latch()
                .wait_expected_count_with_timeout(4, Duration::from_millis(400));
            assert_sent_packet_in_current_packetver!(
                context,
                NotificationExpectation::of_char(
                    character.char_id,
                    vec![SentPacket::with_count(PacketZcMsgStateChange2::PACKET_ID, 1)]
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
                vec![SentPacket::with_count(PacketZcMsgStateChange::PACKET_ID, 1)]
            )
        );
    }

    const CASTER_ID: u32 = 150_000;
    const TARGET_ID: u32 = 150_001;

    fn insert_character_with_id(context: &ServerServiceTestContext, char_id: u32, x: u16, y: u16) {
        let mut character = create_character_at(x, y);
        character.char_id = char_id;
        character.account_id = char_id + 1_000_000;
        context
            .server
            .state_mut()
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
    }

    fn insert_mob_next_to_caster(context: &ServerServiceTestContext) {
        let instance = create_named_map_instance(
            "Prontera",
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        instance.state_mut().insert_mob(create_mob_at_position(MOB_ID, "PORING", 157, 179));
        instance.publish_view();
        context
            .server
            .state_mut()
            .map_instances_mut()
            .entry("Prontera".to_string())
            .or_default()
            .push(Arc::new(instance));
    }

    fn cast_support_skill(context: &ServerServiceTestContext, caster_id: u32, target_id: u32, skill: SkillEnum, level: u8) {
        let mut server_state = context.server.state_mut();
        let caster = server_state.characters_mut().get_mut(&caster_id).unwrap();
        caster.status.hp = 1000;
        caster.status.sp = 1000;
        caster.status.known_skills.push(KnownSkill { value: skill, level });
        context.server.server_service().character_start_use_skill(
            context.server.state(),
            caster,
            CharacterUseSkill {
                char_id: caster_id,
                target_id,
                skill_id: skill.id(),
                skill_level: level,
                requested_at: 0,
            },
            0,
        );
    }

    fn snapshot_of(context: &ServerServiceTestContext, char_id: u32) -> StatusSnapshot {
        let server_state = context.server.state();
        context
            .status_service
            .to_snapshot(&server_state.characters().get(&char_id).unwrap().status)
    }

    fn temporary_bonus_count(context: &ServerServiceTestContext, char_id: u32) -> usize {
        let server_state = context.server.state();
        server_state
            .characters()
            .get(&char_id)
            .unwrap()
            .status
            .temporary_bonuses
            .iter()
            .count()
    }

    #[test]
    fn test_improve_concentration_buffs_caster_agi_and_dex() {
        // Given
        let context = before_each();
        insert_character_with_id(&context, CASTER_ID, 156, 179);
        let baseline = snapshot_of(&context, CASTER_ID);
        // When
        cast_support_skill(&context, CASTER_ID, CASTER_ID, SkillEnum::AcConcentration, 10);
        // Then
        let buffed = snapshot_of(&context, CASTER_ID);
        assert_eq!(buffed.bonus_agi(), baseline.bonus_agi() + 12);
        assert_eq!(buffed.bonus_dex(), baseline.bonus_dex() + 12);
        assert!(drain(&context.server_task_queue).contains(&GameEvent::CharacterUpdateClientSideStats(CASTER_ID)));
    }

    #[test]
    fn test_decrease_agi_never_debuffs_caster() {
        // Given
        let context = before_each();
        insert_character_with_id(&context, CASTER_ID, 156, 179);
        insert_mob_next_to_caster(&context);
        let baseline = snapshot_of(&context, CASTER_ID);
        // When
        cast_support_skill(&context, CASTER_ID, MOB_ID, SkillEnum::AlDecagi, 10);
        // Then
        assert_eq!(temporary_bonus_count(&context, CASTER_ID), 0);
        assert_eq!(snapshot_of(&context, CASTER_ID).bonus_agi(), baseline.bonus_agi());
    }

    #[test]
    fn test_party_buff_applies_only_self_bonuses_to_caster() {
        // Given
        let context = before_each();
        insert_character_with_id(&context, CASTER_ID, 156, 179);
        equip_item_from_name(
            context.server.state_mut().characters_mut().get_mut(&CASTER_ID).unwrap(),
            "Knife",
        );
        let skill = skills::skill_enums::to_object(SkillEnum::BsOverthrust, 5).unwrap();
        let expected = skill.as_supportive_skill().unwrap().bonuses_to_self(0).to_vec();
        assert!(!expected.is_empty());
        // When
        cast_support_skill(&context, CASTER_ID, CASTER_ID, SkillEnum::BsOverthrust, 5);
        // Then
        let server_state = context.server.state();
        let applied = server_state.characters().get(&CASTER_ID).unwrap().status.temporary_bonuses.to_vec();
        assert_eq!(format!("{applied:?}"), format!("{expected:?}"));
    }

    #[test]
    fn test_increase_agi_on_other_player_buffs_target_not_caster() {
        // Given
        let context = before_each();
        insert_character_with_id(&context, CASTER_ID, 156, 179);
        insert_character_with_id(&context, TARGET_ID, 157, 179);
        let caster_baseline = snapshot_of(&context, CASTER_ID);
        let target_baseline = snapshot_of(&context, TARGET_ID);
        // When
        cast_support_skill(&context, CASTER_ID, TARGET_ID, SkillEnum::AlIncagi, 10);
        Server::game_loop_iteration(&context.server, 40);
        Server::game_loop_iteration(&context.server, 80);
        // Then
        let target = snapshot_of(&context, TARGET_ID);
        assert_eq!(target.bonus_agi(), target_baseline.bonus_agi() + 12);
        assert_ne!(target.speed(), target_baseline.speed());
        let caster = snapshot_of(&context, CASTER_ID);
        assert_eq!(caster.bonus_agi(), caster_baseline.bonus_agi());
        assert_eq!(caster.speed(), caster_baseline.speed());
        assert_eq!(temporary_bonus_count(&context, CASTER_ID), 0);
    }

    #[test]
    fn test_friend_buff_on_mob_applies_nothing() {
        // Given
        let context = before_each();
        insert_character_with_id(&context, CASTER_ID, 156, 179);
        insert_mob_next_to_caster(&context);
        // When
        cast_support_skill(&context, CASTER_ID, MOB_ID, SkillEnum::AlIncagi, 10);
        // Then
        assert_eq!(temporary_bonus_count(&context, CASTER_ID), 0);
        let events = drain(&context.server_task_queue);
        assert!(
            !events.iter().any(|event| matches!(
                event,
                GameEvent::CharacterApplyTemporaryBonuses(_) | GameEvent::CharacterUpdateClientSideStats(_)
            )),
            "unexpected events {events:?}"
        );
    }

    fn drain(queue: &TasksQueue<GameEvent>) -> Vec<GameEvent> {
        let queue = queue.duplicate();
        let mut events = vec![];
        while let Some(tick_events) = queue.pop() {
            events.extend(tick_events);
        }
        events
    }

    fn state_with_char_and_map(context: &ServerServiceTestContext, map_name: &str) -> ServerState {
        let mut server_state = create_empty_server_state();
        server_state
            .insert_character(create_character())
            .unwrap_or_else(|_| panic!("character inserted"));
        let instance = create_named_map_instance(
            map_name,
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        server_state
            .map_instances_mut()
            .entry(map_name.to_string())
            .or_default()
            .push(Arc::new(instance));
        server_state
    }

    #[test]
    fn schedule_warp_should_enqueue_change_map_when_map_exists() {
        let context = before_each();
        let mut server_state = state_with_char_and_map(&context, "prt_fild09");

        let scheduled = context
            .server
            .server_service()
            .schedule_warp_to_walkable_cell(&mut server_state, "prt_fild09", 99, 50, 150000);

        assert!(scheduled);
        assert_eq!(
            drain(&context.server_task_queue),
            vec![
                GameEvent::CharacterClearFov(150000),
                GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                    char_id: 150000,
                    map_name: "Prontera.gat".to_string(),
                    instance_id: 0,
                }),
                GameEvent::CharacterChangeMap(CharacterChangeMap {
                    char_id: 150000,
                    new_map_name: "prt_fild09".to_string(),
                    new_instance_id: 0,
                    new_position: Some(Position { x: 99, y: 50, dir: 3 }),
                }),
            ]
        );
    }

    #[test]
    fn schedule_warp_should_ignore_unknown_map_without_panic() {
        let context = before_each();
        let mut server_state = state_with_char_and_map(&context, "prt_fild09");

        let scheduled = context
            .server
            .server_service()
            .schedule_warp_to_walkable_cell(&mut server_state, "new_1-2", 100, 9, 150000);

        assert!(!scheduled);
        assert!(drain(&context.server_task_queue).is_empty());
        assert_eq!(server_state.get_character_unsafe(150000).current_map_name(), "Prontera.gat");
    }

    #[test]
    fn schedule_warp_should_normalize_map_name_in_change_map_event() {
        let context = before_each();
        let mut server_state = state_with_char_and_map(&context, "prt_fild09");

        let scheduled =
            context
                .server
                .server_service()
                .schedule_warp_to_walkable_cell(&mut server_state, "prt_fild09.gat", 100, 50, 150000);

        assert!(scheduled);
        let change_map = drain(&context.server_task_queue)
            .into_iter()
            .find_map(|event| match event {
                GameEvent::CharacterChangeMap(change_map) => Some(change_map),
                _ => None,
            })
            .expect("a CharacterChangeMap event");
        assert_eq!(change_map.new_map_name, "prt_fild09");
    }

    #[test]
    fn create_map_instance_returns_none_when_map_cache_unreadable() {
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let ghost_map: &'static Map = Box::leak(Box::new(Map::new(
            10,
            10,
            100,
            "ghost_map".to_string(),
            "ghost_map.gat".to_string(),
            Default::default(),
            Default::default(),
            Default::default(),
        )));
        let instances_before = server_state.map_instances_count().load(std::sync::atomic::Ordering::Relaxed);

        let created = context.server.server_service().create_map_instance(&mut server_state, ghost_map, 0);

        assert!(created.is_none());
        assert!(server_state.map_instances().is_empty());
        assert_eq!(
            server_state.map_instances_count().load(std::sync::atomic::Ordering::Relaxed),
            instances_before
        );
    }

    #[test]
    fn warp_to_map_without_walkable_cell_queues_nothing() {
        let context = before_each();
        let mut server_state = create_empty_server_state();
        server_state
            .insert_character(create_character())
            .unwrap_or_else(|_| panic!("character inserted"));
        let instance = create_named_map_instance_with_cells(
            "wall_map",
            4,
            4,
            vec![0u16; 16],
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        server_state
            .map_instances_mut()
            .entry("wall_map".to_string())
            .or_default()
            .push(Arc::new(instance));

        let scheduled = context.server.server_service().schedule_warp_to_walkable_cell(
            &mut server_state,
            "wall_map",
            crate::server::model::map::RANDOM_CELL.0,
            crate::server::model::map::RANDOM_CELL.1,
            150000,
        );

        assert!(!scheduled);
        assert!(drain(&context.server_task_queue).is_empty());
        assert_eq!(server_state.get_character_unsafe(150000).current_map_name(), "Prontera.gat");
    }

    const GRID: u16 = 10;
    const ONLY_WALKABLE_CELL: (u16, u16) = (7, 3);

    fn grid_with_single_walkable_cell() -> Vec<u16> {
        let mut cells = vec![0u16; GRID as usize * GRID as usize];
        cells[ONLY_WALKABLE_CELL.0 as usize + ONLY_WALKABLE_CELL.1 as usize * GRID as usize] = CellType::Walkable.as_flag();
        cells
    }

    fn warp_destination(
        context: &ServerServiceTestContext,
        map_name: &str,
        cells: Vec<u16>,
        x_size: u16,
        y_size: u16,
        x: u16,
        y: u16,
    ) -> Position {
        let mut server_state = create_empty_server_state();
        server_state
            .insert_character(create_character())
            .unwrap_or_else(|_| panic!("character inserted"));
        let instance = create_named_map_instance_with_cells(
            map_name,
            x_size,
            y_size,
            cells,
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        server_state
            .map_instances_mut()
            .entry(map_name.to_string())
            .or_default()
            .push(Arc::new(instance));

        assert!(
            context
                .server
                .server_service()
                .schedule_warp_to_walkable_cell(&mut server_state, map_name, x, y, 150000)
        );

        drain(&context.server_task_queue)
            .into_iter()
            .find_map(|event| match event {
                GameEvent::CharacterChangeMap(change_map) => change_map.new_position,
                _ => None,
            })
            .expect("a CharacterChangeMap event with a position")
    }

    #[test]
    fn schedule_warp_should_relocate_non_walkable_target_to_nearest_walkable_cell() {
        let context = before_each();

        let destination = warp_destination(&context, "prt_fild09", grid_with_single_walkable_cell(), GRID, GRID, 1, 1);

        assert_eq!((destination.x, destination.y), ONLY_WALKABLE_CELL);
    }

    #[test]
    fn schedule_warp_should_keep_walkable_target() {
        let context = before_each();

        let destination = warp_destination(
            &context,
            "prt_fild09",
            grid_with_single_walkable_cell(),
            GRID,
            GRID,
            ONLY_WALKABLE_CELL.0,
            ONLY_WALKABLE_CELL.1,
        );

        assert_eq!((destination.x, destination.y), ONLY_WALKABLE_CELL);
    }

    #[test]
    fn schedule_warp_on_real_prt_fild03_should_leave_char_able_to_path() {
        let context = before_each();
        let map_cells = map_cache::read_mcache(std::path::Path::new("../config/maps/pre-re"), "prt_fild03").expect("prt_fild03 map cache");
        // Default save position of a new character (last_x/last_y column defaults)
        let (saved_x, saved_y) = (53, 111);
        assert!(
            !map_cells.is_walkable(saved_x, saved_y),
            "premise: the saved cell is blocked on prt_fild03"
        );

        let start = warp_destination(
            &context,
            "prt_fild03",
            map_cells.cells.clone(),
            map_cells.xs,
            map_cells.ys,
            saved_x,
            saved_y,
        );

        assert!(map_cells.is_walkable(start.x, start.y));
        let reachable_east = (1..=8u16)
            .find(|offset| (1..=*offset).all(|step| map_cells.is_walkable(start.x + step, start.y)))
            .expect("a walkable corridor east of the start cell");
        let path = path_search_client_side_algorithm(
            map_cells.xs,
            map_cells.ys,
            &map_cells.cells,
            start.x,
            start.y,
            start.x + reachable_east,
            start.y,
        );
        assert_eq!(path.len(), reachable_east as usize);
    }

    #[test]
    fn find_nearest_walkable_cell_should_return_none_when_nothing_is_walkable() {
        let cells = vec![0u16; GRID as usize * GRID as usize];

        assert_eq!(Map::find_nearest_walkable_cell(&cells, GRID, GRID, 5, 5), None);
    }

    #[test]
    fn find_nearest_walkable_cell_should_pick_the_closest_cell() {
        let mut cells = grid_with_single_walkable_cell();
        cells[9 + 9 * GRID as usize] = CellType::Walkable.as_flag();

        assert_eq!(Map::find_nearest_walkable_cell(&cells, GRID, GRID, 8, 8), Some((9, 9)));
        assert_eq!(
            Map::find_nearest_walkable_cell(&cells, GRID, GRID, 5, 5),
            Some(ONLY_WALKABLE_CELL)
        );
    }

    #[test]
    fn find_nearest_walkable_cell_should_handle_origin_outside_the_grid() {
        let cells = grid_with_single_walkable_cell();

        assert_eq!(
            Map::find_nearest_walkable_cell(&cells, GRID, GRID, u16::MAX - 1, 2),
            Some(ONLY_WALKABLE_CELL)
        );
    }

    #[test]
    fn is_walkable_cell_should_be_false_outside_the_grid() {
        let cells = grid_with_single_walkable_cell();

        assert!(Map::is_walkable_cell(
            &cells,
            GRID,
            GRID,
            ONLY_WALKABLE_CELL.0,
            ONLY_WALKABLE_CELL.1
        ));
        assert!(!Map::is_walkable_cell(&cells, GRID, GRID, 0, 0));
        assert!(!Map::is_walkable_cell(&cells, GRID, GRID, GRID, 3));
        assert!(!Map::is_walkable_cell(&cells, GRID, GRID, 3, GRID));
    }

    #[test]
    fn try_get_map_should_return_none_for_unknown_map() {
        before_each();

        let config = GlobalConfigService::instance();

        assert!(config.try_get_map("new_1-2").is_none());
        assert!(config.try_get_map("prt_fixture").is_some());
    }

    const ATTACK_MAP: &str = "Prontera";
    const MOB_ID: u32 = 90_001;

    fn state_with_mob(context: &ServerServiceTestContext, mob_x: u16, mob_y: u16, blocked_cells: &[(u16, u16)]) -> ServerState {
        let mut server_state = create_empty_server_state();
        let mut cells = vec![CellType::Walkable.as_flag(); 100 * 100 + 1];
        for (x, y) in blocked_cells {
            cells[*x as usize + *y as usize * 100] = 0;
        }
        let instance = create_named_map_instance_with_cells(
            ATTACK_MAP,
            100,
            100,
            cells,
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        instance
            .state_mut()
            .insert_mob(create_mob_at_position(MOB_ID, "PORING", mob_x, mob_y));
        instance.publish_view();
        server_state
            .map_instances_mut()
            .entry(ATTACK_MAP.to_string())
            .or_default()
            .push(Arc::new(instance));
        server_state
    }

    fn attacking_character(x: u16, y: u16, range: u8) -> Character {
        let mut character = create_character();
        character.x = x;
        character.y = y;
        if range > 1 {
            character.status.weapons.push(WearWeapon {
                item_id: 1701,
                attack: 15,
                level: 1,
                weapon_type: WeaponType::Bow,
                location: EquipmentLocation::HandRight.as_flag(),
                refine: 0,
                element: Element::Neutral,
                card0: 0,
                card1: 0,
                card2: 0,
                card3: 0,
                inventory_index: 0,
                range,
            });
        }
        character.set_attack(MOB_ID, true, 0);
        character
    }

    fn queued_character_moves(context: &ServerServiceTestContext) -> Vec<CharacterMovement> {
        drain(&context.movement_task_queue)
            .into_iter()
            .filter_map(|event| match event {
                GameEvent::CharacterMove(movement) => Some(movement),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn character_attack_should_not_chase_when_diagonal_target_in_client_range() {
        let context = before_each();
        let server_state = state_with_mob(&context, 16, 16, &[]);
        let mut character = attacking_character(10, 10, 9);

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        assert!(queued_character_moves(&context).is_empty());
    }

    #[test]
    fn character_attack_should_chase_with_attack_range_towards_target_cell() {
        let context = before_each();
        let server_state = state_with_mob(&context, 20, 10, &[]);
        let mut character = attacking_character(10, 10, 1);

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        let moves = queued_character_moves(&context);
        assert_eq!(moves.len(), 1);
        assert_eq!(
            moves[0].kind,
            MovementKind::Chase {
                target_id: MOB_ID,
                target_x: 20,
                target_y: 10,
                range: 1,
                purpose: ChasePurpose::Attack,
            }
        );
    }

    #[test]
    fn character_attack_should_not_requeue_chase_while_moving() {
        let context = before_each();
        let server_state = state_with_mob(&context, 20, 10, &[]);
        let mut character = attacking_character(10, 10, 1);
        character.movements = vec![Movement::new(11, 10, 0)];
        character.attack.as_mut().unwrap().chase_goal = Some((20, 10));

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        assert!(queued_character_moves(&context).is_empty());
    }

    #[test]
    fn attack_on_vanished_mob_clears_attack() {
        let context = before_each();
        let server_state = state_with_mob(&context, 11, 10, &[]);
        let mut character = attacking_character(10, 10, 1);
        let instance = server_state.get_map_instance(&ATTACK_MAP.to_string(), 0).unwrap();
        instance.state_mut().remove_mob(MOB_ID);
        instance.publish_view();

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        assert!(!character.is_attacking());
    }

    #[test]
    fn character_attack_should_clear_attack_when_target_gone() {
        let context = before_each();
        let server_state = state_with_mob(&context, 20, 10, &[]);
        let mut character = attacking_character(10, 10, 1);
        character.set_attack(MOB_ID + 1, true, 0);

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        assert!(!character.is_attacking());
        assert!(queued_character_moves(&context).is_empty());
    }

    #[test]
    fn character_attack_should_enqueue_chase_and_leave_unreachable_report_to_movement_loop() {
        let context = before_each();
        let walls: Vec<(u16, u16)> = (19..=21)
            .flat_map(|x| (9..=11).map(move |y| (x, y)))
            .filter(|cell| *cell != (20, 10))
            .collect();
        let server_state = state_with_mob(&context, 20, 10, &walls);
        let mut character = attacking_character(10, 10, 1);

        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        let moves = queued_character_moves(&context);
        assert_eq!(moves.len(), 1);
        assert!(matches!(
            moves[0].kind,
            MovementKind::Chase {
                purpose: ChasePurpose::Attack,
                ..
            }
        ));
    }

    #[test]
    fn request_attack_should_start_attack_when_idle() {
        let mut character = create_character();

        character.request_attack(MOB_ID, true, 0);

        assert!(character.is_attacking());
        assert_eq!(character.attack().target, MOB_ID);
        assert_eq!(character.attack().last_attack_tick, 0);
    }

    #[test]
    fn request_attack_should_switch_target_and_keep_attack_timing() {
        let mut character = create_character();
        character.set_attack(MOB_ID, true, 0);
        character.update_last_attack_tick(5000);
        character.update_last_attack_motion(400);

        character.request_attack(MOB_ID + 1, true, 0);

        let attack = character.attack();
        assert_eq!(attack.target, MOB_ID + 1);
        assert_eq!(attack.last_attack_tick, 5000);
        assert_eq!(attack.last_attack_motion, 400);
        assert!(matches!(character.action, CharacterAction::Attacking { target_id, repeat: true } if target_id == MOB_ID + 1));
    }

    #[test]
    fn request_attack_same_target_should_keep_attack_timing() {
        let mut character = create_character();
        character.set_attack(MOB_ID, true, 0);
        character.update_last_attack_tick(5000);

        character.request_attack(MOB_ID, true, 0);

        assert_eq!(character.attack().target, MOB_ID);
        assert_eq!(character.attack().last_attack_tick, 5000);
    }

    #[test]
    fn request_attack_should_not_enter_attacking_when_sitting() {
        let mut character = create_character();
        character.action = CharacterAction::Sitting;

        character.request_attack(MOB_ID, true, 0);

        assert!(!character.is_attacking());
    }

    #[test]
    fn character_attack_should_chase_new_target_after_switch() {
        let context = before_each();
        let server_state = state_with_mob(&context, 20, 10, &[]);
        let mut character = attacking_character(10, 10, 1);
        character.set_attack(MOB_ID + 1, true, 0);

        character.request_attack(MOB_ID, true, 0);
        context
            .server
            .server_service()
            .character_attack(&server_state, 1000, &mut character);

        let moves = queued_character_moves(&context);
        assert_eq!(moves.len(), 1);
        assert!(matches!(
            moves[0].kind,
            MovementKind::Chase {
                target_id: MOB_ID,
                target_x: 20,
                target_y: 10,
                ..
            }
        ));
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod request_handler_tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;
    use packets::packets::{Packet, PacketCzCancelLockOn, PacketCzRequestMove};

    use crate::server::model::connection::Connection;
    use crate::server::model::events::game_event::GameEvent;
    use crate::server::model::request::Request;
    use crate::server::model::session::Session;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::request_handler::action::action::handle_cancel_lockon;
    use crate::server::request_handler::movement::handle_char_move;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::create_mpsc;
    use crate::tests::common::map_instance_helper::create_named_map_instance_with_cells;
    use crate::tests::server_service_test::before_each;
    use crate::util::tick::get_tick;

    fn request_for<'a>(char_id: u32, packet: &'a dyn Packet) -> Request<'static, 'a> {
        let (connection, _outbound) = Connection::detached(1, SocketAddr::from(([127, 0, 0, 1], 40000)), 1);
        let (notification_sender, _) = create_mpsc();
        let mut session = Session::create_empty(2000000, 0, 0, 0);
        session.char_id = Some(char_id);
        let mut request = Request::new(
            GlobalConfigService::instance().config(),
            None,
            connection,
            packet,
            notification_sender,
        );
        request.set_session(Arc::new(session));
        request
    }

    #[test]
    fn cancel_lockon_packet_routes() {
        // Given
        let context = before_each();
        let packet = PacketCzCancelLockOn::new();
        // When
        handle_cancel_lockon(&context.server, request_for(150000, &packet));
        // Then
        assert_eq!(
            context.server_task_queue.pop(),
            Some(vec![GameEvent::CharacterCancelAttack(150000)])
        );
    }

    #[test]
    fn attack_request_move_records_tick() {
        // Given
        let context = before_each();
        let mut character = create_character();
        character.x = 10;
        character.y = 10;
        let char_id = character.char_id;
        let instance = create_named_map_instance_with_cells(
            "Prontera",
            100,
            100,
            vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        context
            .server
            .state_mut()
            .map_instances_mut()
            .entry("Prontera".to_string())
            .or_default()
            .push(Arc::new(instance));
        context
            .server
            .state_mut()
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
        let packet = PacketCzRequestMove::new();
        let before = get_tick();
        // When
        handle_char_move(&context.server, request_for(char_id, &packet));
        // Then
        let recorded = context
            .server
            .state()
            .characters()
            .get(&char_id)
            .unwrap()
            .timing
            .get_last_move_request_tick();
        assert!(recorded >= before, "recorded {recorded} < {before}");
    }
}

#[cfg(test)]
mod departed_character_tests {
    use std::sync::Arc;
    use std::thread::sleep;
    use std::time::Duration;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;
    use movement::Movable;
    use movement::position::Position;
    use packets::packets::{Packet, PacketZcNotifyMove, PacketZcNotifyPlayerMove};

    use crate::assert_sent_packet_in_current_packetver;
    use crate::server::Server;
    use crate::server::model::events::game_event::{CharacterAttack, CharacterMovement, CharacterUseSkill, GameEvent, MovementKind};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::tests::common::assert_helper::{NotificationExpectation, SentPacket, has_sent_notification};
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::map_instance_helper::create_named_map_instance_with_cells;
    use crate::tests::common::server_helper::create_empty_server_state;
    use crate::tests::server_service_test::{ServerServiceTestContext, before_each};

    const MISSING_CHAR_ID: u32 = 42;
    const START_TICK: u128 = 1_000;

    fn move_request(char_id: u32, requested_at: u128, destination: (u16, u16)) -> GameEvent {
        GameEvent::CharacterMove(CharacterMovement {
            char_id,
            requested_at,
            kind: MovementKind::Walk {
                destination: Position {
                    x: destination.0,
                    y: destination.1,
                    dir: 0,
                },
            },
        })
    }

    fn open_map(context: &ServerServiceTestContext) {
        let instance = create_named_map_instance_with_cells(
            "Prontera",
            100,
            100,
            vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        context
            .server
            .state_mut()
            .map_instances_mut()
            .entry("Prontera".to_string())
            .or_default()
            .push(Arc::new(instance));
    }

    fn character_at(x: u16, y: u16) -> crate::server::state::character::Character {
        let mut character = create_character();
        character.x = x;
        character.y = y;
        character
    }

    fn run_movement_iteration(context: &ServerServiceTestContext, tick: u128) {
        Server::movement_loop_iteration(
            &context.server,
            tick,
            &context.test_context.client_notification_sender(),
            &context.test_context.persistence_event_sender(),
        );
        sleep(Duration::from_millis(50));
    }

    #[test]
    fn movement_loop_iteration_skips_character_that_left() {
        let context = before_each();
        context
            .server
            .add_to_next_movement_tick(move_request(MISSING_CHAR_ID, START_TICK, (13, 10)));

        run_movement_iteration(&context, START_TICK);

        assert!(context.test_context.received_notification().lock().unwrap().is_empty());
    }

    #[test]
    fn requeued_move_after_leave_game_does_not_panic() {
        let context = before_each();
        open_map(&context);
        let mut character = character_at(10, 10);
        character.char_id = MISSING_CHAR_ID;
        context
            .server
            .state_mut()
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
        context
            .server
            .add_to_next_movement_tick(move_request(MISSING_CHAR_ID, START_TICK, (12, 10)));
        run_movement_iteration(&context, START_TICK);
        context
            .server
            .add_to_next_movement_tick(move_request(MISSING_CHAR_ID, START_TICK + 10, (10, 12)));
        run_movement_iteration(&context, START_TICK + 20);
        context.server.state_mut().characters_mut().remove(&MISSING_CHAR_ID);

        run_movement_iteration(&context, START_TICK + 40);

        assert!(context.server.state().characters().get(&MISSING_CHAR_ID).is_none());
    }

    #[test]
    fn game_loop_iteration_skips_events_for_missing_character() {
        let context = before_each();
        let events = vec![
            GameEvent::CharacterSit(MISSING_CHAR_ID),
            GameEvent::CharacterStand(MISSING_CHAR_ID),
            GameEvent::CharacterUpdateSpeed(MISSING_CHAR_ID, 150),
            GameEvent::CharacterUseSkill(CharacterUseSkill {
                char_id: MISSING_CHAR_ID,
                target_id: MISSING_CHAR_ID,
                skill_id: 28,
                skill_level: 1,
                requested_at: START_TICK,
            }),
            GameEvent::CharacterAttack(CharacterAttack {
                char_id: MISSING_CHAR_ID,
                target_id: 90_001,
                repeat: true,
                requested_at: START_TICK,
            }),
        ];
        for event in events {
            context.server.add_to_next_tick(event);
            Server::game_loop_iteration(&context.server, START_TICK);
        }

        assert!(context.server.state().characters().get(&MISSING_CHAR_ID).is_none());
    }

    #[test]
    fn movement_loop_iteration_keeps_step_behavior() {
        let context = before_each();
        open_map(&context);
        let character = character_at(10, 10);
        let char_id = character.char_id;
        context
            .server
            .state_mut()
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
        context
            .server
            .add_to_next_movement_tick(move_request(char_id, START_TICK, (13, 10)));

        run_movement_iteration(&context, START_TICK);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(char_id, vec![SentPacket::with_count(PacketZcNotifyPlayerMove::PACKET_ID, 1)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(10, 10, vec![SentPacket::with_count(PacketZcNotifyMove::PACKET_ID, 1)])
        );
        assert_eq!(context.server.state().characters().get(&char_id).unwrap().x(), 10);

        run_movement_iteration(&context, START_TICK + 150);

        let state = context.server.state();
        let character = state.characters().get(&char_id).unwrap();
        assert_eq!((character.x(), character.y()), (11, 10));
        assert!(character.is_moving());
    }

    #[test]
    fn character_attack_clears_attack_when_target_position_missing() {
        let context = before_each();
        let target_char_id = 150_001;
        let mut target = create_character();
        target.char_id = target_char_id;
        let mut server_state = create_empty_server_state();
        server_state
            .insert_character(target)
            .unwrap_or_else(|_| panic!("character inserted"));
        let mut attacker = create_character();
        attacker.set_attack(target_char_id, true, 0);

        context
            .server
            .server_service()
            .character_attack(&server_state, START_TICK, &mut attacker);

        assert!(!attacker.is_attacking());
    }
}

#[cfg(test)]
mod fov_game_loop_tests {
    use std::sync::Arc;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;

    use crate::server::Server;
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::map_item::{ToMapItem, ToMapItemSnapshot};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::map_instance_helper::{create_named_map_instance, create_named_map_instance_with_cells};
    use crate::tests::common::mob_helper::create_mob_at_position;
    use crate::tests::server_service_test::before_each;

    const START_TICK: u128 = 1_000;

    fn mobs_fov_events(
        instance: &crate::server::model::map_instance::MapInstance,
    ) -> Vec<Vec<crate::server::model::map_item::MapItemSnapshot>> {
        let queue = instance.task_queue().duplicate();
        let mut found = vec![];
        while let Some(events) = queue.pop() {
            for event in events {
                if let MapEvent::UpdateMobsFov(characters) = event {
                    found.push(characters);
                }
            }
        }
        found
    }

    #[test]
    fn update_mobs_fov_groups_by_instance() {
        let context = before_each();
        let instance_of = |name: &str| {
            Arc::new(create_named_map_instance(
                name,
                context.client_notification_sender.clone(),
                Arc::new(TasksQueue::new()),
            ))
        };
        let (instance_a, instance_b, instance_empty) = (instance_of("fova"), instance_of("fovb"), instance_of("fovc"));
        let mut char_a = create_character();
        char_a.char_id = 150_001;
        char_a.set_current_map("fova".to_string(), 0);
        let mut char_b = create_character();
        char_b.char_id = 150_002;
        char_b.set_current_map("fovb.gat".to_string(), 0);
        let snapshot_a = char_a.to_map_item_snapshot();
        let snapshot_b = char_b.to_map_item_snapshot();
        {
            let mut server_state = context.server.state_mut();
            for instance in [&instance_a, &instance_b, &instance_empty] {
                server_state
                    .map_instances_mut()
                    .entry(instance.name().to_string())
                    .or_default()
                    .push(instance.clone());
            }
            server_state
                .insert_character(char_a)
                .unwrap_or_else(|_| panic!("character inserted"));
            server_state
                .insert_character(char_b)
                .unwrap_or_else(|_| panic!("character inserted"));
        }

        Server::game_loop_iteration(&context.server, START_TICK);

        assert_eq!(mobs_fov_events(&instance_a), vec![vec![snapshot_a]]);
        assert_eq!(mobs_fov_events(&instance_b), vec![vec![snapshot_b]]);
        assert_eq!(mobs_fov_events(&instance_empty), vec![vec![]]);
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing budget is only meaningful in release")]
    fn game_tick_under_budget_with_1000_chars_500_mobs() {
        const SIZE: u16 = 300;
        let context = before_each();
        let cells = vec![CellType::Walkable.as_flag(); SIZE as usize * SIZE as usize + 1];
        let instance = Arc::new(create_named_map_instance_with_cells(
            "fovload",
            SIZE,
            SIZE,
            cells,
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        let mut seed: u64 = 42;
        let mut next = move |bound: u16| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % bound as u64) as u16
        };
        for i in 0..500u32 {
            instance
                .state_mut()
                .insert_mob(create_mob_at_position(80_000 + i, "PORING", next(SIZE), next(SIZE)));
        }
        {
            let mut server_state = context.server.state_mut();
            for i in 0..1000u32 {
                let mut character = create_character();
                character.char_id = 150_000 + i;
                character.set_current_map("fovload".to_string(), 0);
                character.update_position(next(SIZE), next(SIZE));
                character.loaded_from_client_side = true;
                instance.state_mut().insert_item(character.to_map_item());
                server_state
                    .insert_character(character)
                    .unwrap_or_else(|_| panic!("character inserted"));
            }
            server_state
                .map_instances_mut()
                .entry("fovload".to_string())
                .or_default()
                .push(instance.clone());
        }
        instance.publish_view();
        let mut tick = START_TICK;
        for _ in 0..3 {
            tick += 40;
            Server::game_loop_iteration(&context.server, tick);
        }

        let started = std::time::Instant::now();
        for _ in 0..10 {
            tick += 40;
            Server::game_loop_iteration(&context.server, tick);
        }
        let average_ms = started.elapsed().as_secs_f64() * 100.0;

        println!("average tick: {average_ms:.2} ms");
        assert!(average_ms < 15.0, "average tick {average_ms:.2} ms is over the 15 ms budget");
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing budget is only meaningful in release")]
    fn idle_crowd_fov_tick_under_budget() {
        const SIZE: u16 = 100;
        const BOX: u16 = 15;
        let context = before_each();
        let cells = vec![CellType::Walkable.as_flag(); SIZE as usize * SIZE as usize + 1];
        let instance = Arc::new(create_named_map_instance_with_cells(
            "fovidle",
            SIZE,
            SIZE,
            cells,
            context.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        {
            let mut server_state = context.server.state_mut();
            for i in 0..1000u32 {
                let mut character = create_character();
                character.char_id = 150_000 + i;
                character.set_current_map("fovidle".to_string(), 0);
                character.update_position(40 + (i % BOX as u32) as u16, 40 + ((i / BOX as u32) % BOX as u32) as u16);
                character.loaded_from_client_side = true;
                instance.state_mut().insert_item(character.to_map_item());
                server_state
                    .insert_character(character)
                    .unwrap_or_else(|_| panic!("character inserted"));
            }
            server_state
                .map_instances_mut()
                .entry("fovidle".to_string())
                .or_default()
                .push(instance.clone());
        }
        instance.publish_view();
        let mut tick = START_TICK;
        for _ in 0..2 {
            tick += 40;
            Server::game_loop_iteration(&context.server, tick);
        }

        let started = std::time::Instant::now();
        for _ in 0..10 {
            tick += 40;
            Server::game_loop_iteration(&context.server, tick);
        }
        let average_ms = started.elapsed().as_secs_f64() * 100.0;

        println!("average idle tick: {average_ms:.2} ms");
        assert!(
            average_ms <= 8.0,
            "average idle tick {average_ms:.2} ms is over the 8 ms budget"
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod skill_use_tests {
    use models::enums::EnumWithNumberValue;
    use models::enums::action::ActionType;
    use models::enums::bonus::BonusType;
    use models::enums::skill::SkillTargetType;
    use models::enums::skill::UseSkillFailure;
    use models::enums::skill_enums::SkillEnum;
    use models::enums::status::StatusTypes;
    use models::item::NormalInventoryItem;
    use models::status::KnownSkill;
    use models::status_bonus::{TemporaryStatusBonus, TemporaryStatusBonuses};
    use packets::packets::{
        Packet, PacketZcAckToUseSkill, PacketZcItemThrowAck, PacketZcLongParChange, PacketZcNotifyGroundSkill, PacketZcNotifySkill,
        PacketZcParChange, PacketZcUseSkill, PacketZcUseSkillAck,
    };
    use skills::Skill;

    use crate::server::model::db_job::{DbJobError, PendingRemoveItems, RemoveItemsOrigin};

    use crate::server::model::events::game_event::{
        CharacterHeal, CharacterUseSkill, CharacterUseSkillToGround, ChasePurpose, GameEvent, MovementKind,
    };
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::skill_service::HEAL_SKILLS;
    use crate::server::service::status_service::StatusService;
    use crate::server::state::character::CharacterAction;
    use crate::tests::action_harness::*;
    use crate::tests::common::character_helper::{add_items_in_inventory, equip_item_from_name};

    const FIREBOLT: SkillEnum = SkillEnum::MgFirebolt;
    const FIREBOLT_ID: u32 = 19;

    fn caster(world: &World, mob_x: u16) -> u32 {
        let _ = mob_x;
        let id = add_char(world, 10, 10);
        with(world, id, |c| {
            c.status.hp = 100;
            c.status.sp = 1000;
        });
        id
    }

    fn learn(world: &World, id: u32, skill: SkillEnum, level: u8) {
        with(world, id, |c| c.status.known_skills.push(KnownSkill { value: skill, level }));
    }

    fn cast_id(world: &World, id: u32, skill_id: u32, level: u8, tick: u128) {
        let _ = cast_at(world, id, skill_id, level, MOB_ID, tick);
    }

    fn cast_at(world: &World, id: u32, skill_id: u32, level: u8, target_id: u32, tick: u128) -> Option<PendingRemoveItems> {
        let mut state = world.ctx.server.state_mut();
        let character = state.characters_mut().get_mut(&id).unwrap();
        world.ctx.server.server_service().character_start_use_skill(
            world.ctx.server.state(),
            character,
            CharacterUseSkill {
                char_id: id,
                target_id,
                skill_id,
                skill_level: level,
                requested_at: tick,
            },
            tick,
        )
    }

    fn use_at(world: &World, id: u32, tick: u128) -> Option<PendingRemoveItems> {
        let mut state = world.ctx.server.state_mut();
        let character = state.characters_mut().get_mut(&id).unwrap();
        world
            .ctx
            .server
            .server_service()
            .character_use_skill(world.ctx.server.state(), tick, character)
    }

    fn cast(world: &World, id: u32, skill: SkillEnum, level: u8, tick: u128) {
        cast_id(world, id, skill.id(), level, tick);
    }

    fn fired(world: &World) -> usize {
        sent_packets::<PacketZcNotifySkill>(world, PacketZcNotifySkill::PACKET_ID).len()
    }

    fn failures(world: &World, id: u32) -> Vec<u8> {
        sent_packets::<PacketZcAckToUseSkill>(world, PacketZcAckToUseSkill::PACKET_ID)
            .into_iter()
            .filter(|(delivery, _)| *delivery == Delivery::Char(id))
            .map(|(_, packet)| packet.cause)
            .collect()
    }

    fn firebolt_sp_cost(level: u8) -> u32 {
        skills::skill_enums::to_object(FIREBOLT, level).unwrap().sp_cost() as u32
    }

    const SHOWER: SkillEnum = SkillEnum::AcShower;
    const SHOWER_SP: u32 = 15;
    const SP_BEFORE: u32 = 1000;

    fn archer(world: &World) -> u32 {
        let id = add_char(world, 10, 10);
        with(world, id, |c| {
            c.status.hp = 100;
            c.status.sp = SP_BEFORE;
            equip_item_from_name(c, "Arrow");
            equip_item_from_name(c, "Bow");
            c.status.known_skills.push(KnownSkill { value: SHOWER, level: 1 });
        });
        id
    }

    fn cast_ground_id(world: &World, id: u32, skill_id: u32, level: u8, (x, y): (u16, u16), tick: u128) -> Option<PendingRemoveItems> {
        let mut state = world.ctx.server.state_mut();
        let character = state.characters_mut().get_mut(&id).unwrap();
        world.ctx.server.server_service().character_start_use_skill_to_ground(
            world.ctx.server.state(),
            character,
            CharacterUseSkillToGround {
                char_id: id,
                skill_id,
                skill_level: level,
                x,
                y,
                requested_at: tick,
            },
            tick,
        )
    }

    fn cast_ground(world: &World, id: u32, target: (u16, u16), tick: u128) {
        let _ = cast_ground_id(world, id, SHOWER.id(), 1, target, tick);
    }

    fn ground_notifications(world: &World) -> Vec<PacketZcNotifyGroundSkill> {
        sent_packets::<PacketZcNotifyGroundSkill>(world, PacketZcNotifyGroundSkill::PACKET_ID)
            .into_iter()
            .map(|(_, packet)| packet)
            .collect()
    }

    fn cast_acks(world: &World) -> Vec<PacketZcUseSkillAck> {
        sent_packets::<PacketZcUseSkillAck>(world, PacketZcUseSkillAck::PACKET_ID)
            .into_iter()
            .map(|(_, packet)| packet)
            .collect()
    }

    fn splash_hits(world: &World) -> Vec<PacketZcNotifySkill> {
        sent_packets::<PacketZcNotifySkill>(world, PacketZcNotifySkill::PACKET_ID)
            .into_iter()
            .map(|(_, packet)| packet)
            .collect()
    }

    fn sp_of(world: &World, id: u32) -> u32 {
        with(world, id, |c| c.status.sp())
    }

    fn assert_nothing_happened(world: &World, id: u32) {
        assert!(cast_acks(world).is_empty());
        assert!(ground_notifications(world).is_empty());
        assert!(mob_damages(world).is_empty());
        assert_eq!(sp_of(world, id), SP_BEFORE);
    }

    #[test]
    fn ground_skill_hits_every_mob_in_square() {
        let world = world(&[], None);
        let id = archer(&world);
        add_mob(&world, 90_010, 14, 10);
        add_mob(&world, 90_011, 12, 8);
        add_mob(&world, 90_012, 16, 12);
        add_mob(&world, 90_013, 17, 10);

        cast_ground(&world, id, (14, 10), T0);

        assert_eq!(ground_notifications(&world).len(), 1);
        let hits = splash_hits(&world);
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|hit| hit.action == ActionType::Splash.value() as u8));
        let mut damaged: Vec<u32> = mob_damages(&world).iter().map(|damage| damage.target_id).collect();
        damaged.sort();
        assert_eq!(damaged, vec![90_010, 90_011, 90_012]);
        assert_eq!(sp_of(&world, id), SP_BEFORE - SHOWER_SP);
    }

    #[test]
    fn ground_skill_via_target_packet_is_ignored() {
        let world = world(&[], Some((12, 10)));
        let id = archer(&world);

        cast_id(&world, id, SHOWER.id(), 1, T0);

        assert_nothing_happened(&world, id);
        assert_eq!(fired(&world), 0);
    }

    #[test]
    fn unsupported_skill_via_ground_packet_is_ignored() {
        let world = world(&[], None);
        let id = archer(&world);
        learn(&world, id, FIREBOLT, 1);
        learn(&world, id, SkillEnum::WzStormgust, 1);
        add_mob(&world, 90_010, 14, 10);

        cast_ground_id(&world, id, FIREBOLT_ID, 1, (14, 10), T0);
        cast_ground_id(&world, id, SkillEnum::WzStormgust.id(), 1, (14, 10), T0 + 40);

        assert_nothing_happened(&world, id);
    }

    #[test]
    fn ground_skill_on_unwalkable_cell_is_ignored() {
        let world = world(&[(14, 10)], None);
        let id = archer(&world);

        cast_ground(&world, id, (14, 10), T0);
        cast_ground(&world, id, (SIZE as u16, 10), T0 + 40);
        cast_ground(&world, id, (10, SIZE as u16), T0 + 80);

        assert_nothing_happened(&world, id);
        assert!(with(&world, id, |c| !c.has_pending_skill()));
    }

    #[test]
    fn ground_skill_level_above_known_is_rejected() {
        let world = world(&[], None);
        let id = archer(&world);

        cast_ground_id(&world, id, SHOWER.id(), 5, (14, 10), T0);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert!(with(&world, id, |c| c.skill_in_use.is_none()));
    }

    #[test]
    fn ground_skill_while_sitting_dead_or_casting_is_ignored() {
        let world = world(&[], None);
        let id = archer(&world);
        add_mob(&world, 90_010, 14, 10);

        with(&world, id, |c| c.action = CharacterAction::Sitting);
        cast_ground(&world, id, (14, 10), T0);
        with(&world, id, |c| c.action = CharacterAction::Dead);
        cast_ground(&world, id, (14, 10), T0 + 40);
        with(&world, id, |c| {
            c.action = CharacterAction::Idle;
            c.set_ground_skill_in_use(14, 10, T0, skills::skill_enums::to_object(SHOWER, 1).unwrap());
        });
        cast_ground(&world, id, (14, 10), T0 + 80);

        assert_nothing_happened(&world, id);
    }

    #[test]
    fn ground_skill_fails_when_sp_dropped_during_cast() {
        let world = world(&[], None);
        let id = archer(&world);
        add_mob(&world, 90_010, 14, 10);
        with(&world, id, |c| {
            c.set_ground_skill_in_use(14, 10, T0, skills::skill_enums::to_object(SHOWER, 1).unwrap());
            c.status.sp = SHOWER_SP - 1;
        });

        {
            let mut state = world.ctx.server.state_mut();
            let character = state.characters_mut().get_mut(&id).unwrap();
            world
                .ctx
                .server
                .server_service()
                .character_use_skill(world.ctx.server.state(), T0 + 40, character);
        }

        assert_eq!(failures(&world, id), vec![UseSkillFailure::SpInsufficient.value() as u8]);
        assert!(mob_damages(&world).is_empty());
        assert!(ground_notifications(&world).is_empty());
        assert!(with(&world, id, |c| c.skill_in_use.is_none()));
    }

    #[test]
    fn ground_skill_on_empty_area_consumes_sp() {
        let world = world(&[], None);
        let id = archer(&world);
        add_mob(&world, 90_010, 20, 10);

        cast_ground(&world, id, (14, 10), T0);

        assert_eq!(ground_notifications(&world).len(), 1);
        assert!(splash_hits(&world).is_empty());
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE - SHOWER_SP);
    }

    #[test]
    fn ground_skill_ack_carries_position() {
        let world = world(&[], None);
        let id = archer(&world);

        cast_ground(&world, id, (14, 11), T0);

        let acks = cast_acks(&world);
        assert_eq!(acks.len(), 1);
        assert_eq!(acks[0].target_id, 0);
        assert_eq!((acks[0].x_pos, acks[0].y_pos), (14, 11));
        assert_eq!(acks[0].skid as u32, SHOWER.id());
        assert_eq!(acks[0].aid, id);
    }

    #[test]
    fn start_use_skill_unknown_skill_id_is_ignored() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        cast_id(&world, id, 60000, 1, T0);

        with(&world, id, |c| {
            assert!(c.is_idle());
            assert!(c.skill_in_use.is_none());
            assert!(!c.has_pending_skill());
        });
        assert!(world.ctx.server.pop_movement_task().is_none());
    }

    #[test]
    fn unlearned_skill_is_rejected() {
        let world = world(&[], Some((25, 10)));
        let id = caster(&world, 25);

        cast(&world, id, FIREBOLT, 10, T0);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        with(&world, id, |c| {
            assert!(!c.has_pending_skill());
            assert!(c.skill_in_use.is_none());
        });
        assert!(world.ctx.server.pop_movement_task().is_none());
    }

    #[test]
    fn skill_level_above_known_is_rejected() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 3);

        cast(&world, id, FIREBOLT, 5, T0);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        assert_eq!(fired(&world), 0);
        assert!(with(&world, id, |c| c.skill_in_use.is_none()));

        clear_packets(&world);
        cast(&world, id, FIREBOLT, 2, T0 + 40);

        assert_eq!(fired(&world), 1);
    }

    #[test]
    fn equipment_granted_skill_is_usable() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        with(&world, id, |c| {
            c.status.temporary_bonuses = TemporaryStatusBonuses::new(vec![TemporaryStatusBonus::with_duration(
                BonusType::EnableSkillId(FIREBOLT_ID, 3),
                0,
                T0,
                600_000,
                0,
            )]);
        });

        cast(&world, id, FIREBOLT, 3, T0);

        assert_eq!(fired(&world), 1);
    }

    #[test]
    fn skill_consumes_sp_when_fired() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        with(&world, id, |c| c.status.sp = 100);
        let cost = firebolt_sp_cost(1);
        assert!(cost > 0);

        cast(&world, id, FIREBOLT, 1, T0);

        assert_eq!(fired(&world), 1);
        assert_eq!(with(&world, id, |c| c.status.sp), 100 - cost);
        let sp_changes: Vec<i32> = sent_packets::<PacketZcParChange>(&world, PacketZcParChange::PACKET_ID)
            .into_iter()
            .filter(|(_, packet)| packet.var_id == StatusTypes::Sp.value() as u16)
            .map(|(_, packet)| packet.count)
            .collect();
        assert_eq!(sp_changes, vec![(100 - cost) as i32]);
    }

    #[test]
    fn skill_fails_when_sp_dropped_during_cast() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        with(&world, id, |c| {
            c.status.sp = 0;
            c.set_skill_in_use(Some(MOB_ID), T0, skills::skill_enums::to_object(FIREBOLT, 1).unwrap());
        });

        game_tick(&world, T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::SpInsufficient.value() as u8]);
        assert_eq!(fired(&world), 0);
        with(&world, id, |c| {
            assert!(!c.is_using_skill());
            assert!(c.status.sp < firebolt_sp_cost(1));
        });
    }

    #[test]
    fn cast_is_cleared_when_target_disappears() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        with(&world, id, |c| {
            c.set_skill_in_use(Some(MOB_ID + 500), T0, skills::skill_enums::to_object(FIREBOLT, 1).unwrap());
        });

        game_tick(&world, T0 + 40);

        assert!(with(&world, id, |c| !c.is_using_skill()));
        clear_packets(&world);
        cast(&world, id, FIREBOLT, 1, T0 + 80);
        assert_eq!(fired(&world), 1);
    }

    #[test]
    fn cast_while_sitting_sends_no_ack() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        with(&world, id, |c| {
            c.action = crate::server::state::character::CharacterAction::Sitting
        });

        cast(&world, id, FIREBOLT, 1, T0);

        assert!(sent_packets::<PacketZcUseSkillAck>(&world, PacketZcUseSkillAck::PACKET_ID).is_empty());
        assert!(with(&world, id, |c| c.skill_in_use.is_none()));
    }

    #[test]
    fn cast_while_attacking_stops_attack_and_casts() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        give_attack(&world, id, T0);

        cast(&world, id, FIREBOLT, 1, T0 + 40);

        assert_eq!(fired(&world), 1);
        with(&world, id, |c| {
            assert!(c.attack.is_none());
            assert!(!c.is_attacking());
        });
    }

    const OTHER_ID: u32 = CHAR_ID + 1;

    fn use_skill_packets(world: &World) -> Vec<PacketZcUseSkill> {
        sent_packets::<PacketZcUseSkill>(world, PacketZcUseSkill::PACKET_ID)
            .into_iter()
            .map(|(_, packet)| packet)
            .collect()
    }

    fn learn_and_cast_on(world: &World, id: u32, skill: SkillEnum, level: u8, target_id: u32, tick: u128) {
        learn(world, id, skill, level);
        let _ = cast_at(world, id, skill.id(), level, target_id, tick);
    }

    fn applied_bonuses(world: &World, id: u32) -> String {
        with(world, id, |c| format!("{:?}", c.status.temporary_bonuses.to_vec()))
    }

    fn expected_self_bonuses(skill: SkillEnum, level: u8) -> String {
        let skill = skills::skill_enums::to_object(skill, level).unwrap();
        format!("{:?}", skill.bonuses_to_self(0).to_vec())
    }

    fn assert_rejected_with_level(world: &World, id: u32) {
        assert_eq!(failures(world, id), vec![UseSkillFailure::Level.value() as u8]);
        assert!(cast_acks(world).is_empty());
        assert_eq!(fired(world), 0);
        assert!(mob_damages(world).is_empty());
        assert_eq!(sp_of(world, id), SP_BEFORE);
    }

    #[test]
    fn offensive_self_buff_applies_to_caster_whatever_target() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::CgLongingfreedom, 1, MOB_ID, T0);

        let packets = use_skill_packets(&world);
        assert_eq!(packets.len(), 1);
        assert_eq!((packets[0].src_aid, packets[0].target_aid), (id, id));
        assert_eq!(fired(&world), 0);
        assert!(mob_damages(&world).is_empty());
        let expected = expected_self_bonuses(SkillEnum::CgLongingfreedom, 1);
        assert_ne!(expected, "[]");
        assert_eq!(applied_bonuses(&world, id), expected);
    }

    #[test]
    fn party_skill_without_party_applies_party_bonus_to_caster() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_char_with_id(&world, OTHER_ID, 11, 10);
        let skill = skills::skill_enums::to_object(SkillEnum::AlAngelus, 1).unwrap();
        let expected = format!("{:?}", skill.bonuses_to_party(0).to_vec());
        assert_ne!(expected, "[]");

        learn_and_cast_on(&world, id, SkillEnum::AlAngelus, 1, OTHER_ID, T0);

        assert_eq!(applied_bonuses(&world, id), expected);
        assert_eq!(applied_bonuses(&world, OTHER_ID), "[]");
        assert!(
            !drain_server_events(&world)
                .iter()
                .any(|event| matches!(event, GameEvent::CharacterApplyTemporaryBonuses(_)))
        );
    }

    #[test]
    fn party_skill_prefers_self_bonus() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_char_with_id(&world, OTHER_ID, 11, 10);

        learn_and_cast_on(&world, id, SkillEnum::PrGloria, 1, OTHER_ID, T0);

        let expected = expected_self_bonuses(SkillEnum::PrGloria, 1);
        assert_ne!(expected, "[]");
        assert_eq!(applied_bonuses(&world, id), expected);
        assert_eq!(applied_bonuses(&world, OTHER_ID), "[]");
    }

    #[test]
    fn enemy_skill_on_player_is_rejected() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_char_with_id(&world, OTHER_ID, 11, 10);

        learn_and_cast_on(&world, id, SkillEnum::SmBash, 1, OTHER_ID, T0);

        assert_rejected_with_level(&world, id);
    }

    #[test]
    fn target_type_target_requires_mob() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_char_with_id(&world, OTHER_ID, 11, 10);

        learn_and_cast_on(&world, id, SkillEnum::AlDecagi, 1, OTHER_ID, T0);
        learn_and_cast_on(&world, id, SkillEnum::TfSteal, 1, OTHER_ID, T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8; 2]);
        assert!(cast_acks(&world).is_empty());
        assert!(use_skill_packets(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert_eq!(applied_bonuses(&world, OTHER_ID), "[]");
    }

    #[test]
    fn no_damage_skill_does_not_hit_mob() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 1, MOB_ID, T0);

        assert_rejected_with_level(&world, id);
    }

    const HEAL_LV1: u32 = 120;
    const HEAL_LV1_SP: u32 = 13;
    const HEAL_LV10_SP: u32 = 40;
    const FIRST_AID_HP: u32 = 5;
    const FIRST_AID_SP: u32 = 3;

    fn healer(world: &World) -> u32 {
        let id = caster(world, 11);
        with(world, id, |c| {
            c.status.base_level = 50;
            c.status.int = 30;
        });
        id
    }

    fn max_hp_of(world: &World, id: u32) -> u32 {
        with(world, id, |c| StatusService::instance().to_snapshot(&c.status).max_hp())
    }

    fn hp_of(world: &World, id: u32) -> u32 {
        with(world, id, |c| c.status.hp())
    }

    fn heal_events(events: &[GameEvent]) -> Vec<CharacterHeal> {
        events
            .iter()
            .filter_map(|event| match event {
                GameEvent::CharacterHeal(heal) => Some(heal.clone()),
                _ => None,
            })
            .collect()
    }

    fn suppress_regen(world: &World, id: u32) {
        with(world, id, |c| c.last_regen_hp_at = u128::MAX);
    }

    fn deliver_heal(world: &World, char_id: u32, amount: u32, tick: u128) {
        world
            .ctx
            .server
            .add_to_next_tick(GameEvent::CharacterHeal(CharacterHeal { char_id, amount }));
        game_tick(world, tick);
    }

    #[test]
    fn heal_self_restores_hp_and_costs_sp() {
        let world = world(&[], None);
        let id = healer(&world);
        assert!(max_hp_of(&world, id) > 100 + HEAL_LV1);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 1, id, T0);

        assert_eq!(hp_of(&world, id), 100 + HEAL_LV1);
        assert_eq!(sp_of(&world, id), SP_BEFORE - HEAL_LV1_SP);
        let packets = use_skill_packets(&world);
        assert_eq!(packets.len(), 1);
        assert_eq!((packets[0].src_aid, packets[0].target_aid), (id, id));
        assert_eq!(packets[0].level as u32, HEAL_LV1);
        assert!(heal_events(&drain_server_events(&world)).is_empty());
        assert!(mob_damages(&world).is_empty());
    }

    #[test]
    fn heal_is_capped_at_max_hp() {
        let world = world(&[], None);
        let id = healer(&world);
        let max_hp = max_hp_of(&world, id);
        with(&world, id, |c| c.status.hp = max_hp - 10);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 1, id, T0);

        assert_eq!(hp_of(&world, id), max_hp);
        assert_eq!(sp_of(&world, id), SP_BEFORE - HEAL_LV1_SP);
    }

    #[test]
    fn heal_other_character_restores_target_hp() {
        let world = world(&[], None);
        let id = healer(&world);
        add_char_with_id(&world, OTHER_ID, 11, 10);
        with(&world, OTHER_ID, |c| {
            c.status.base_level = 50;
            c.status.hp = 50;
        });
        suppress_regen(&world, OTHER_ID);
        assert!(max_hp_of(&world, OTHER_ID) > 50 + HEAL_LV1);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 1, OTHER_ID, T0);

        let heals = heal_events(&drain_server_events(&world));
        assert_eq!(
            heals,
            vec![CharacterHeal {
                char_id: OTHER_ID,
                amount: HEAL_LV1
            }]
        );
        assert_eq!(hp_of(&world, id), 100);
        assert_eq!(sp_of(&world, id), SP_BEFORE - HEAL_LV1_SP);
        assert_eq!(hp_of(&world, OTHER_ID), 50);
        deliver_heal(&world, OTHER_ID, HEAL_LV1, T0 + 40);
        assert_eq!(hp_of(&world, OTHER_ID), 50 + HEAL_LV1);
    }

    #[test]
    fn heal_does_not_revive_dead_character() {
        let world = world(&[], None);
        let alive_id = OTHER_ID + 1;
        add_char_with_id(&world, OTHER_ID, 11, 10);
        add_char_with_id(&world, alive_id, 12, 10);
        for id in [OTHER_ID, alive_id] {
            with(&world, id, |c| {
                c.status.base_level = 50;
                c.status.hp = 50;
            });
            suppress_regen(&world, id);
        }
        with(&world, OTHER_ID, |c| {
            c.status.hp = 0;
            c.action = CharacterAction::Dead;
        });

        deliver_heal(&world, OTHER_ID, HEAL_LV1, T0);
        deliver_heal(&world, alive_id, HEAL_LV1, T0 + 40);

        assert_eq!(hp_of(&world, OTHER_ID), 0);
        assert_eq!(hp_of(&world, alive_id), 50 + HEAL_LV1);
    }

    #[test]
    fn heal_with_zero_amount_is_rejected_without_sp_cost() {
        let world = world(&[], None);
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 1, id, T0);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert_eq!(hp_of(&world, id), 100);
        assert!(use_skill_packets(&world).is_empty());
        assert!(heal_events(&drain_server_events(&world)).is_empty());
    }

    #[test]
    fn first_aid_restores_five_hp() {
        let world = world(&[], None);
        let id = healer(&world);

        learn_and_cast_on(&world, id, SkillEnum::NvFirstaid, 1, id, T0);

        assert_eq!(hp_of(&world, id), 100 + FIRST_AID_HP);
        assert_eq!(sp_of(&world, id), SP_BEFORE - FIRST_AID_SP);
        let packets = use_skill_packets(&world);
        assert_eq!(packets.len(), 1);
        assert_eq!((packets[0].src_aid, packets[0].target_aid), (id, id));
        assert_eq!(packets[0].level as u32, FIRST_AID_HP);
    }

    #[test]
    fn heal_damages_undead_mob_with_holy() {
        let world = world(&[], None);
        let id = healer(&world);
        add_mob_named(&world, 90_010, "ZOMBIE", 11, 10);

        learn_and_cast_on(&world, id, SkillEnum::AlHeal, 10, 90_010, T0);

        let damages = mob_damages(&world);
        assert_eq!(damages.len(), 1);
        assert_eq!((damages[0].target_id, damages[0].attacker_id), (90_010, id));
        assert_eq!(damages[0].damage, 630);
        assert_eq!(fired(&world), 1);
        assert_eq!(sp_of(&world, id), SP_BEFORE - HEAL_LV10_SP);
        assert_eq!(hp_of(&world, id), 100);
    }

    #[test]
    fn spirit_sphere_skill_is_rejected_without_spheres() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::MoInvestigate, 1, MOB_ID, T0);

        assert_rejected_with_level(&world, id);
    }

    #[test]
    fn spirit_sphere_self_skill_is_rejected_without_spheres() {
        let world = world(&[], None);
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::GsMadnesscancel, 1, id, T0);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        assert!(use_skill_packets(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert_eq!(applied_bonuses(&world, id), "[]");
    }

    const MAGNUM_SP: u32 = 30;
    const MAGNUM_HP: u32 = 20;

    fn magnum_caster(world: &World) -> u32 {
        let id = caster(world, 11);
        learn(world, id, SkillEnum::SmMagnum, 1);
        id
    }

    fn damaged_mob_ids(world: &World) -> Vec<u32> {
        let mut ids: Vec<u32> = mob_damages(world).iter().map(|damage| damage.target_id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn magnum_break_hits_mobs_around_caster() {
        let world = world(&[], None);
        let id = magnum_caster(&world);
        add_mob(&world, 90_010, 11, 10);
        add_mob(&world, 90_011, 12, 12);
        add_mob(&world, 90_012, 8, 11);
        add_mob(&world, 90_013, 13, 10);

        cast_at(&world, id, SkillEnum::SmMagnum.id(), 1, id, T0);

        let packets = use_skill_packets(&world);
        assert_eq!(packets.len(), 1);
        assert_eq!((packets[0].src_aid, packets[0].target_aid), (id, id));
        let hits = splash_hits(&world);
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|hit| hit.action == ActionType::Splash.value() as u8));
        assert_eq!(damaged_mob_ids(&world), vec![90_010, 90_011, 90_012]);
        assert_eq!(sp_of(&world, id), SP_BEFORE - MAGNUM_SP);
        assert_eq!(with(&world, id, |c| c.status.hp()), 100 - MAGNUM_HP);
    }

    #[test]
    fn frost_nova_skips_caster_cell_and_uses_radius_two() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        learn(&world, id, SkillEnum::WzFrostnova, 1);
        add_mob(&world, 90_010, 10, 10);
        add_mob(&world, 90_011, 11, 11);
        add_mob(&world, 90_012, 12, 10);
        add_mob(&world, 90_013, 13, 10);

        cast_at(&world, id, SkillEnum::WzFrostnova.id(), 1, id, T0);

        assert_eq!(damaged_mob_ids(&world), vec![90_011, 90_012]);
    }

    #[test]
    fn self_area_uses_position_at_cast_end() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_mob(&world, 90_010, 11, 10);
        add_mob(&world, 90_011, 31, 30);
        with(&world, id, |c| {
            c.set_skill_in_use(Some(id), T0, skills::skill_enums::to_object(SkillEnum::SmMagnum, 1).unwrap());
            c.x = 30;
            c.y = 30;
        });

        game_tick(&world, T0 + 40);

        assert_eq!(damaged_mob_ids(&world), vec![90_011]);
    }

    #[test]
    fn self_area_on_empty_area_consumes_cost() {
        let world = world(&[], None);
        let id = magnum_caster(&world);

        cast_at(&world, id, SkillEnum::SmMagnum.id(), 1, id, T0);

        assert_eq!(use_skill_packets(&world).len(), 1);
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE - MAGNUM_SP);
        assert_eq!(with(&world, id, |c| c.status.hp()), 100 - MAGNUM_HP);
    }

    #[test]
    fn unsupported_offensive_skill_is_rejected() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        let skills = [
            SkillEnum::RgRaid,
            SkillEnum::MoCombofinish,
            SkillEnum::WzSightrasher,
            SkillEnum::MgSight,
        ];

        for (index, skill) in skills.into_iter().enumerate() {
            learn_and_cast_on(&world, id, skill, 1, id, T0 + 40 * index as u128);
        }

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8; skills.len()]);
        assert!(use_skill_packets(&world).is_empty());
        assert!(cast_acks(&world).is_empty());
        assert_eq!(fired(&world), 0);
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
    }

    fn assert_rejected_without_effect(world: &World, id: u32) {
        assert_rejected_with_level(world, id);
        assert!(use_skill_packets(world).is_empty());
        assert!(skill_chases(world).is_empty());
        assert_eq!(applied_bonuses(world, id), "[]");
        assert!(
            !drain_server_events(world)
                .iter()
                .any(|event| matches!(event, GameEvent::CharacterApplyTemporaryBonuses(_)))
        );
    }

    #[test]
    fn interactive_skill_is_rejected_without_sp_cost() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::TfHiding, 1, id, T0);

        assert_rejected_without_effect(&world, id);
    }

    #[test]
    fn support_skill_without_bonus_is_rejected() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::MgEnergycoat, 1, id, T0);

        assert_rejected_without_effect(&world, id);
    }

    #[test]
    fn friend_buff_on_mob_is_rejected() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::AlBlessing, 1, MOB_ID, T0);

        assert_rejected_without_effect(&world, id);
    }

    #[test]
    fn friend_and_self_buffs_still_apply() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        add_char_with_id(&world, OTHER_ID, 11, 10);
        let blessing = skills::skill_enums::to_object(SkillEnum::AlBlessing, 1).unwrap();
        let expected_blessing = format!("{:?}", blessing.bonuses_to_target(0).to_vec());
        assert_ne!(expected_blessing, "[]");

        learn_and_cast_on(&world, id, SkillEnum::AlBlessing, 1, OTHER_ID, T0);

        let events = drain_server_events(&world);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, GameEvent::CharacterApplyTemporaryBonuses(applied) if applied.char_id == OTHER_ID))
        );
        assert_eq!(applied_bonuses(&world, id), "[]");
        assert_eq!(failures(&world, id), Vec::<u8>::new());

        game_tick(&world, T0 + 5_000);
        learn_and_cast_on(&world, id, SkillEnum::AlBlessing, 1, id, T0 + 5_040);
        assert_eq!(applied_bonuses(&world, id), expected_blessing);

        let before = applied_bonuses(&world, id);
        game_tick(&world, T0 + 10_000);
        learn_and_cast_on(&world, id, SkillEnum::AcConcentration, 1, id, T0 + 10_040);
        let after = applied_bonuses(&world, id);
        assert_ne!(before, after);
        assert!(after.len() > before.len());
        assert_eq!(failures(&world, id), Vec::<u8>::new());
    }

    #[test]
    fn offensive_skill_without_damage_ratio_is_rejected() {
        let world = world(&[], Some((19, 10)));
        let id = caster(&world, 19);
        add_mob(&world, 90_010, 22, 10);

        learn_and_cast_on(&world, id, SkillEnum::SmProvoke, 1, MOB_ID, T0);
        learn_and_cast_on(&world, id, SkillEnum::SmProvoke, 1, 90_010, T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8; 2]);
        assert!(cast_acks(&world).is_empty());
        assert!(mob_damages(&world).is_empty());
        assert!(skill_chases(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert_eq!(with(&world, id, |c| (c.x, c.y)), (10, 10));
    }

    #[test]
    fn passive_skill_cast_is_rejected() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);

        learn_and_cast_on(&world, id, SkillEnum::SmSword, 1, id, T0);

        assert_rejected_without_effect(&world, id);
    }

    #[test]
    fn unsupported_ground_skill_gets_failure_ack() {
        let world = world(&[], None);
        let id = caster(&world, 11);
        learn(&world, id, SkillEnum::AlPneuma, 1);
        learn(&world, id, SkillEnum::WzStormgust, 1);

        cast_ground_id(&world, id, SkillEnum::AlPneuma.id(), 1, (14, 10), T0);
        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8]);
        cast_ground_id(&world, id, SkillEnum::WzStormgust.id(), 1, (14, 10), T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Level.value() as u8; 2]);
        assert!(cast_acks(&world).is_empty());
        assert!(ground_notifications(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
    }

    fn has_effect_after_cast(world: &World, id: u32) -> bool {
        !mob_damages(world).is_empty()
            || applied_bonuses(world, id) != "[]"
            || use_skill_packets(world)
                .iter()
                .any(|packet| packet.level > 0 && HEAL_SKILLS.iter().any(|skill| skill.id() == packet.skid as u32))
            || drain_server_events(world).iter().any(|event| {
                matches!(
                    event,
                    GameEvent::CharacterApplyTemporaryBonuses(_) | GameEvent::CharacterHeal(_)
                )
            })
    }

    fn sp_spent_without_effect(skill: SkillEnum, on_self: bool) -> bool {
        let world = world(&[], None);
        let id = caster(&world, 12);
        add_mob(&world, MOB_ID, 12, 10);
        learn(&world, id, skill, 1);
        let ground = skills::skill_enums::to_object(skill, 1).unwrap().target_type() == SkillTargetType::Ground;
        if ground {
            cast_ground_id(&world, id, skill.id(), 1, (12, 10), T0);
        } else {
            cast_at(&world, id, skill.id(), 1, if on_self { id } else { MOB_ID }, T0);
        }
        let mut has_effect = has_effect_after_cast(&world, id);
        game_tick(&world, T0 + 40);
        has_effect |= has_effect_after_cast(&world, id);
        sp_of(&world, id) < SP_BEFORE && !has_effect
    }

    #[test]
    fn no_skill_costs_sp_without_effect() {
        let mut offenders = vec![];
        let mut panicked = vec![];
        for id in 0..=u16::MAX as u32 {
            let Ok(skill) = SkillEnum::try_from_value(id) else {
                continue;
            };
            if skills::skill_enums::to_object(skill, 1).is_none() {
                continue;
            }
            for on_self in [false, true] {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sp_spent_without_effect(skill, on_self))) {
                    Ok(true) => offenders.push(format!("{skill:?} on_self={on_self}")),
                    Ok(false) => {}
                    Err(_) => panicked.push(format!("{skill:?} on_self={on_self}")),
                }
            }
        }
        assert!(panicked.is_empty(), "panicked: {panicked:?}");
        assert!(offenders.is_empty(), "sp spent without effect: {offenders:?}");
    }

    const MAMMONITE: SkillEnum = SkillEnum::McMammonite;
    const ACID_TERROR: SkillEnum = SkillEnum::AmAcidterror;

    fn payer(world: &World, skill: SkillEnum, level: u8, zeny: u32) -> u32 {
        let id = caster(world, 11);
        learn(world, id, skill, level);
        with(world, id, |c| c.status.zeny = zeny);
        id
    }

    fn give(world: &World, id: u32, aegis_name: &str, amount: i16) -> (usize, i32) {
        with(world, id, |c| {
            let index = add_items_in_inventory(c, aegis_name, amount);
            (index, c.get_item_from_inventory(index).unwrap().id)
        })
    }

    fn amount_at(world: &World, id: u32, index: usize) -> i16 {
        with(world, id, |c| c.get_item_from_inventory(index).map_or(0, |item| item.amount))
    }

    fn apply(world: &World, id: u32, pending: PendingRemoveItems, result: Result<Option<i32>, DbJobError>) {
        let mut state = world.ctx.server.state_mut();
        let character = state.characters_mut().get_mut(&id).unwrap();
        let _ = world.ctx.server.inventory_service().apply_removed_items(character, pending, result);
    }

    fn zeny_updates(world: &World, id: u32) -> Vec<i32> {
        sent_packets::<PacketZcLongParChange>(world, PacketZcLongParChange::PACKET_ID)
            .into_iter()
            .filter(|(delivery, packet)| *delivery == Delivery::Char(id) && packet.var_id == StatusTypes::Zeny.value() as u16)
            .map(|(_, packet)| packet.amount)
            .collect()
    }

    fn item_acks(world: &World, id: u32) -> Vec<(u16, i16)> {
        sent_packets::<PacketZcItemThrowAck>(world, PacketZcItemThrowAck::PACKET_ID)
            .into_iter()
            .filter(|(delivery, _)| *delivery == Delivery::Char(id))
            .map(|(_, packet)| (packet.index, packet.count))
            .collect()
    }

    #[test]
    fn mammonite_cost_is_zeny_per_level() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, MAMMONITE, 5, 1000);

        let pending = cast_at(&world, id, MAMMONITE.id(), 5, MOB_ID, T0);

        assert!(!mob_damages(&world).is_empty());
        let pending = pending.expect("mammonite must carry its zeny cost");
        assert_eq!(pending.zeny_delta, Some(-500));
        assert!(pending.removals.is_empty());
        assert_eq!(pending.origin, RemoveItemsOrigin::SkillCost);
        clear_packets(&world);
        apply(&world, id, pending, Ok(Some(500)));
        assert_eq!(with(&world, id, |c| c.get_zeny()), 500);
        assert_eq!(zeny_updates(&world, id), vec![500]);
    }

    #[test]
    fn acid_terror_cost_is_one_acid_bottle() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, ACID_TERROR, 1, 0);
        let (index, row_id) = give(&world, id, "Acid_Bottle", 2);

        let pending = cast_at(&world, id, ACID_TERROR.id(), 1, MOB_ID, T0);

        assert!(!mob_damages(&world).is_empty());
        let pending = pending.expect("acid terror must carry its bottle cost");
        assert_eq!(pending.removals, vec![(row_id, 1)]);
        assert_eq!(pending.zeny_delta, None);
        clear_packets(&world);
        apply(&world, id, pending, Ok(None));
        assert_eq!(amount_at(&world, id, index), 1);
        assert_eq!(item_acks(&world, id), vec![(index as u16, 1)]);
    }

    #[test]
    fn item_lost_during_cast_fails_without_cost() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, ACID_TERROR, 1, 0);
        let (index, _) = give(&world, id, "Acid_Bottle", 1);
        with(&world, id, |c| {
            c.set_skill_in_use(Some(MOB_ID), T0, skills::skill_enums::to_object(ACID_TERROR, 1).unwrap());
            c.del_item_from_inventory(index, 1);
        });

        let pending = use_at(&world, id, T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::NeedItem.value() as u8]);
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert!(pending.is_none());
        assert!(with(&world, id, |c| !c.is_using_skill()));
    }

    #[test]
    fn zeny_lost_while_waiting_fails_without_cost() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, MAMMONITE, 5, 1000);
        let job = world.ctx.server.state_mut().open_db_gate(id);

        let waiting = cast_at(&world, id, MAMMONITE.id(), 5, MOB_ID, T0);

        assert!(waiting.is_none());
        assert!(mob_damages(&world).is_empty());
        assert!(with(&world, id, |c| c.is_using_skill()));
        with(&world, id, |c| c.status.zeny = 100);
        assert!(world.ctx.server.state_mut().finish_db_job(id, job));

        let pending = use_at(&world, id, T0 + 40);

        assert_eq!(failures(&world, id), vec![UseSkillFailure::Money.value() as u8]);
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert!(pending.is_none());
    }

    #[test]
    fn cost_skill_waits_for_db_gate_then_costs_once() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, MAMMONITE, 5, 1000);
        let job = world.ctx.server.state_mut().open_db_gate(id);

        let waiting = cast_at(&world, id, MAMMONITE.id(), 5, MOB_ID, T0);

        assert!(waiting.is_none());
        assert_eq!(fired(&world), 0);
        assert!(mob_damages(&world).is_empty());
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert!(world.ctx.server.state_mut().finish_db_job(id, job));

        let paid = use_at(&world, id, T0 + 40);
        let again = use_at(&world, id, T0 + 80);

        assert_eq!(paid.expect("cost after the gate opened").zeny_delta, Some(-500));
        assert!(again.is_none());
        assert_eq!(mob_damages(&world).len(), 1);
    }

    #[test]
    fn skill_without_cost_ignores_db_gate() {
        let world = world(&[], Some((11, 10)));
        let id = caster(&world, 11);
        learn(&world, id, FIREBOLT, 1);
        world.ctx.server.state_mut().open_db_gate(id);

        let pending = cast_at(&world, id, FIREBOLT_ID, 1, MOB_ID, T0);

        assert!(pending.is_none());
        assert_eq!(fired(&world), 1);
        assert_eq!(sp_of(&world, id), SP_BEFORE - firebolt_sp_cost(1));
    }

    #[test]
    fn cancelled_cast_takes_nothing() {
        let world = world(&[], Some((11, 10)));
        let id = payer(&world, ACID_TERROR, 1, 0);
        let (index, _) = give(&world, id, "Acid_Bottle", 1);
        with(&world, id, |c| {
            c.set_skill_in_use(Some(MOB_ID + 500), T0, skills::skill_enums::to_object(ACID_TERROR, 1).unwrap());
        });

        let pending = use_at(&world, id, T0 + 40);

        assert!(pending.is_none());
        assert!(with(&world, id, |c| !c.is_using_skill()));
        assert_eq!(sp_of(&world, id), SP_BEFORE);
        assert_eq!(amount_at(&world, id, index), 1);
        assert!(mob_damages(&world).is_empty());
    }

    fn known_item_ids() -> Vec<(i32, String)> {
        let config = GlobalConfigService::instance();
        (0..=30_000)
            .filter_map(|id| config.get_item_safe(id).map(|item| (id, item.name_aegis.clone())))
            .collect()
    }

    struct SkillPrice {
        items: Vec<(i32, String, i16)>,
        zeny: u32,
    }

    fn price_of(world: &World, id: u32, skill: &dyn Skill, probe: &Vec<NormalInventoryItem>) -> SkillPrice {
        let mut items: Vec<(i32, String, i16)> = vec![];
        if let Ok(Some(required)) = skill.validate_item(probe) {
            for item in required {
                match items.iter_mut().find(|(item_id, _, _)| *item_id == item.item_id) {
                    Some(entry) => entry.2 += item.amount,
                    None => items.push((item.item_id, item.name_english, item.amount)),
                }
            }
        }
        let zeny = with(world, id, |c| {
            let snapshot = world.ctx.server.server_service().get_status_snapshot(&c.status, T0);
            skill.validate_zeny(&snapshot).unwrap_or(0)
        });
        SkillPrice { items, zeny }
    }

    fn charged_matches_config(
        pricing: (&World, u32),
        skill: SkillEnum,
        on_self: bool,
        level: u8,
        probe: &Vec<NormalInventoryItem>,
    ) -> Result<(), String> {
        let world = world(&[], None);
        let id = caster(&world, 12);
        add_mob(&world, MOB_ID, 12, 10);
        learn(&world, id, skill, level);
        let object = skills::skill_enums::to_object(skill, level).unwrap();
        let price = price_of(pricing.0, pricing.1, object.as_ref(), probe);
        let mut rows = vec![];
        with(&world, id, |c| {
            c.status.zeny = price.zeny + 1000;
            for (_, name, amount) in price.items.iter() {
                let index = add_items_in_inventory(c, name, amount * 2);
                rows.push(c.get_item_from_inventory(index).unwrap().id);
            }
        });
        let ground = object.target_type() == SkillTargetType::Ground;
        let pending = if ground {
            cast_ground_id(&world, id, skill.id(), level, (12, 10), T0)
        } else {
            cast_at(&world, id, skill.id(), level, if on_self { id } else { MOB_ID }, T0)
        };
        let mut has_effect = has_effect_after_cast(&world, id);
        if !has_effect {
            game_tick(&world, T0 + 40);
            has_effect = has_effect_after_cast(&world, id);
        }
        let name = format!("{skill:?} lv{level} on_self={on_self}");
        if !has_effect {
            return match pending {
                Some(_) => Err(format!("{name}: cost without effect")),
                None => Ok(()),
            };
        }
        if price.items.is_empty() && price.zeny == 0 {
            return match pending {
                Some(pending) => Err(format!("{name}: unexpected cost {:?}", pending.removals)),
                None => Ok(()),
            };
        }
        let Some(pending) = pending else {
            return Err(format!("{name}: effect without cost"));
        };
        let mut expected: Vec<(i32, i16)> = rows.into_iter().zip(price.items.iter().map(|(_, _, amount)| *amount)).collect();
        let mut actual = pending.removals.clone();
        expected.sort();
        actual.sort();
        if expected != actual {
            return Err(format!("{name}: removals {actual:?} != {expected:?}"));
        }
        let expected_zeny = (price.zeny > 0).then(|| -(price.zeny as i32));
        if pending.zeny_delta != expected_zeny {
            return Err(format!("{name}: zeny {:?} != {expected_zeny:?}", pending.zeny_delta));
        }
        Ok(())
    }

    #[test]
    fn no_skill_has_effect_without_its_item_and_zeny_cost() {
        let pricing_world = world(&[], None);
        let pricing_char = caster(&pricing_world, 12);
        with(&pricing_world, pricing_char, |c| c.status.zeny = 1_000_000);
        let probe: Vec<NormalInventoryItem> = known_item_ids()
            .into_iter()
            .map(|(item_id, name_english)| NormalInventoryItem {
                item_id,
                amount: 100,
                name_english,
            })
            .collect();
        let mut offenders = vec![];
        let mut panicked = vec![];
        for id in 0..=u16::MAX as u32 {
            let Ok(skill) = SkillEnum::try_from_value(id) else {
                continue;
            };
            let Some(first) = skills::skill_enums::to_object(skill, 1) else {
                continue;
            };
            let priced = price_of(&pricing_world, pricing_char, first.as_ref(), &probe);
            let has_cost = |level: u8| {
                skills::skill_enums::to_object(skill, level)
                    .map(|object| price_of(&pricing_world, pricing_char, object.as_ref(), &probe))
                    .is_some_and(|price| !price.items.is_empty() || price.zeny > 0)
            };
            let levels: Vec<u8> = if priced.items.is_empty() && priced.zeny == 0 && !(2..=10).any(has_cost) {
                vec![1]
            } else {
                (1..=10)
                    .filter(|level| skills::skill_enums::to_object(skill, *level).is_some())
                    .collect()
            };
            for level in levels {
                for on_self in [false, true] {
                    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        charged_matches_config((&pricing_world, pricing_char), skill, on_self, level, &probe)
                    }));
                    match run {
                        Ok(Ok(())) => {}
                        Ok(Err(offence)) => offenders.push(offence),
                        Err(_) => panicked.push(format!("{skill:?} lv{level} on_self={on_self}")),
                    }
                }
            }
        }
        assert!(panicked.is_empty(), "panicked: {panicked:?}");
        assert!(offenders.is_empty(), "cost mismatch: {offenders:?}");
    }

    fn skill_chases(world: &World) -> Vec<MovementKind> {
        forward_movement_events(world)
            .into_iter()
            .filter_map(|event| match event {
                GameEvent::CharacterMove(movement) => Some(movement.kind),
                _ => None,
            })
            .collect()
    }

    fn assert_cast_started(world: &World) {
        assert_eq!(cast_acks(world).len(), 1);
        assert!(skill_chases(world).is_empty());
    }

    fn assert_chasing_with_range(world: &World, expected_range: i32) {
        assert!(cast_acks(world).is_empty());
        let chases = skill_chases(world);
        assert_eq!(chases.len(), 1);
        match &chases[0] {
            MovementKind::Chase { range, purpose, .. } => {
                assert_eq!(*range, expected_range);
                assert_eq!(*purpose, ChasePurpose::Skill);
            }
            other => panic!("expected a skill chase, got {other:?}"),
        }
    }

    fn spearman(world: &World) -> u32 {
        let id = add_char(world, 10, 10);
        with(world, id, |c| {
            c.status.hp = 100;
            c.status.sp = SP_BEFORE;
            equip_item_from_name(c, "Spear");
        });
        assert!(with(world, id, |c| c.status.attack_range()) > 1);
        id
    }

    #[test]
    fn melee_skill_ignores_bow_range() {
        let world = world(&[], Some((13, 10)));
        let id = spearman(&world);
        learn(&world, id, SkillEnum::SmBash, 1);

        cast_id(&world, id, SkillEnum::SmBash.id(), 1, T0);

        assert_chasing_with_range(&world, 1);
        assert_eq!(sp_of(&world, id), SP_BEFORE);
    }

    #[test]
    fn bow_skill_uses_database_range() {
        let in_range = world(&[], Some((20, 10)));
        let id = archer(&in_range);
        learn(&in_range, id, SkillEnum::AcDouble, 1);
        cast_id(&in_range, id, SkillEnum::AcDouble.id(), 1, T0);
        assert_cast_started(&in_range);

        let out_of_range = world(&[], Some((21, 10)));
        let id = archer(&out_of_range);
        learn(&out_of_range, id, SkillEnum::AcDouble, 1);
        cast_id(&out_of_range, id, SkillEnum::AcDouble.id(), 1, T0);
        assert_chasing_with_range(&out_of_range, 9);
    }

    #[test]
    fn vultures_eye_extends_bow_skill_range() {
        let world = world(&[], Some((23, 10)));
        let id = archer(&world);
        learn(&world, id, SkillEnum::AcDouble, 1);
        learn(&world, id, SkillEnum::AcVulture, 3);

        cast_id(&world, id, SkillEnum::AcDouble.id(), 1, T0);

        assert_cast_started(&world);
    }
}
