#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use tokio::runtime::Runtime;

    use crate::repository::model::item_model::InventoryItemModel;
    use crate::repository::{CharacterRepository, InventoryRepository, PgRepository};
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{CharacterAddItems, CharacterRemoveItem, CharacterRemoveItems};
    use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate, PersistenceEvent};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::character::inventory_service::InventoryService;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::integration_test::{before_all, before_all_with_pg_repository, on_server_runtime, pg_repository, server};
    use crate::tests::common::item_helper::create_inventory_item;

    const CHAR_ID: i32 = 150000;
    const RED_POTION: i32 = 501;

    static CHAR_INVENTORY: Mutex<()> = Mutex::new(());

    fn exclusive_char_inventory() -> MutexGuard<'static, ()> {
        CHAR_INVENTORY.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn buy_update(amount: i16) -> InventoryItemUpdate {
        InventoryItemUpdate {
            item_id: RED_POTION,
            char_id: CHAR_ID,
            unique_id: 0,
            amount,
            identified: true,
            stackable: true,
        }
    }

    async fn potion_rows(repository: &dyn crate::repository::Repository) -> usize {
        repository
            .character_inventory_fetch(CHAR_ID)
            .await
            .unwrap()
            .iter()
            .filter(|item| item.item_id == RED_POTION)
            .count()
    }

    #[tokio::test]
    async fn character_inventory_update_add_should_rollback_negative_buy() {
        before_all().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(async move {
                // Given
                let server = server();
                let repository = &server.repository;
                let zeny_before = repository.character_zeny_fetch(CHAR_ID as u32).await.unwrap();
                let rows_before = potion_rows(repository.as_ref()).await;
                // When
                let result = repository.character_inventory_update_add(&[buy_update(-1)], true).await;
                // Then
                let zeny_after = repository.character_zeny_fetch(CHAR_ID as u32).await.unwrap();
                let rows_after = potion_rows(repository.as_ref()).await;
                assert!(result.is_err(), "a negative buy must be rejected");
                assert_eq!(zeny_after, zeny_before, "zeny must not change");
                assert_eq!(rows_after, rows_before, "no inventory row must be created");
            })
        });
    }

    const SLOT_CHAR_ID: i32 = 910_002;
    const CARD_ID: i32 = 4010;
    const SUNGLASSES_ID: i32 = 4011;
    const CARD_ROW_ID: i32 = 910_101;
    const SUNGLASSES_ROW_IDS: [i32; 2] = [910_201, 910_202];

    async fn reset_inventory(repository: &PgRepository, card_amount: i16, sunglasses_card0: [i16; 2]) {
        sqlx::query("DELETE FROM inventory WHERE char_id = $1")
            .bind(SLOT_CHAR_ID)
            .execute(&repository.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory (id, char_id, nameid, amount, identified) VALUES ($1, $2, $3, $4, true)")
            .bind(CARD_ROW_ID)
            .bind(SLOT_CHAR_ID)
            .bind(CARD_ID)
            .bind(card_amount)
            .execute(&repository.pool)
            .await
            .unwrap();
        for (row_id, card0) in SUNGLASSES_ROW_IDS.into_iter().zip(sunglasses_card0) {
            sqlx::query(
                "INSERT INTO inventory (id, char_id, nameid, amount, identified, card0, unique_id) VALUES ($1, $2, $3, 1, true, $4, $1)",
            )
            .bind(row_id)
            .bind(SLOT_CHAR_ID)
            .bind(SUNGLASSES_ID)
            .bind(card0)
            .execute(&repository.pool)
            .await
            .unwrap();
        }
    }

    async fn row(repository: &PgRepository, row_id: i32) -> Option<InventoryItemModel> {
        repository
            .character_inventory_fetch(SLOT_CHAR_ID)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.id == row_id)
    }

    #[tokio::test]
    async fn character_slot_card_should_consume_card_in_same_transaction() {
        before_all().await;
        on_server_runtime(move |runtime| {
            runtime.block_on(async move {
                // Given
                let repository = pg_repository();
                reset_inventory(&repository, 2, [0, 0]).await;
                let card = row(&repository, CARD_ROW_ID).await.unwrap();
                let sunglasses = row(&repository, SUNGLASSES_ROW_IDS[0]).await.unwrap();

                // When a stack of 2 cards is slotted
                let slot = repository.character_slot_card(SLOT_CHAR_ID, &card, &sunglasses).await.unwrap();

                // Then
                assert_eq!(slot, 0);
                assert_eq!(row(&repository, CARD_ROW_ID).await.unwrap().amount, 1);
                assert_eq!(row(&repository, SUNGLASSES_ROW_IDS[0]).await.unwrap().card0, CARD_ID as i16);

                // When the last card of the stack is slotted
                let card = row(&repository, CARD_ROW_ID).await.unwrap();
                let sunglasses = row(&repository, SUNGLASSES_ROW_IDS[1]).await.unwrap();
                repository.character_slot_card(SLOT_CHAR_ID, &card, &sunglasses).await.unwrap();

                // Then
                assert!(row(&repository, CARD_ROW_ID).await.is_none());

                // Given equipment without free slot
                reset_inventory(&repository, 1, [0, 0]).await;
                sqlx::query("UPDATE inventory SET card0 = $2, card1 = $2, card2 = $2, card3 = $2 WHERE id = $1")
                    .bind(SUNGLASSES_ROW_IDS[0])
                    .bind(CARD_ID as i16)
                    .execute(&repository.pool)
                    .await
                    .unwrap();
                let card = row(&repository, CARD_ROW_ID).await.unwrap();
                let full_sunglasses = row(&repository, SUNGLASSES_ROW_IDS[0]).await.unwrap();

                // When
                let result = repository.character_slot_card(SLOT_CHAR_ID, &card, &full_sunglasses).await;

                // Then
                assert!(result.is_err());
                assert_eq!(row(&repository, CARD_ROW_ID).await.unwrap().amount, 1);

                sqlx::query("DELETE FROM inventory WHERE char_id = $1")
                    .bind(SLOT_CHAR_ID)
                    .execute(&repository.pool)
                    .await
                    .unwrap();
            })
        });
    }

    const KNIFE: i32 = 1201;
    const YELLOW_POTION: i32 = 503;
    const KNIFE_SELL_PRICE: i32 = 50;

    fn service_with_repository(repository: Arc<PgRepository>) -> (InventoryService, Vec<Box<dyn std::any::Any>>) {
        let (notification_sender, notification_receiver) = sync_channel::<Notification>(1024);
        let (persistence_sender, persistence_receiver) = sync_channel::<PersistenceEvent>(1024);
        let service = InventoryService::new(
            notification_sender,
            persistence_sender,
            repository,
            GlobalConfigService::instance(),
            Arc::new(TasksQueue::new()),
        );
        (service, vec![Box::new(notification_receiver), Box::new(persistence_receiver)])
    }

    async fn delete_char_rows(repository: &PgRepository, item_ids: &[i32]) {
        sqlx::query("DELETE FROM inventory WHERE char_id = $1 AND nameid = ANY($2)")
            .bind(CHAR_ID)
            .bind(item_ids)
            .execute(&repository.pool)
            .await
            .unwrap();
    }

    async fn count_char_rows(repository: &PgRepository, item_id: i32) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM inventory WHERE char_id = $1 AND nameid = $2")
            .bind(CHAR_ID)
            .bind(item_id)
            .fetch_one(&repository.pool)
            .await
            .unwrap()
    }

    fn new_pickup(item_name: &str, amount: i16) -> InventoryItemModel {
        let mut item = create_inventory_item(item_name, amount);
        item.id = 0;
        item.unique_id = 0;
        item
    }

    fn remove_items(index: usize, sell: bool) -> CharacterRemoveItems {
        CharacterRemoveItems {
            char_id: CHAR_ID as u32,
            sell,
            items: vec![CharacterRemoveItem {
                char_id: CHAR_ID as u32,
                index,
                amount: 1,
                price: if sell { KNIFE_SELL_PRICE } else { 0 },
            }],
            notify_client: false,
        }
    }

    fn pick_up_knife_then_remove(repository: Arc<PgRepository>, runtime: &Runtime, sell: bool) {
        let (service, _receivers) = service_with_repository(repository);
        let mut character = create_character();
        service
            .add_items_in_inventory(
                runtime,
                CharacterAddItems {
                    char_id: character.char_id,
                    should_perform_check: false,
                    buy: false,
                    items: vec![new_pickup("Knife", 1)],
                },
                &mut character,
            )
            .unwrap();
        let index = character.inventory.iter().position(|item| item.is_some()).unwrap();
        let _ = service.remove_item_from_inventory(runtime, remove_items(index, sell), &mut character);
    }

    #[tokio::test]
    async fn sell_item_added_this_session_removes_db_row() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[KNIFE]));
            let zeny_before = runtime.block_on(repository.character_zeny_fetch(CHAR_ID as u32)).unwrap();
            // When
            pick_up_knife_then_remove(repository.clone(), runtime, true);
            // Then
            assert_eq!(
                runtime.block_on(count_char_rows(&repository, KNIFE)),
                0,
                "sold knife must leave no DB row"
            );
            let zeny_after = runtime.block_on(repository.character_zeny_fetch(CHAR_ID as u32)).unwrap();
            assert_eq!(zeny_after, zeny_before + KNIFE_SELL_PRICE);
        });
    }

    #[tokio::test]
    async fn drop_item_added_this_session_removes_db_row() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[KNIFE]));
            // When
            pick_up_knife_then_remove(repository.clone(), runtime, false);
            // Then
            assert_eq!(
                runtime.block_on(count_char_rows(&repository, KNIFE)),
                0,
                "dropped knife must leave no DB row"
            );
        });
    }

    #[tokio::test]
    async fn update_remove_with_unknown_row_rolls_back_zeny() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            let zeny_before = runtime.block_on(repository.character_zeny_fetch(CHAR_ID as u32)).unwrap();
            let mut unknown = create_inventory_item("Knife", 0);
            unknown.id = 2_000_000_000;
            let remove = CharacterRemoveItem {
                char_id: CHAR_ID as u32,
                index: 0,
                amount: 1,
                price: KNIFE_SELL_PRICE,
            };
            // When
            let result = runtime.block_on(repository.character_inventory_update_remove(&vec![(unknown, remove)], Some(KNIFE_SELL_PRICE)));
            // Then
            assert!(result.is_err(), "removing an unknown row must fail");
            assert_eq!(
                runtime.block_on(repository.character_zeny_fetch(CHAR_ID as u32)).unwrap(),
                zeny_before
            );
        });
    }

    #[tokio::test]
    async fn added_items_carry_db_id_in_memory() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[KNIFE, RED_POTION]));
            let (service, _receivers) = service_with_repository(repository.clone());
            let mut character = create_character();
            // When
            service
                .add_items_in_inventory(
                    runtime,
                    CharacterAddItems {
                        char_id: character.char_id,
                        should_perform_check: false,
                        buy: false,
                        items: vec![new_pickup("Knife", 1), new_pickup("Red_Potion", 1)],
                    },
                    &mut character,
                )
                .unwrap();
            // Then
            let db_rows = runtime.block_on(repository.character_inventory_fetch(CHAR_ID)).unwrap();
            for item_id in [KNIFE, RED_POTION] {
                let in_memory = character.inventory.iter().flatten().find(|item| item.item_id == item_id).unwrap();
                let in_db = db_rows.iter().find(|row| row.item_id == item_id).unwrap();
                assert_ne!(in_memory.id, 0);
                assert_eq!(in_memory.id, in_db.id);
                assert_eq!(in_memory.unique_id, in_db.unique_id);
            }
        });
    }

    fn stackable_update(item_id: i32, amount: i16) -> InventoryItemUpdate {
        InventoryItemUpdate {
            item_id,
            char_id: CHAR_ID,
            unique_id: 0,
            amount,
            identified: true,
            stackable: true,
        }
    }

    #[tokio::test]
    async fn update_add_returns_ids_for_insert_and_conflict() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[RED_POTION, YELLOW_POTION, KNIFE]));
            let existing = runtime
                .block_on(repository.character_inventory_update_add(&[stackable_update(RED_POTION, 2)], false))
                .unwrap();
            let knife = InventoryItemUpdate {
                item_id: KNIFE,
                char_id: CHAR_ID,
                unique_id: 777_001,
                amount: 1,
                identified: true,
                stackable: false,
            };
            // When
            let rows = runtime
                .block_on(repository.character_inventory_update_add(
                    &[stackable_update(RED_POTION, 3), stackable_update(YELLOW_POTION, 4), knife],
                    false,
                ))
                .unwrap();
            // Then
            assert_eq!(rows.len(), 3);
            assert_eq!(existing.len(), 1);
            let potion = rows.iter().find(|row| row.item_id == RED_POTION).unwrap();
            assert_eq!(potion.id, existing[0].id, "conflict must return the existing row id");
            for row in &rows {
                let (item_id, unique_id): (i32, i64) = runtime
                    .block_on(
                        sqlx::query_as("SELECT nameid, unique_id FROM inventory WHERE id = $1")
                            .bind(row.id)
                            .fetch_one(&repository.pool),
                    )
                    .unwrap();
                assert_eq!((item_id, unique_id), (row.item_id, row.unique_id));
            }
            assert_eq!(rows.iter().find(|row| row.item_id == KNIFE).unwrap().unique_id, 777_001);
            let amount: i16 = runtime
                .block_on(
                    sqlx::query_scalar("SELECT amount FROM inventory WHERE id = $1")
                        .bind(potion.id)
                        .fetch_one(&repository.pool),
                )
                .unwrap();
            assert_eq!(amount, 5);
        });
    }

    const DELETE_CHAR_ID: i32 = 910_003;
    const DELETE_ROW_ID: i32 = 910_301;

    async fn clear_delete_rows(repository: &PgRepository) {
        sqlx::query("DELETE FROM inventory WHERE char_id = $1")
            .bind(DELETE_CHAR_ID)
            .execute(&repository.pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn inventory_delete_last_item_and_missing_row_are_ok() {
        before_all().await;
        on_server_runtime(move |runtime| {
            runtime.block_on(async move {
                // Given
                let repository = pg_repository();
                clear_delete_rows(&repository).await;
                sqlx::query("INSERT INTO inventory (id, char_id, nameid, amount, identified) VALUES ($1, $2, $3, 1, true)")
                    .bind(DELETE_ROW_ID)
                    .bind(DELETE_CHAR_ID)
                    .bind(RED_POTION)
                    .execute(&repository.pool)
                    .await
                    .unwrap();
                let delete = || DeleteItems {
                    char_id: DELETE_CHAR_ID,
                    item_inventory_id: DELETE_ROW_ID,
                    unique_id: 0,
                    amount: 0,
                };
                // When
                let first = repository.character_inventory_delete(delete()).await;
                let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory WHERE id = $1")
                    .bind(DELETE_ROW_ID)
                    .fetch_one(&repository.pool)
                    .await
                    .unwrap();
                let second = repository.character_inventory_delete(delete()).await;
                // Then
                clear_delete_rows(&repository).await;
                assert_eq!(first.unwrap().rows_affected(), 1);
                assert_eq!(remaining, 0);
                assert_eq!(second.unwrap().rows_affected(), 0);
            })
        });
    }
}
