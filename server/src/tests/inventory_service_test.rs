#![allow(dead_code)]

use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::repository::InventoryRepository;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{TestContext, create_mpsc};

struct InventoryServiceTestContext {
    test_context: TestContext,
    inventory_service: InventoryService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
    runtime: Arc<Runtime>,
}

impl InventoryServiceTestContext {
    pub fn runtime(&self) -> &Runtime {
        self.runtime.as_ref()
    }
}

fn before_each(inventory_repository: Arc<dyn InventoryRepository + Sync>) -> InventoryServiceTestContext {
    before_each_with_latch(inventory_repository, 0)
}

fn before_each_with_latch(inventory_repository: Arc<dyn InventoryRepository + Sync>, latch_size: usize) -> InventoryServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let server_task_queue = Arc::new(TasksQueue::new());
    let count_down_latch = CountDownLatch::new(latch_size);
    InventoryServiceTestContext {
        test_context: TestContext::new(
            client_notification_sender.clone(),
            client_notification_receiver,
            persistence_event_sender.clone(),
            persistence_event_receiver,
            count_down_latch,
        ),
        inventory_service: InventoryService::new(
            client_notification_sender,
            persistence_event_sender,
            inventory_repository,
            GlobalConfigService::instance(),
            server_task_queue.clone(),
        ),
        server_task_queue,
        runtime: Arc::new(Runtime::new().unwrap()),
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use async_trait::async_trait;
    use models::enums::class::JobName;
    use models::enums::item::EquipmentLocation;
    use models::enums::look::LookType;
    use models::enums::{EnumWithMaskValueU64, EnumWithNumberValue, EnumWithStringValue};
    use packets::framing::{FrameLen, frame_len};
    use packets::packets::{
        Packet, PacketZcAckItemComposition, PacketZcAttackRange, PacketZcEquipArrow, PacketZcEquipmentItemList,
        PacketZcItemCompositionList, PacketZcItemThrowAck, PacketZcLongParChange, PacketZcPcPurchaseResult, PacketZcPcSellResult,
        PacketZcReqTakeOffEquipAck, PacketZcReqWearEquipAck, PacketZcSpriteChange,
    };
    use packets::{Direction, parse_server_packet};
    use sqlx::Error;

    use crate::repository::InventoryRepository;
    use crate::repository::model::item_model::{AddedItems, InventoryItemModel};
    use crate::repository::persistence_error::PersistenceError;
    use crate::server::model::db_job::{AddItemsOrigin, DbJobError, RemoveItemsOrigin};
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{
        CharacterAddItems, CharacterEquipItem, CharacterRemoveItem, CharacterRemoveItems, CharacterSlotCard, CharacterZeny,
    };
    use crate::server::model::events::map_event::{CharacterDropItems, MapEvent};
    use crate::server::model::events::persistence_event::{EquippedItems, InventoryItemUpdate, PersistenceEvent};
    use crate::server::model::item::AddItemFailure;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::character::inventory_service::{InventoryService, RemovalError};
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, has_sent_notification, has_sent_persistence_event, task_queue_contains_event,
        task_queue_contains_event_at_tick,
    };
    use crate::tests::common::character_helper::{add_item_in_inventory, add_items_in_inventory, create_character, equip_item_from_name};
    use crate::tests::common::item_helper::create_inventory_item;
    use crate::tests::common::map_instance_helper::create_empty_map_instance;
    use crate::tests::common::mocked_repository;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::inventory_service_test::{GameEvent, before_each, before_each_with_latch};
    use crate::{
        assert_not_sent_packet_in_current_packetver, assert_sent_packet_in_current_packetver, assert_sent_persistence_event,
        assert_task_queue_contains_event, assert_task_queue_contains_event_at_tick, assert_task_queue_is_empty,
    };

    #[test]
    fn test_add_items_in_inventory_should_add_items_in_memory_save_added_item_in_database() {
        // Given
        struct MockedInventoryRepository {
            inventory_update_items: Mutex<Vec<InventoryItemUpdate>>,
        }

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_inventory_update_add(
                &self,
                inventory_update_items: &[InventoryItemUpdate],
                _buy_cost: Option<i32>,
            ) -> Result<AddedItems, Error> {
                let mut guard = self.inventory_update_items.lock().unwrap();
                guard.extend(inventory_update_items.to_vec());
                Ok(AddedItems {
                    rows: mocked_repository::mocked_inserted_rows(&AtomicI32::new(0), inventory_update_items),
                    zeny: None,
                })
            }
        }
        let inventory_repository = Arc::new(MockedInventoryRepository {
            inventory_update_items: Mutex::new(vec![]),
        });
        let context = before_each(inventory_repository.clone());
        let mut character = create_character();
        let character_add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![
                create_inventory_item("Blade", 1),
                create_inventory_item("Red_Potion", 10),
                create_inventory_item("Red_Potion", 10),
                create_inventory_item("Banana", 15),
            ],
        };
        // When
        context
            .inventory_service
            .add_items_in_inventory(context.runtime(), character_add_items, &mut character);
        // Then
        let items_to_store_in_inventory_db = inventory_repository.inventory_update_items.lock().unwrap();
        assert_eq!(items_to_store_in_inventory_db.len(), 4);
        // Blade is a weapon which is not stackable so we generate a random unique id
        assert_ne!(
            items_to_store_in_inventory_db
                .iter()
                .find(|item| item.item_id as u32 == GlobalConfigService::instance().get_item_id_from_name("Blade"))
                .unwrap()
                .unique_id,
            0
        );
        //Other item are stackable so we don't generate a random unique id
        assert_eq!(
            items_to_store_in_inventory_db
                .iter()
                .find(|item| item.item_id as u32 != GlobalConfigService::instance().get_item_id_from_name("Blade"))
                .unwrap()
                .unique_id,
            0
        );
        assert_eq!(character.inventory.len(), 3);
        let red_potion = character
            .inventory
            .iter()
            .find(|item| item.as_ref().unwrap().item_id as u32 == GlobalConfigService::instance().get_item_id_from_name("Red_Potion"))
            .unwrap()
            .as_ref()
            .unwrap();
        let blade = character
            .inventory
            .iter()
            .find(|item| item.as_ref().unwrap().item_id as u32 == GlobalConfigService::instance().get_item_id_from_name("Blade"))
            .unwrap()
            .as_ref()
            .unwrap();
        let banana = character
            .inventory
            .iter()
            .find(|item| item.as_ref().unwrap().item_id as u32 == GlobalConfigService::instance().get_item_id_from_name("Banana"))
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(red_potion.amount, 20);
        assert_eq!(blade.amount, 1);
        assert_eq!(banana.amount, 15);
    }

    #[test]
    fn add_items_in_inventory_should_reject_buy_when_inventory_full() {
        // Given
        #[derive(Default)]
        struct CountingInventoryRepository {
            update_add_calls: AtomicUsize,
        }

        #[async_trait]
        impl InventoryRepository for CountingInventoryRepository {
            async fn character_inventory_update_add(
                &self,
                inventory_update_items: &[InventoryItemUpdate],
                _buy_cost: Option<i32>,
            ) -> Result<AddedItems, Error> {
                self.update_add_calls.fetch_add(1, Ordering::SeqCst);
                Ok(AddedItems {
                    rows: mocked_repository::mocked_inserted_rows(&AtomicI32::new(0), inventory_update_items),
                    zeny: None,
                })
            }
        }
        let repository = Arc::new(CountingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        for _ in 0..100 {
            add_item_in_inventory(&mut character, "Knife");
        }
        let character_add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: true,
            buy_cost: Some(0),
            items: vec![create_inventory_item("Red_Potion", 10)],
        };
        // When
        let result = context
            .inventory_service
            .add_items_in_inventory(context.runtime(), character_add_items, &mut character);
        // Then
        assert_eq!(result, Err(AddItemFailure::InventoryFull));
        assert_eq!(repository.update_add_calls.load(Ordering::SeqCst), 0);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let packets = context.test_context.get_sent_packet(vec![PacketZcPcPurchaseResult::PACKET_ID]);
        assert_eq!(cast!(packets[0], PacketZcPcPurchaseResult).result, 3);
    }

    #[test]
    fn test_add_items_in_inventory_should_trigger_update_weight() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let character_add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![create_inventory_item("Red_Potion", 10)],
        };
        // When
        context
            .inventory_service
            .add_items_in_inventory(context.runtime(), character_add_items, &mut character);
        // Then
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateWeight(character.char_id),
            0
        );
    }

    #[test]
    fn test_reload_inventory_should_fetch_items_from_inventory_db_and_reset_in_memory_inventory() {
        // Given
        struct MockedInventoryRepository {
            has_fetched_items: AtomicBool,
        }

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_inventory_update_add(
                &self,
                inventory_update_items: &[InventoryItemUpdate],
                _buy_cost: Option<i32>,
            ) -> Result<AddedItems, Error> {
                Ok(AddedItems {
                    rows: mocked_repository::mocked_inserted_rows(&AtomicI32::new(0), inventory_update_items),
                    zeny: None,
                })
            }

            async fn character_inventory_fetch(&self, _char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
                self.has_fetched_items.store(true, Ordering::Relaxed);
                let mut bow = create_inventory_item("Bow", 1);
                bow.equip = (EquipmentLocation::HandLeft.as_flag() | EquipmentLocation::HandRight.as_flag()) as i32;
                let mut arrow = create_inventory_item("Arrow", 100);
                arrow.equip = EquipmentLocation::Ammo.as_flag() as i32;
                let mut beret = create_inventory_item("Beret", 1);
                beret.equip = EquipmentLocation::HeadTop.as_flag() as i32;
                Ok(vec![bow, arrow, beret])
            }
        }
        let inventory_repository = Arc::new(MockedInventoryRepository {
            has_fetched_items: Default::default(),
        });
        let context = before_each(inventory_repository.clone());
        let mut character = create_character();
        let character_add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![create_inventory_item("Red_Potion", 10)],
        };
        context
            .inventory_service
            .add_items_in_inventory(context.runtime(), character_add_items, &mut character);
        equip_item_from_name(&mut character, "Knife");
        equip_item_from_name(&mut character, "Hat");
        assert_eq!(
            character.status.equipped_weapons()[0].item_id(),
            create_inventory_item("Knife", 1).item_id
        );
        assert_eq!(
            character.status.equipped_gears()[0].item_id(),
            create_inventory_item("Hat", 1).item_id
        );
        // When
        context
            .inventory_service
            .reload_inventory(context.runtime(), character.char_id, &mut character);
        // Then
        assert_eq!(character.inventory.len(), 3); // potion is not in inventory anymore
        assert_eq!(character.status.equipped_gears().len(), 1);
        assert_eq!(
            character.status.equipped_gears()[0].item_id(),
            create_inventory_item("Beret", 1).item_id
        );
        assert_eq!(character.status.equipped_weapons().len(), 1);
        assert_eq!(
            character.status.equipped_weapons()[0].item_id(),
            create_inventory_item("Bow", 1).item_id
        );
        assert_eq!(
            character.status.equipped_ammo().unwrap().item_id,
            create_inventory_item("Arrow", 1).item_id
        );
        assert!(inventory_repository.has_fetched_items.load(Ordering::Relaxed));
    }

    #[test]
    fn reload_inventory_keeps_inventory_when_fetch_fails() {
        // Given
        let context = before_each(Arc::new(MockedRepository {
            fail_inventory_fetch: true,
            ..Default::default()
        }));
        let mut character = create_character();
        add_item_in_inventory(&mut character, "Knife");
        add_item_in_inventory(&mut character, "Hat");
        // When
        let result = context
            .inventory_service
            .reload_inventory(context.runtime(), character.char_id, &mut character);
        // Then
        assert!(result.is_err());
        assert_eq!(character.inventory.len(), 2);
        assert_not_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_id(PacketZcEquipmentItemList::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_reload_inventory_should_trigger_update_weight() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut character = create_character();
        // When
        context
            .inventory_service
            .reload_inventory(context.runtime(), character.char_id, &mut character);
        // Then
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateWeight(character.char_id),
            0
        );
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcAttackRange::PACKET_ID)])
        );
    }

    #[test]
    fn test_reload_equipped_item_sprites_should_notify_area() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut character = create_character();
        equip_item_from_name(&mut character, "Guard");
        equip_item_from_name(&mut character, "Knife");
        // When
        context.inventory_service.reload_equipped_item_sprites(&character);
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_equip_item_should_not_equip_item_if_item_is_not_in_inventory() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let char_id = character.char_id;
        // When
        context
            .inventory_service
            .equip_item(&mut character, CharacterEquipItem { char_id, index: 0 });
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert!(character.inventory.is_empty());
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcReqWearEquipAck::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![]
            })
        );
    }

    #[test]
    fn test_equip_item_should_equip_item_if_base_level_requirements_is_met() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let item = GlobalConfigService::instance().get_item_by_name("Knife");
        let inventory_index = add_item_in_inventory(&mut character, "Knife");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(
            character.inventory[inventory_index].as_ref().unwrap().equip,
            item.location as i32
        );
        assert_ne!(character.inventory[inventory_index].as_ref().unwrap().equip, 0);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcReqWearEquipAck::PACKET_ID)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![character.inventory[inventory_index].as_ref().unwrap().clone()]
            })
        );
    }

    #[test]
    fn test_equip_item_should_not_equip_item_if_base_level_requirements_is_not_met() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        character.status.base_level = 0;
        let _item = GlobalConfigService::instance().get_item_by_name("Knife");
        let inventory_index = add_item_in_inventory(&mut character, "Knife");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(character.inventory[inventory_index].as_ref().unwrap().equip, 0);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcReqWearEquipAck::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![character.inventory[inventory_index].as_ref().unwrap().clone()]
            })
        );
    }

    #[test]
    fn test_check_job_requirement() {
        // Given
        struct JobWeapon<'a> {
            job: &'a str,
            weapon: &'a str,
            expected_can_equip: bool,
        }
        let jobs_weapons = vec![
            JobWeapon {
                job: "Archer",
                weapon: "Bow",
                expected_can_equip: true,
            },
            JobWeapon {
                job: "Archer",
                weapon: "Sword",
                expected_can_equip: false,
            },
            JobWeapon {
                job: "Bard",
                weapon: "Whip",
                expected_can_equip: false,
            },
            JobWeapon {
                job: "Bard",
                weapon: "Guitar",
                expected_can_equip: true,
            },
            JobWeapon {
                job: "Clown",
                weapon: "Guitar",
                expected_can_equip: true,
            },
            JobWeapon {
                job: "Dancer",
                weapon: "Whip",
                expected_can_equip: true,
            },
            JobWeapon {
                job: "Dancer",
                weapon: "Guitar",
                expected_can_equip: false,
            },
        ];
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();

        for job_weapon in jobs_weapons {
            let item = GlobalConfigService::instance().get_item_by_name(job_weapon.weapon);
            character.status.job = JobName::from_string(job_weapon.job).value() as u32;
            // When
            let res = context.inventory_service.check_job_requirement(&character, item);
            // Then
            assert_eq!(
                res,
                job_weapon.expected_can_equip,
                "Expected {} to be {} by {} but was not",
                item.name_aegis,
                if job_weapon.expected_can_equip {
                    "wearable"
                } else {
                    "not wearable"
                },
                job_weapon.job
            );
        }
    }

    #[test]
    fn test_equip_item_should_equip_item_if_class_requirements_is_met() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let item = GlobalConfigService::instance().get_item_by_name("Bow");
        character.status.base_level = (item.equip_level_min.unwrap_or(1) + 1) as u32;
        character.status.job = JobName::Archer.value() as u32;
        let inventory_index = add_item_in_inventory(&mut character, "Bow");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(
            character.inventory[inventory_index].as_ref().unwrap().equip,
            item.location as i32
        );
        assert_ne!(character.inventory[inventory_index].as_ref().unwrap().equip, 0);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcReqWearEquipAck::PACKET_ID)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcAttackRange::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![character.inventory[inventory_index].as_ref().unwrap().clone()]
            })
        );
    }

    #[test]
    fn test_equip_item_should_not_equip_item_if_class_requirements_is_not_met() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let item = GlobalConfigService::instance().get_item_by_name("Bow");
        character.status.base_level = (item.equip_level_min.unwrap_or(1) + 1) as u32;
        let inventory_index = add_item_in_inventory(&mut character, "Bow");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(character.inventory[inventory_index].as_ref().unwrap().equip, 0);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcReqWearEquipAck::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![character.inventory[inventory_index].as_ref().unwrap().clone()]
            })
        );
    }

    #[test]
    fn test_equip_ammo_should_equip_item_if_class_requirements_is_met() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let item = GlobalConfigService::instance().get_item_by_name("Arrow");
        character.status.job = JobName::Archer.value() as u32;
        let inventory_index = add_item_in_inventory(&mut character, "Arrow");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(
            character.inventory[inventory_index].as_ref().unwrap().equip,
            item.location as i32
        );
        assert_eq!(
            character.inventory[inventory_index].as_ref().unwrap().equip,
            EquipmentLocation::Ammo.as_flag() as i32
        );
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Arrow"))
        );
        assert_eq!(
            character.status.equipped_ammo().unwrap().item_id as u32,
            GlobalConfigService::instance().get_item_id_from_name("Arrow")
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcEquipArrow::PACKET_ID)])
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: vec![character.inventory[inventory_index].as_ref().unwrap().clone()]
            })
        );
    }

    #[test]
    fn test_equip_item_should_unequip_already_equipped_at_same_slot() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Crusader.value() as u32;
        character.status.base_level = 80;
        let char_id = character.char_id;
        let knife_index = add_item_in_inventory(&mut character, "Knife");
        let sword_index = add_item_in_inventory(&mut character, "Sword");
        let guard_index = add_item_in_inventory(&mut character, "Guard");
        let two_h_sword_index = add_item_in_inventory(&mut character, "Two_Hand_Sword");
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: knife_index,
            },
        );
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 1);
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Knife"))
        );
        assert_eq!(
            character.inventory[knife_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::HandRight.as_flag()
        );
        assert_eq!(character.inventory[sword_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[guard_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[two_h_sword_index].as_ref().unwrap().equip as u64, 0);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_not_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_id(PacketZcReqTakeOffEquipAck::PACKET_ID)]
            )
        );
        context.test_context.clear_sent_packet();

        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: sword_index,
            },
        );
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 1);
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Sword"))
        );
        assert_eq!(
            character.inventory[sword_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::HandRight.as_flag()
        );
        assert_eq!(character.inventory[knife_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[guard_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[two_h_sword_index].as_ref().unwrap().equip as u64, 0);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(4, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcReqTakeOffEquipAck::PACKET_ID, 1)]
            )
        );
        context.test_context.clear_sent_packet();

        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: guard_index,
            },
        );
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 2);
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Guard"))
        );
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Sword"))
        );
        assert_eq!(
            character.inventory[sword_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::HandRight.as_flag()
        );
        assert_eq!(character.inventory[knife_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(
            character.inventory[guard_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::HandLeft.as_flag()
        );
        assert_eq!(character.inventory[two_h_sword_index].as_ref().unwrap().equip as u64, 0);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(6, Duration::from_millis(200));
        assert_not_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_id(PacketZcReqTakeOffEquipAck::PACKET_ID)]
            )
        );
        context.test_context.clear_sent_packet();

        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: two_h_sword_index,
            },
        );
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 1);
        assert!(
            character
                .status
                .all_equipped_items()
                .iter()
                .any(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Two_Hand_Sword"))
        );
        assert_eq!(character.inventory[sword_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[knife_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(character.inventory[guard_index].as_ref().unwrap().equip as u64, 0);
        assert_eq!(
            character.inventory[two_h_sword_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::HandRight.as_flag() | EquipmentLocation::HandLeft.as_flag()
        );
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(8, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcReqTakeOffEquipAck::PACKET_ID, 2)]
            )
        );
        context.test_context.clear_sent_packet();
    }

    #[test]
    fn test_equip_item_should_equip_two_accessory_in_the_two_slots() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Hunter.value() as u32;
        character.status.base_level = 90;
        let char_id = character.char_id;
        let glove_index = add_item_in_inventory(&mut character, "Glove");
        let rosary_index = add_item_in_inventory(&mut character, "Rosary");
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: glove_index,
            },
        );
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: rosary_index,
            },
        );
        // Then
        let equipped_items = character.status.all_equipped_items();
        assert_eq!(equipped_items.len(), 2);
        let glove_item = equipped_items
            .iter()
            .find(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Glove"));
        let rosary_item = equipped_items
            .iter()
            .find(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Rosary"));
        assert_eq!(
            character.inventory[glove_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::AccessoryLeft.as_flag()
        );
        assert_eq!(
            character.inventory[rosary_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::AccessoryRight.as_flag()
        );
        assert!(glove_item.is_some());
        assert!(glove_item.unwrap().location() == EquipmentLocation::AccessoryLeft.as_flag());
        assert!(rosary_item.is_some());
        assert!(rosary_item.unwrap().location() == EquipmentLocation::AccessoryRight.as_flag());
    }

    #[test]
    fn test_equip_item_should_unequip_left_accessory_when_two_accessory_are_already_equipped() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Hunter.value() as u32;
        character.status.base_level = 90;
        let char_id = character.char_id;
        let glove_index = add_item_in_inventory(&mut character, "Glove");
        let rosary_index = add_item_in_inventory(&mut character, "Rosary");
        let belt_index = add_item_in_inventory(&mut character, "Belt");
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: glove_index,
            },
        );
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: rosary_index,
            },
        );
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: belt_index,
            },
        );
        // Then
        let equipped_items = character.status.all_equipped_items();
        assert_eq!(equipped_items.len(), 2);
        let belt_item = equipped_items
            .iter()
            .find(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Belt"));
        let rosary_item = equipped_items
            .iter()
            .find(|item| item.item_id() as u32 == GlobalConfigService::instance().get_item_id_from_name("Rosary"));
        assert_eq!(
            character.inventory[belt_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::AccessoryLeft.as_flag()
        );
        assert_eq!(
            character.inventory[rosary_index].as_ref().unwrap().equip as u64,
            EquipmentLocation::AccessoryRight.as_flag()
        );
        assert_eq!(character.inventory[glove_index].as_ref().unwrap().equip as u64, 0);
        assert!(belt_item.is_some());
        assert!(belt_item.unwrap().location() == EquipmentLocation::AccessoryLeft.as_flag());
        assert!(rosary_item.is_some());
        assert!(rosary_item.unwrap().location() == EquipmentLocation::AccessoryRight.as_flag());
    }

    #[test]
    fn test_equip_item_should_trigger_client_side_stat_update() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let inventory_index = add_item_in_inventory(&mut character, "Knife");
        let char_id = character.char_id;
        // When
        context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: inventory_index,
            },
        );
        // Then
        assert_task_queue_contains_event_at_tick!(context.server_task_queue, GameEvent::CharacterUpdateClientSideStats(char_id), 0);
    }

    #[test]
    fn test_takeoff_equip_item_should_unequip_item() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let _char_id = character.char_id;
        let knife_index = equip_item_from_name(&mut character, "Knife");
        assert_eq!(character.status.all_equipped_items().len(), 1);
        // When
        context.inventory_service.takeoff_equip_item(&mut character, knife_index);
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 0);
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)])
        );
    }

    #[test]
    fn test_takeoff_ammo_should_unequip_item() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let _char_id = character.char_id;
        let arrow_index = equip_item_from_name(&mut character, "Arrow");
        assert_eq!(character.status.all_equipped_items().len(), 1);
        // When
        context.inventory_service.takeoff_equip_item(&mut character, arrow_index);
        // Then
        assert_eq!(character.status.all_equipped_items().len(), 0);
    }

    #[test]
    fn test_takeoff_equip_item_should_trigger_stat_calculation() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 2);
        let mut character = create_character();
        let char_id = character.char_id;
        let knife_index = equip_item_from_name(&mut character, "Knife");
        // When
        context.inventory_service.takeoff_equip_item(&mut character, knife_index);
        // Then
        assert_task_queue_contains_event_at_tick!(context.server_task_queue, GameEvent::CharacterUpdateClientSideStats(char_id), 0);
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcAttackRange::PACKET_ID)])
        );
    }

    #[test]
    fn test_remove_item_from_inventory_should_remove_it_from_inventory_and_save_in_db() {
        // Given
        struct MockedInventoryRepository {
            removals: Mutex<Vec<(i32, i16)>>,
        }

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_inventory_update_remove(
                &self,
                _char_id: i32,
                removals: &[(i32, i16)],
                _sell_zeny: Option<i32>,
            ) -> Result<Option<i32>, Error> {
                self.removals.lock().unwrap().extend_from_slice(removals);
                Ok(None)
            }
        }
        let inventory_repository = Arc::new(MockedInventoryRepository {
            removals: Mutex::new(vec![]),
        });
        let context = before_each(inventory_repository.clone());
        let mut character = create_character();
        add_items_in_inventory(&mut character, "Jellopy", 10);
        add_items_in_inventory(&mut character, "Knife", 1);
        let jellopy_row_id = character.get_item_from_inventory(0).unwrap().id;
        let knife_row_id = character.get_item_from_inventory(1).unwrap().id;
        // When
        context.inventory_service.remove_item_from_inventory(
            context.runtime(),
            CharacterRemoveItems {
                char_id: character.char_id,
                sell: false,
                items: vec![
                    CharacterRemoveItem {
                        char_id: character.char_id,
                        index: 0,
                        amount: 7,
                        price: 0,
                    },
                    CharacterRemoveItem {
                        char_id: character.char_id,
                        index: 1,
                        amount: 1,
                        price: 0,
                    },
                ],
                notify_client: true,
            },
            &mut character,
        );
        // Then
        assert_eq!(character.inventory.len(), 2);
        character.inventory.iter().for_each(|i| println!("{i:?}"));
        assert!(character.get_item_from_inventory(0).is_some());
        assert_eq!(
            character.get_item_from_inventory(0).unwrap().name_english,
            "Jellopy".to_string()
        );
        assert_eq!(character.get_item_from_inventory(0).unwrap().amount, 3);
        assert!(character.get_item_from_inventory(1).is_none());
        assert_eq!(
            *inventory_repository.removals.lock().unwrap(),
            vec![(jellopy_row_id, 7), (knife_row_id, 1)]
        );
    }

    #[test]
    fn test_remove_item_from_inventory_should_notify_char_weight_update_and_item_removed_from_inventory() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        add_items_in_inventory(&mut character, "Jellopy", 10);
        add_items_in_inventory(&mut character, "Knife", 1);
        // When
        context.inventory_service.remove_item_from_inventory(
            context.runtime(),
            CharacterRemoveItems {
                char_id: character.char_id,
                sell: false,
                items: vec![
                    CharacterRemoveItem {
                        char_id: character.char_id,
                        index: 0,
                        amount: 7,
                        price: 0,
                    },
                    CharacterRemoveItem {
                        char_id: character.char_id,
                        index: 1,
                        amount: 1,
                        price: 0,
                    },
                ],
                notify_client: true,
            },
            &mut character,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateWeight(character.char_id),
            0
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcItemThrowAck::PACKET_ID)])
        );
    }

    #[test]
    fn test_remove_item_from_inventory_should_return_inventory_item_with_removal_information() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        add_items_in_inventory(&mut character, "Jellopy", 10);
        add_items_in_inventory(&mut character, "Knife", 1);
        // When
        let inventory_items = context
            .inventory_service
            .remove_item_from_inventory(
                context.runtime(),
                CharacterRemoveItems {
                    char_id: character.char_id,
                    sell: false,
                    items: vec![
                        CharacterRemoveItem {
                            char_id: character.char_id,
                            index: 0,
                            amount: 7,
                            price: 0,
                        },
                        CharacterRemoveItem {
                            char_id: character.char_id,
                            index: 1,
                            amount: 1,
                            price: 0,
                        },
                    ],
                    notify_client: true,
                },
                &mut character,
            )
            .unwrap();
        // Then
        let inventory_item_model = &inventory_items[0].0;
        let removal_information = &inventory_items[0].1;
        assert_eq!(
            inventory_item_model.item_id,
            GlobalConfigService::instance().get_item_id_from_name("Jellopy") as i32
        );
        assert_eq!(removal_information.amount, 7);
        assert_eq!(removal_information.index, 0);
        let inventory_item_model = &inventory_items[1].0;
        let removal_information = &inventory_items[1].1;
        assert_eq!(
            inventory_item_model.item_id,
            GlobalConfigService::instance().get_item_id_from_name("Knife") as i32
        );
        assert_eq!(removal_information.amount, 1);
        assert_eq!(removal_information.index, 1);
    }

    #[test]
    fn test_character_drop_items_should_trigger_map_instance_character_drop_item_event() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        let mut jellopy_item_model = character.get_item_from_inventory(index).unwrap().clone();
        let index = add_items_in_inventory(&mut character, "Knife", 1);
        let mut knife_item_model = character.get_item_from_inventory(index).unwrap().clone();
        let char_id = character.char_id;
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            CharacterRemoveItems {
                char_id,
                sell: false,
                items: vec![
                    CharacterRemoveItem {
                        char_id,
                        index: 0,
                        amount: 7,
                        price: 0,
                    },
                    CharacterRemoveItem {
                        char_id,
                        index: 1,
                        amount: 1,
                        price: 0,
                    },
                ],
                notify_client: true,
            },
            &map_instance,
        );
        // Then
        // We should update amount from cloned inventory item for the comparison below
        jellopy_item_model.amount = 3; // 10 - 7
        knife_item_model.amount = 0; // 1 - 1
        let drop_items = CharacterDropItems {
            owner_id: char_id,
            char_x: character.x,
            char_y: character.y,
            item_removal_info: vec![
                (
                    jellopy_item_model,
                    CharacterRemoveItem {
                        char_id,
                        index: 0,
                        amount: 7,
                        price: 0,
                    },
                ),
                (
                    knife_item_model,
                    CharacterRemoveItem {
                        char_id,
                        index: 1,
                        amount: 1,
                        price: 0,
                    },
                ),
            ],
        };
        assert_task_queue_contains_event!(task_queue, MapEvent::CharDropItems(drop_items));
    }
    #[test]
    fn test_character_drop_items_should_not_trigger_map_instance_character_drop_item_event_when_there_is_a_database_error() {
        // Given
        struct MockedInventoryRepository {}

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_inventory_update_remove(
                &self,
                _char_id: i32,
                _removals: &[(i32, i16)],
                _sell_zeny: Option<i32>,
            ) -> Result<Option<i32>, Error> {
                Err(Error::Database(Box::new(PersistenceError::new("mocked error".to_string()))))
            }
        }
        let context = before_each(Arc::new(MockedInventoryRepository {}));
        let mut character = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        let _jellopy_item_model = character.get_item_from_inventory(index).unwrap().clone();
        let index = add_items_in_inventory(&mut character, "Knife", 1);
        let _knife_item_model = character.get_item_from_inventory(index).unwrap().clone();
        let char_id = character.char_id;
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            CharacterRemoveItems {
                char_id,
                sell: false,
                items: vec![
                    CharacterRemoveItem {
                        char_id,
                        index: 0,
                        amount: 7,
                        price: 0,
                    },
                    CharacterRemoveItem {
                        char_id,
                        index: 1,
                        amount: 1,
                        price: 0,
                    },
                ],
                notify_client: true,
            },
            &map_instance,
        );
        // Then
        assert_task_queue_is_empty!(task_queue);
    }

    #[test]
    fn test_send_card_composition_list_should_send_list_of_slotable_items() {
        // Given
        let mut context = before_each_with_latch(mocked_repository(), 1);
        let mut character = create_character();
        add_items_in_inventory(&mut character, "Wilow_Card", 1);
        add_items_in_inventory(&mut character, "Sunglasses_", 1);
        add_items_in_inventory(&mut character, "Golden_Mace", 1);
        add_items_in_inventory(&mut character, "Marionette_Doll", 1);

        let request = CharacterEquipItem {
            char_id: character.char_id,
            index: 0,
        };
        // When
        context.inventory_service.send_card_composition_list(&mut character, request);

        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcItemCompositionList::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcItemCompositionList::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcItemCompositionList);

        assert!(packet.itidlist.contains(&1));
        assert!(packet.itidlist.contains(&3));
    }

    #[test]
    fn test_slot_card_success_should_remove_card_from_inventory_and_send_success_response() {
        // Given
        struct MockedInventoryRepository;

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_slot_card(
                &self,
                char_id: i32,
                card_inventory_item: &InventoryItemModel,
                equipment_inventory_item: &InventoryItemModel,
            ) -> Result<i32, Error> {
                assert_eq!(char_id, 123);
                assert_eq!(
                    card_inventory_item.item_id,
                    GlobalConfigService::instance().get_item_id_from_name("Wilow_Card") as i32
                );
                assert_eq!(
                    equipment_inventory_item.item_id,
                    GlobalConfigService::instance().get_item_id_from_name("Sunglasses_") as i32
                );
                Ok(0) // Simulate success - card slotted in slot 0
            }
        }

        let inventory_repository = Arc::new(MockedInventoryRepository);
        let context = before_each_with_latch(inventory_repository, 1);
        let mut character = create_character();
        character.char_id = 123;

        // Add card and equipment items to character inventory using helper
        add_items_in_inventory(&mut character, "Wilow_Card", 1); // Card at index 0
        add_items_in_inventory(&mut character, "Sunglasses_", 1); // Equipment at index 1

        let slot_card_args = CharacterSlotCard {
            char_id: 123,
            card_index: 0,  // Card is at index 0
            equip_index: 1, // Equipment is at index 1
        };

        // When
        context
            .inventory_service
            .slot_card(context.runtime(), &mut character, slot_card_args);

        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));

        // Verify card was removed from inventory
        assert!(character.inventory.get(0).is_none() || character.inventory.get(0).unwrap().is_none());

        // Verify success response packet was sent
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckItemComposition::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn test_slot_card_repository_failure_should_send_failure_response() {
        // Given
        struct MockedInventoryRepository;

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_slot_card(
                &self,
                char_id: i32,
                card_inventory_item: &InventoryItemModel,
                equipment_inventory_item: &InventoryItemModel,
            ) -> Result<i32, Error> {
                assert_eq!(char_id, 123);
                assert_eq!(
                    card_inventory_item.item_id,
                    GlobalConfigService::instance().get_item_id_from_name("Wilow_Card") as i32
                );
                assert_eq!(
                    equipment_inventory_item.item_id,
                    GlobalConfigService::instance().get_item_id_from_name("Sunglasses_") as i32
                );
                Err(Error::RowNotFound) // Simulate all card slots occupied
            }
        }

        let inventory_repository = Arc::new(MockedInventoryRepository);
        let context = before_each_with_latch(inventory_repository, 2);
        let mut character = create_character();
        character.char_id = 123;

        // Add card and equipment items to character inventory using helper
        add_items_in_inventory(&mut character, "Wilow_Card", 1); // Card at index 0
        add_items_in_inventory(&mut character, "Sunglasses_", 1); // Equipment at index 1

        let slot_card_args = CharacterSlotCard {
            char_id: 123,
            card_index: 0,  // Card is at index 0
            equip_index: 1, // Equipment is at index 1
        };

        // When
        context
            .inventory_service
            .slot_card(context.runtime(), &mut character, slot_card_args);

        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));

        // Verify card was NOT removed from inventory (failure case)
        assert!(character.inventory.get(0).is_some() && character.inventory.get(0).unwrap().is_some());

        // Verify failure response packet was sent
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckItemComposition::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn test_slot_card_card_not_in_inventory_should_send_failure_response() {
        // Given
        struct MockedInventoryRepository;

        #[async_trait]
        impl InventoryRepository for MockedInventoryRepository {
            async fn character_slot_card(
                &self,
                _char_id: i32,
                _card_inventory_item: &InventoryItemModel,
                _equipment_inventory_item: &InventoryItemModel,
            ) -> Result<i32, Error> {
                panic!("Repository should not be called when card doesn't exist");
            }
        }

        let inventory_repository = Arc::new(MockedInventoryRepository);
        let context = before_each_with_latch(inventory_repository, 1);
        let mut character = create_character();
        character.char_id = 123;

        // Add only equipment item, no card at the requested index
        add_items_in_inventory(&mut character, "Sunglasses_", 1); // Equipment at index 0

        let slot_card_args = CharacterSlotCard {
            char_id: 123,
            card_index: 5,  // No card at this index (only equipment at index 0)
            equip_index: 0, // Equipment is at index 0
        };

        // When
        context
            .inventory_service
            .slot_card(context.runtime(), &mut character, slot_card_args);

        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));

        // Verify failure response packet was sent
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckItemComposition::PACKET_ID, 1)]
            )
        );
    }

    fn crusader_with_hands_free() -> crate::server::state::character::Character {
        let mut character = create_character();
        character.status.job = JobName::Crusader.value() as u32;
        character.status.base_level = 80;
        character
    }

    fn sprite_change(
        context: &crate::tests::inventory_service_test::InventoryServiceTestContext,
        character: &crate::server::state::character::Character,
        item: &models::item::EquippedItem,
        is_takeoff: bool,
    ) -> PacketZcSpriteChange {
        let raw = context
            .inventory_service
            .sprite_change_packet_for_item(character, item, is_takeoff)
            .expect("sprite change packet");
        let packet = packets::parse_server_packet(&raw).unwrap();
        cast!(packet, PacketZcSpriteChange).clone()
    }

    fn view_of(name: &str) -> u16 {
        let item = GlobalConfigService::instance().get_item_by_name(name);
        item.view.unwrap_or(item.id) as u16
    }

    #[test]
    fn equip_one_hand_weapon_sprite_change_carries_shield_view() {
        let context = before_each(mocked_repository());
        let mut character = crusader_with_hands_free();
        let char_id = character.char_id;
        equip_item_from_name(&mut character, "Guard");
        let sword_index = add_item_in_inventory(&mut character, "Sword");
        let equipped = context
            .inventory_service
            .equip_item(
                &mut character,
                CharacterEquipItem {
                    char_id,
                    index: sword_index,
                },
            )
            .unwrap();

        let packet = sprite_change(&context, &character, &equipped, false);

        assert_eq!(packet.atype, LookType::Weapon.value() as u8);
        assert_eq!(packet.value, view_of("Sword"));
        assert_eq!(packet.value2, view_of("Guard"));
    }

    #[test]
    fn equip_two_hand_weapon_sprite_change_clears_shield_view() {
        let context = before_each(mocked_repository());
        let mut character = crusader_with_hands_free();
        let char_id = character.char_id;
        equip_item_from_name(&mut character, "Guard");
        let two_hand_index = add_item_in_inventory(&mut character, "Two_Hand_Sword");
        let equipped = context
            .inventory_service
            .equip_item(
                &mut character,
                CharacterEquipItem {
                    char_id,
                    index: two_hand_index,
                },
            )
            .unwrap();

        let packet = sprite_change(&context, &character, &equipped, false);

        assert_eq!(packet.atype, LookType::Weapon.value() as u8);
        assert_eq!(packet.value, view_of("Two_Hand_Sword"));
        assert_eq!(packet.value2, 0);
    }

    #[test]
    fn equip_shield_sprite_change_puts_view_in_value() {
        let context = before_each(mocked_repository());
        let mut character = crusader_with_hands_free();
        let char_id = character.char_id;
        let guard_index = add_item_in_inventory(&mut character, "Guard");
        let equipped = context
            .inventory_service
            .equip_item(
                &mut character,
                CharacterEquipItem {
                    char_id,
                    index: guard_index,
                },
            )
            .unwrap();

        let packet = sprite_change(&context, &character, &equipped, false);

        assert_eq!(packet.atype, LookType::Shield.value() as u8);
        assert_eq!(packet.value, view_of("Guard"));
        assert_eq!(packet.value2, 0);
    }

    #[test]
    fn takeoff_weapon_sprite_change_keeps_shield_view() {
        let context = before_each(mocked_repository());
        let mut character = crusader_with_hands_free();
        equip_item_from_name(&mut character, "Guard");
        let sword_index = equip_item_from_name(&mut character, "Sword");
        let removed = context.inventory_service.takeoff_equip_item(&mut character, sword_index).unwrap();

        let packet = sprite_change(&context, &character, &removed, true);

        assert_eq!(packet.atype, LookType::Weapon.value() as u8);
        assert_eq!(packet.value, 0);
        assert_eq!(packet.value2, view_of("Guard"));
    }

    #[test]
    fn takeoff_shield_sprite_change_value_zero() {
        let context = before_each(mocked_repository());
        let mut character = crusader_with_hands_free();
        let guard_index = equip_item_from_name(&mut character, "Guard");
        let removed = context.inventory_service.takeoff_equip_item(&mut character, guard_index).unwrap();

        let packet = sprite_change(&context, &character, &removed, true);

        assert_eq!(packet.atype, LookType::Shield.value() as u8);
        assert_eq!(packet.value, 0);
        assert_eq!(packet.value2, 0);
    }

    #[derive(Default)]
    struct RecordingInventoryRepository {
        remove_calls: Mutex<Vec<Option<i32>>>,
        slot_card_calls: AtomicUsize,
        fail_remove: AtomicBool,
    }

    #[async_trait]
    impl InventoryRepository for RecordingInventoryRepository {
        async fn character_inventory_update_remove(
            &self,
            _char_id: i32,
            _removals: &[(i32, i16)],
            sell_zeny: Option<i32>,
        ) -> Result<Option<i32>, Error> {
            self.remove_calls.lock().unwrap().push(sell_zeny);
            if self.fail_remove.load(Ordering::SeqCst) {
                return Err(Error::Database(Box::new(PersistenceError::new("mocked error".to_string()))));
            }
            Ok(sell_zeny)
        }

        async fn character_slot_card(
            &self,
            _char_id: i32,
            _card_inventory_item: &InventoryItemModel,
            _equipment_inventory_item: &InventoryItemModel,
        ) -> Result<i32, Error> {
            self.slot_card_calls.fetch_add(1, Ordering::SeqCst);
            Ok(0)
        }
    }

    fn remove_request(char_id: u32, sell: bool, items: Vec<(usize, i16, i32)>) -> CharacterRemoveItems {
        CharacterRemoveItems {
            char_id,
            sell,
            items: items
                .into_iter()
                .map(|(index, amount, price)| CharacterRemoveItem {
                    char_id,
                    index,
                    amount,
                    price,
                })
                .collect(),
            notify_client: true,
        }
    }

    fn sent_packets_with_id(
        context: &crate::tests::inventory_service_test::InventoryServiceTestContext,
        packet_id: u16,
    ) -> Vec<Box<dyn packets::packets::Packet>> {
        let mut found = vec![];
        for notification in context.test_context.received_notification().lock().unwrap().iter() {
            let Notification::Char(char_notification) = notification else {
                continue;
            };
            let bytes = char_notification.serialized_packet();
            let mut offset = 0;
            while offset < bytes.len() {
                let FrameLen::Known(len) = frame_len(&bytes[offset..], Direction::ServerToClient) else {
                    break;
                };
                let Ok(packet) = parse_server_packet(&bytes[offset..offset + len]) else {
                    break;
                };
                if packet.id() == packet_id {
                    found.push(packet);
                }
                offset += len;
            }
        }
        found
    }

    fn sell_result_codes(context: &crate::tests::inventory_service_test::InventoryServiceTestContext) -> Vec<u8> {
        sent_packets_with_id(context, PacketZcPcSellResult::PACKET_ID)
            .iter()
            .map(|packet| cast!(packet, PacketZcPcSellResult).result)
            .collect()
    }

    fn slot_card_result_codes(context: &crate::tests::inventory_service_test::InventoryServiceTestContext) -> Vec<u8> {
        sent_packets_with_id(context, PacketZcAckItemComposition::PACKET_ID)
            .iter()
            .map(|packet| cast!(packet, PacketZcAckItemComposition).result)
            .collect()
    }

    #[test]
    fn test_character_drop_items_should_reject_amount_greater_than_owned() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Red_Potion", 1);
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, false, vec![(index, 30000, 0)]),
            &map_instance,
        );
        // Then
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_task_queue_is_empty!(task_queue);
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 1);
    }

    #[test]
    fn test_character_drop_items_should_reject_non_positive_amount() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        for amount in [-5, 0] {
            // When
            context.inventory_service.character_drop_items(
                context.runtime(),
                &mut character,
                remove_request(char_id, false, vec![(index, amount, 0)]),
                &map_instance,
            );
            // Then
            assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 10);
        }
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_task_queue_is_empty!(task_queue);
    }

    #[test]
    fn test_character_drop_items_should_reject_equipped_item() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let char_id = character.char_id;
        let index = equip_item_from_name(&mut character, "Knife");
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, false, vec![(index, 1, 0)]),
            &map_instance,
        );
        // Then
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_task_queue_is_empty!(task_queue);
        assert_ne!(character.get_item_from_inventory(index).unwrap().equip, 0);
    }

    #[test]
    fn test_character_sell_items_should_reject_amount_greater_than_owned() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 1);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 30000, 3)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_eq!(sell_result_codes(&context), vec![1]);
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 1);
    }

    #[test]
    fn test_character_sell_items_should_reject_duplicate_index() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 1);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 1, 3), (index, 1, 3)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_eq!(sell_result_codes(&context), vec![1]);
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 1);
    }

    #[test]
    fn test_character_sell_items_should_reject_equipped_item() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = equip_item_from_name(&mut character, "Knife");
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 1, 50)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_eq!(sell_result_codes(&context), vec![1]);
        assert!(character.get_item_from_inventory(index).is_some());
    }

    #[test]
    fn test_character_sell_items_should_send_sell_result_packet() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository, 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 4, 3)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(sell_result_codes(&context), vec![0]);
        assert_not_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_id(PacketZcPcPurchaseResult::PACKET_ID)]
            )
        );
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 6);
    }

    #[test]
    fn test_character_sell_items_should_pass_server_computed_zeny() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 2);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 2, 100000)]),
        );
        // Then
        assert_eq!(*repository.remove_calls.lock().unwrap(), vec![Some(200000)]);
    }

    #[test]
    fn test_character_sell_items_should_reject_zeny_overflow() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        character.change_zeny(i32::MAX as u32 - 10);
        let index = add_items_in_inventory(&mut character, "Jellopy", 11);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 11, 1)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_eq!(sell_result_codes(&context), vec![1]);
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 11);
    }

    #[test]
    fn test_character_sell_items_should_not_panic_when_repository_fails() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        repository.fail_remove.store(true, Ordering::SeqCst);
        let context = before_each_with_latch(repository, 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 4, 3)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(sell_result_codes(&context), vec![1]);
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 10);
    }

    #[test]
    fn test_slot_card_should_reject_non_card_item() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Jellopy", 1);
        let equip_index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index,
                equip_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 0);
        assert_eq!(slot_card_result_codes(&context), vec![1]);
    }

    #[test]
    fn test_slot_card_success_should_not_remove_card_in_separate_transaction() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Wilow_Card", 2);
        let equip_index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        let card_id = character.get_item_from_inventory(card_index).unwrap().item_id as i16;
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index,
                equip_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 1);
        assert!(repository.remove_calls.lock().unwrap().is_empty());
        assert_eq!(slot_card_result_codes(&context), vec![0]);
        assert_eq!(character.get_item_from_inventory(card_index).unwrap().amount, 1);
        assert_eq!(character.get_item_from_inventory(equip_index).unwrap().card0, card_id);
    }

    #[test]
    fn test_remove_single_item_from_inventory_should_return_err_when_slot_empty() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository);
        let mut character = create_character();
        // When
        let result = context
            .inventory_service
            .remove_single_item_from_inventory(context.runtime(), 0, &mut character, false);
        // Then
        assert!(result.is_err());
    }

    #[test]
    fn test_slot_card_should_reject_location_mismatch() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Hydra_Card", 1);
        let equip_index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index,
                equip_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 0);
        assert_eq!(slot_card_result_codes(&context), vec![1]);
    }

    #[test]
    fn test_slot_card_should_reject_equipped_equipment() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Wilow_Card", 1);
        let equip_index = equip_item_from_name(&mut character, "Sunglasses_");
        character.inventory[equip_index].as_mut().unwrap().is_identified = true;
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index,
                equip_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 0);
        assert_eq!(slot_card_result_codes(&context), vec![1]);
    }

    #[test]
    fn test_slot_card_should_reject_same_index() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index: index,
                equip_index: index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 0);
        assert_eq!(slot_card_result_codes(&context), vec![1]);
    }

    #[test]
    fn test_slot_card_should_reject_unidentified_equipment() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each_with_latch(repository.clone(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Wilow_Card", 1);
        let equip_index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        character.inventory[equip_index].as_mut().unwrap().is_identified = false;
        // When
        context.inventory_service.slot_card(
            context.runtime(),
            &mut character,
            CharacterSlotCard {
                char_id,
                card_index,
                equip_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(repository.slot_card_calls.load(Ordering::SeqCst), 0);
        assert_eq!(slot_card_result_codes(&context), vec![1]);
    }

    #[test]
    fn test_equip_item_should_reject_unidentified_or_damaged_item() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let char_id = character.char_id;
        let unidentified_index = add_item_in_inventory(&mut character, "Knife");
        character.inventory[unidentified_index].as_mut().unwrap().is_identified = false;
        let damaged_index = add_item_in_inventory(&mut character, "Knife");
        character.inventory[damaged_index].as_mut().unwrap().is_damaged = true;
        // When
        let unidentified_result = context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: unidentified_index,
            },
        );
        let damaged_result = context.inventory_service.equip_item(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: damaged_index,
            },
        );
        // Then
        assert!(unidentified_result.is_none());
        assert!(damaged_result.is_none());
        assert_eq!(character.get_item_from_inventory(unidentified_index).unwrap().equip, 0);
        assert_eq!(character.get_item_from_inventory(damaged_index).unwrap().equip, 0);
    }

    #[test]
    fn test_character_drop_items_should_drop_valid_amount() {
        // Given
        let repository = Arc::new(RecordingInventoryRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, false, vec![(index, 3, 0)]),
            &map_instance,
        );
        // Then
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 7);
        assert_eq!(*repository.remove_calls.lock().unwrap(), vec![None]);
        assert!(!task_queue.is_empty());
        // When
        context.inventory_service.character_drop_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, false, vec![(index, 7, 0)]),
            &map_instance,
        );
        // Then
        assert!(character.get_item_from_inventory(index).is_none());
    }

    #[test]
    fn test_send_card_composition_list_should_skip_equipped_equipment() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut character = create_character();
        let char_id = character.char_id;
        let card_index = add_items_in_inventory(&mut character, "Wilow_Card", 1);
        let free_index = add_items_in_inventory(&mut character, "Sunglasses_", 1);
        let worn_index = equip_item_from_name(&mut character, "Sunglasses_");
        character.inventory[worn_index].as_mut().unwrap().is_identified = true;
        // When
        context.inventory_service.send_card_composition_list(
            &mut character,
            CharacterEquipItem {
                char_id,
                index: card_index,
            },
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        let packets = context.test_context.get_sent_packet(vec![PacketZcItemCompositionList::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcItemCompositionList);
        assert_eq!(packet.itidlist, vec![free_index as u16]);
    }

    fn new_pickup(item_name: &str, amount: i16) -> InventoryItemModel {
        let mut item = create_inventory_item(item_name, amount);
        item.id = 0;
        item.unique_id = 0;
        item
    }

    #[derive(Default)]
    struct RecordingRepository {
        sent_updates: Mutex<Vec<InventoryItemUpdate>>,
        reply_with_no_rows: bool,
    }

    #[async_trait]
    impl InventoryRepository for RecordingRepository {
        async fn character_inventory_update_add(
            &self,
            inventory_update_items: &[InventoryItemUpdate],
            _buy_cost: Option<i32>,
        ) -> Result<AddedItems, Error> {
            self.sent_updates.lock().unwrap().extend(inventory_update_items.to_vec());
            if self.reply_with_no_rows {
                return Ok(AddedItems { rows: vec![], zeny: None });
            }
            let mut rows = mocked_repository::mocked_inserted_rows(&AtomicI32::new(0), inventory_update_items);
            rows.reverse();
            Ok(AddedItems { rows, zeny: None })
        }
    }

    #[test]
    fn add_items_assigns_repository_ids() {
        // Given
        let repository = Arc::new(RecordingRepository::default());
        let context = before_each(repository.clone());
        let mut character = create_character();
        let add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![new_pickup("Knife", 1), new_pickup("Red_Potion", 3)],
        };
        // When
        context
            .inventory_service
            .add_items_in_inventory(context.runtime(), add_items, &mut character)
            .unwrap();
        // Then
        let sent = repository.sent_updates.lock().unwrap().clone();
        let sent_knife = sent.iter().find(|update| !update.stackable).unwrap();
        let knife = character
            .inventory
            .iter()
            .flatten()
            .find(|item| item.item_id == sent_knife.item_id)
            .unwrap();
        let potion = character.inventory.iter().flatten().find(|item| item.item_id == 501).unwrap();
        assert_eq!(knife.id, mocked_repository::FIRST_MOCKED_INVENTORY_ROW_ID);
        assert_eq!(knife.unique_id, sent_knife.unique_id);
        assert_ne!(knife.unique_id, 0);
        assert_eq!(potion.id, mocked_repository::FIRST_MOCKED_INVENTORY_ROW_ID + 1);
        assert_eq!(potion.unique_id, 0);
    }

    #[test]
    fn add_items_missing_row_schedules_inventory_reload() {
        // Given
        let repository = Arc::new(RecordingRepository {
            reply_with_no_rows: true,
            ..Default::default()
        });
        let context = before_each(repository);
        let mut character = create_character();
        let char_id = character.char_id;
        let add_items = CharacterAddItems {
            char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![new_pickup("Knife", 1)],
        };
        // When
        let result = context
            .inventory_service
            .add_items_in_inventory(context.runtime(), add_items, &mut character);
        // Then
        assert!(result.is_ok());
        assert_eq!(character.inventory.iter().flatten().count(), 1);
        assert_task_queue_contains_event!(context.server_task_queue, GameEvent::CharacterInitInventory(char_id));
    }

    fn queued_events(context: &crate::tests::inventory_service_test::InventoryServiceTestContext) -> Vec<GameEvent> {
        let queue = context.server_task_queue.duplicate();
        let mut events = vec![];
        while let Some(tasks) = queue.pop() {
            events.extend(tasks);
        }
        events
    }

    fn zeny_amounts_sent(context: &crate::tests::inventory_service_test::InventoryServiceTestContext) -> Vec<i32> {
        sent_packets_with_id(context, PacketZcLongParChange::PACKET_ID)
            .iter()
            .map(|packet| cast!(packet, PacketZcLongParChange).amount)
            .collect()
    }

    #[test]
    fn buy_sets_memory_zeny_same_tick() {
        // Given the DB will answer 50000 zeny left after the purchase
        let repository = Arc::new(mocked_repository::MockedRepository {
            stored_zeny: AtomicI32::new(200_000),
            ..Default::default()
        });
        let context = before_each_with_latch(repository, 1000);
        let mut character = create_character();
        character.status.zeny = 200_000;
        // When
        context
            .inventory_service
            .add_items_in_inventory(
                context.runtime(),
                CharacterAddItems {
                    char_id: character.char_id,
                    should_perform_check: false,
                    buy_cost: Some(150_000),
                    items: vec![create_inventory_item("Red_Potion", 1)],
                },
                &mut character,
            )
            .unwrap();
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(300));
        assert_eq!(character.get_zeny(), 50_000);
        assert_eq!(zeny_amounts_sent(&context), vec![50_000]);
        assert!(
            !queued_events(&context)
                .iter()
                .any(|event| matches!(event, GameEvent::CharacterUpdateZeny(_))),
            "zeny must not be re-written through the queue"
        );
    }

    #[test]
    fn sell_sets_memory_zeny_same_tick() {
        // Given the DB will answer 50000 zeny after the sale
        let repository = Arc::new(mocked_repository::MockedRepository {
            stored_zeny: AtomicI32::new(49_000),
            ..Default::default()
        });
        let context = before_each_with_latch(repository, 1000);
        let mut character = create_character();
        character.status.zeny = 49_000;
        let char_id = character.char_id;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        // When
        context.inventory_service.character_sell_items(
            context.runtime(),
            &mut character,
            remove_request(char_id, true, vec![(index, 1, 1000)]),
        );
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(300));
        assert_eq!(character.get_zeny(), 50_000);
        assert_eq!(zeny_amounts_sent(&context), vec![50_000]);
        assert!(
            !queued_events(&context)
                .iter()
                .any(|event| matches!(event, GameEvent::CharacterUpdateZeny(_))),
            "zeny must not be re-written through the queue"
        );
    }

    #[test]
    fn apply_added_items_db_error_keeps_inventory() {
        // Given
        let context = before_each(Arc::new(MockedRepository::default()));
        let mut character = create_character();
        let add_items = CharacterAddItems {
            char_id: character.char_id,
            should_perform_check: false,
            buy_cost: None,
            items: vec![new_pickup("Knife", 1)],
        };
        let pending = context
            .inventory_service
            .prepare_add_items(&character, add_items, AddItemsOrigin::Event)
            .expect("prepared");
        // When
        let result = context
            .inventory_service
            .apply_added_items(&mut character, pending, Err(DbJobError("db down".to_string())));
        // Then
        assert_eq!(result, Err(AddItemFailure::Database));
        assert_eq!(character.inventory.iter().flatten().count(), 0);
    }

    #[test]
    fn empty_removal_is_rejected() {
        // Given
        let context = before_each_with_latch(Arc::new(MockedRepository::default()), 1);
        let character = create_character();
        let char_id = character.char_id;
        // When
        let validation = InventoryService::validate_removal(&character, &remove_request(char_id, false, vec![]));
        let prepared =
            context
                .inventory_service
                .prepare_remove_items(&character, remove_request(char_id, true, vec![]), RemoveItemsOrigin::Sell);
        // Then
        context.test_context.countdown_latch().wait_with_timeout(Duration::from_millis(200));
        assert_eq!(validation, Err(RemovalError::Empty));
        assert!(prepared.is_none());
        assert_eq!(sell_result_codes(&context), vec![1]);
    }
}
