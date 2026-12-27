#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use tokio::runtime::Runtime;

    use crate::repository::model::char_model::CharInsertModel;
    use crate::repository::model::item_model::InventoryItemModel;
    use crate::repository::{CharacterRepository, InventoryRepository, PgRepository};
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{CharacterAddItems, CharacterRemoveItem, CharacterRemoveItems};
    use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate, PersistenceEvent};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::character::inventory_service::InventoryService;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::db_job_helper::{add_items_now, remove_items_now, save_characters_now};
    use crate::tests::common::integration_test::{
        before_all, before_all_with_pg_repository, character_from_model, on_server_runtime, pg_repository, server,
    };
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

    async fn db_zeny(repository: &dyn crate::repository::Repository) -> i32 {
        repository.character_with_id_fetch(CHAR_ID as u32).await.unwrap().zeny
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
                let zeny_before = db_zeny(repository.as_ref()).await;
                let rows_before = potion_rows(repository.as_ref()).await;
                // When
                let result = repository.character_inventory_update_add(&[buy_update(-1)], Some(10)).await;
                // Then
                let zeny_after = db_zeny(repository.as_ref()).await;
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
        add_items_now(
            &service,
            runtime,
            CharacterAddItems {
                char_id: character.char_id,
                should_perform_check: false,
                buy_cost: None,
                items: vec![new_pickup("Knife", 1)],
            },
            &mut character,
        )
        .unwrap();
        let index = character.inventory.iter().position(|item| item.is_some()).unwrap();
        let _ = remove_items_now(&service, runtime, remove_items(index, sell), &mut character);
    }

    #[tokio::test]
    async fn sell_item_added_this_session_removes_db_row() {
        // Given
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[KNIFE]));
            let zeny_before = runtime.block_on(db_zeny(repository.as_ref()));
            // When
            pick_up_knife_then_remove(repository.clone(), runtime, true);
            // Then
            assert_eq!(
                runtime.block_on(count_char_rows(&repository, KNIFE)),
                0,
                "sold knife must leave no DB row"
            );
            let zeny_after = runtime.block_on(db_zeny(repository.as_ref()));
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
            let zeny_before = runtime.block_on(db_zeny(repository.as_ref()));
            // When
            let result =
                runtime.block_on(repository.character_inventory_update_remove(CHAR_ID, &[(2_000_000_000, 1)], Some(KNIFE_SELL_PRICE)));
            // Then
            assert!(result.is_err(), "removing an unknown row must fail");
            assert_eq!(runtime.block_on(db_zeny(repository.as_ref())), zeny_before);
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
            add_items_now(
                &service,
                runtime,
                CharacterAddItems {
                    char_id: character.char_id,
                    should_perform_check: false,
                    buy_cost: None,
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
                .block_on(repository.character_inventory_update_add(&[stackable_update(RED_POTION, 2)], None))
                .unwrap()
                .rows;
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
                    None,
                ))
                .unwrap()
                .rows;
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

    async fn db_potion_amount(repository: &PgRepository) -> i16 {
        sqlx::query_scalar("SELECT COALESCE(SUM(amount), 0)::int2 FROM inventory WHERE char_id = $1 AND nameid = $2")
            .bind(CHAR_ID)
            .bind(RED_POTION)
            .fetch_one(&repository.pool)
            .await
            .unwrap()
    }

    fn memory_potion_amount(character: &crate::server::state::character::Character) -> i16 {
        character
            .inventory
            .iter()
            .flatten()
            .filter(|item| item.item_id == RED_POTION)
            .map(|item| item.amount)
            .sum()
    }

    fn drop_amount(index: usize, amount: i16) -> CharacterRemoveItems {
        CharacterRemoveItems {
            char_id: CHAR_ID as u32,
            sell: false,
            items: vec![CharacterRemoveItem {
                char_id: CHAR_ID as u32,
                index,
                amount,
                price: 0,
            }],
            notify_client: false,
        }
    }

    fn pick_up_potions(
        service: &InventoryService,
        runtime: &Runtime,
        character: &mut crate::server::state::character::Character,
        amount: i16,
    ) {
        add_items_now(
            &service,
            runtime,
            CharacterAddItems {
                char_id: character.char_id,
                should_perform_check: false,
                buy_cost: None,
                items: vec![new_pickup("Red_Potion", amount)],
            },
            character,
        )
        .unwrap();
    }

    fn use_one_in_memory(character: &mut crate::server::state::character::Character, index: usize) -> DeleteItems {
        let item_inventory_id = character.get_item_from_inventory(index).unwrap().id;
        character.del_item_from_inventory(index, 1);
        DeleteItems {
            char_id: CHAR_ID,
            item_inventory_id,
            consumed: 1,
        }
    }

    #[tokio::test]
    async fn use_then_drop_keeps_db_equal_memory() {
        // Given 10 potions in DB and memory
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[RED_POTION]));
            let (service, _receivers) = service_with_repository(repository.clone());
            let mut character = create_character();
            pick_up_potions(&service, runtime, &mut character, 10);
            let index = character.inventory.iter().position(|item| item.is_some()).unwrap();
            // When one is used (write still queued), 4 are dropped, then the queued use is written
            let pending_use = use_one_in_memory(&mut character, index);
            let _ = remove_items_now(&service, runtime, drop_amount(index, 4), &mut character);
            runtime.block_on(repository.character_inventory_consume(pending_use)).unwrap();
            // Then
            assert_eq!(memory_potion_amount(&character), 5);
            assert_eq!(runtime.block_on(db_potion_amount(&repository)), 5, "DB must equal memory");
        });
    }

    #[tokio::test]
    async fn use_then_pickup_keeps_db_equal_memory() {
        // Given 10 potions in DB and memory
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[RED_POTION]));
            let (service, _receivers) = service_with_repository(repository.clone());
            let mut character = create_character();
            pick_up_potions(&service, runtime, &mut character, 10);
            let index = character.inventory.iter().position(|item| item.is_some()).unwrap();
            // When one is used (write still queued), 5 are picked up, then the queued use is written
            let pending_use = use_one_in_memory(&mut character, index);
            pick_up_potions(&service, runtime, &mut character, 5);
            runtime.block_on(repository.character_inventory_consume(pending_use)).unwrap();
            // Then
            assert_eq!(memory_potion_amount(&character), 14);
            assert_eq!(runtime.block_on(db_potion_amount(&repository)), 14, "DB must equal memory");
        });
    }

    const THROWAWAY_ACCOUNT_ID: i32 = 2_000_000;

    fn throwaway_char(char_num: i16, name: &str, zeny: i32) -> CharInsertModel {
        CharInsertModel {
            account_id: THROWAWAY_ACCOUNT_ID,
            char_num,
            name: name.to_string(),
            class: 0,
            base_level: 1,
            job_level: 1,
            zeny,
            status_point: 0,
            skill_point: 0,
            str: 1,
            agi: 1,
            vit: 1,
            int: 1,
            dex: 1,
            luk: 1,
            max_hp: 40,
            hp: 40,
            max_sp: 11,
            sp: 11,
            hair: 1,
            hair_color: 0,
            last_map: "prontera".to_string(),
            last_x: 1,
            last_y: 2,
            save_map: "prontera".to_string(),
            save_x: 1,
            save_y: 2,
            sex: "M".to_string(),
            inventory_slots: 100,
        }
    }

    #[tokio::test]
    async fn buy_then_immediate_logout_keeps_zeny_spent() {
        // Given a character with 1000 zeny
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let server = server();
            let _ = runtime.block_on(repository.character_insert(&throwaway_char(7, "BuyLogout", 1000)));
            let char_model = runtime
                .block_on(repository.character_fetch(THROWAWAY_ACCOUNT_ID as u32, 7))
                .unwrap();
            let skills = runtime.block_on(repository.character_skills(char_model.char_id as u32)).unwrap();
            let mut character = character_from_model(&server, &char_model, skills);
            let (service, _receivers) = service_with_repository(repository.clone());
            // When a purchase costing 300 is followed immediately by the logout save
            add_items_now(
                &service,
                runtime,
                CharacterAddItems {
                    char_id: character.char_id,
                    should_perform_check: false,
                    buy_cost: Some(300),
                    items: vec![new_pickup("Red_Potion", 1)],
                },
                &mut character,
            )
            .unwrap();
            save_characters_now(server.character_service(), &runtime, &[&character]).unwrap();
            let saved = runtime
                .block_on(repository.character_with_id_fetch(char_model.char_id as u32))
                .unwrap();
            runtime.block_on(repository.character_delete(char_model.char_id as u32)).unwrap();
            // Then
            assert_eq!(character.get_zeny(), 700, "memory zeny");
            assert_eq!(saved.zeny, 700, "DB zeny must equal memory");
        });
    }

    async fn give_potion_to_other_char(repository: &PgRepository, char_num: i16, name: &str) -> (i32, InventoryItemModel) {
        let _ = repository.character_insert(&throwaway_char(char_num, name, 0)).await;
        let other_char_id = repository
            .character_fetch(THROWAWAY_ACCOUNT_ID as u32, char_num as u8)
            .await
            .unwrap()
            .char_id;
        sqlx::query("DELETE FROM inventory WHERE char_id = $1")
            .bind(other_char_id)
            .execute(&repository.pool)
            .await
            .unwrap();
        let update = InventoryItemUpdate {
            char_id: other_char_id,
            ..stackable_update(RED_POTION, 5)
        };
        repository.character_inventory_update_add(&[update], None).await.unwrap();
        let row = repository.character_inventory_fetch(other_char_id).await.unwrap().remove(0);
        (other_char_id, row)
    }

    #[tokio::test]
    async fn remove_is_scoped_to_char() {
        // Given a row owned by another character
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let (other_char_id, other_row) = runtime.block_on(give_potion_to_other_char(&repository, 6, "ScopeRemove"));
            // When this character removes the other character's row id
            let result = runtime.block_on(repository.character_inventory_update_remove(CHAR_ID, &[(other_row.id, 5)], None));
            let after = runtime.block_on(repository.character_inventory_fetch(other_char_id)).unwrap();
            runtime.block_on(repository.character_delete(other_char_id as u32)).unwrap();
            // Then
            assert!(result.is_err(), "removing a row of another character must fail");
            assert_eq!(after.iter().map(|row| row.amount).collect::<Vec<_>>(), vec![5]);
        });
    }

    #[tokio::test]
    async fn wearable_update_is_scoped_to_char() {
        // Given a row owned by another character
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let (other_char_id, mut other_row) = runtime.block_on(give_potion_to_other_char(&repository, 5, "ScopeWear"));
            // When this character equips the other character's row id
            other_row.equip = 32;
            let _ = runtime.block_on(repository.character_inventory_wearable_item_update(CHAR_ID, vec![other_row]));
            let after = runtime.block_on(repository.character_inventory_fetch(other_char_id)).unwrap();
            runtime.block_on(repository.character_delete(other_char_id as u32)).unwrap();
            // Then
            assert_eq!(after.iter().map(|row| row.equip).collect::<Vec<_>>(), vec![0]);
        });
    }

    async fn throwaway_char_id(repository: &PgRepository, char_num: i16, name: &str, zeny: i32) -> i32 {
        let _ = repository.character_insert(&throwaway_char(char_num, name, zeny)).await;
        repository
            .character_fetch(THROWAWAY_ACCOUNT_ID as u32, char_num as u8)
            .await
            .unwrap()
            .char_id
    }

    async fn zeny_of(repository: &PgRepository, char_id: i32) -> i32 {
        repository.character_with_id_fetch(char_id as u32).await.unwrap().zeny
    }

    fn update_for(char_id: i32, item_id: i32, amount: i16) -> InventoryItemUpdate {
        InventoryItemUpdate {
            char_id,
            ..stackable_update(item_id, amount)
        }
    }

    #[tokio::test]
    async fn consume_last_unit_deletes_row() {
        // Given a stack of 1
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[RED_POTION]));
            let row = runtime
                .block_on(repository.character_inventory_update_add(&[stackable_update(RED_POTION, 1)], None))
                .unwrap()
                .rows[0];
            // When
            let result = runtime.block_on(repository.character_inventory_consume(DeleteItems {
                char_id: CHAR_ID,
                item_inventory_id: row.id,
                consumed: 1,
            }));
            // Then
            assert!(result.is_ok());
            assert_eq!(runtime.block_on(count_char_rows(&repository, RED_POTION)), 0);
        });
    }

    #[tokio::test]
    async fn consume_more_than_stack_is_noop() {
        // Given a stack of 3
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let _exclusive = exclusive_char_inventory();
            runtime.block_on(delete_char_rows(&repository, &[RED_POTION]));
            let row = runtime
                .block_on(repository.character_inventory_update_add(&[stackable_update(RED_POTION, 3)], None))
                .unwrap()
                .rows[0];
            // When 5 are consumed
            let result = runtime.block_on(repository.character_inventory_consume(DeleteItems {
                char_id: CHAR_ID,
                item_inventory_id: row.id,
                consumed: 5,
            }));
            // Then
            assert!(result.is_ok());
            assert_eq!(runtime.block_on(db_potion_amount(&repository)), 3);
        });
    }

    #[tokio::test]
    async fn buy_charges_given_cost_and_returns_zeny() {
        // Given 200000 zeny
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let char_id = runtime.block_on(throwaway_char_id(&repository, 4, "BuyCost", 200_000));
            // When buying with a cost of 150000
            let added = runtime.block_on(repository.character_inventory_update_add(&[update_for(char_id, RED_POTION, 1)], Some(150_000)));
            let zeny = runtime.block_on(zeny_of(&repository, char_id));
            runtime.block_on(repository.character_delete(char_id as u32)).unwrap();
            // Then
            assert_eq!(added.unwrap().zeny, Some(50_000));
            assert_eq!(zeny, 50_000);
        });
    }

    #[tokio::test]
    async fn buy_without_enough_zeny_rolls_back() {
        // Given 100 zeny
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let char_id = runtime.block_on(throwaway_char_id(&repository, 3, "BuyPoor", 100));
            // When buying with a cost of 150000
            let result = runtime.block_on(repository.character_inventory_update_add(&[update_for(char_id, RED_POTION, 1)], Some(150_000)));
            let zeny = runtime.block_on(zeny_of(&repository, char_id));
            let rows = runtime.block_on(repository.character_inventory_fetch(char_id)).unwrap().len();
            runtime.block_on(repository.character_delete(char_id as u32)).unwrap();
            // Then
            assert!(result.is_err());
            assert_eq!((zeny, rows), (100, 0));
        });
    }

    const GUILDSMAN_RECRUITER: i32 = 5336;

    #[tokio::test]
    async fn buy_item_without_db_price_uses_shop_price() {
        // Given an item whose item_db price_buy is NULL
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let char_id = runtime.block_on(throwaway_char_id(&repository, 2, "BuyNoDbPrice", 100_000));
            // When buying at the shop price
            let added =
                runtime.block_on(repository.character_inventory_update_add(&[update_for(char_id, GUILDSMAN_RECRUITER, 1)], Some(50_000)));
            runtime.block_on(repository.character_delete(char_id as u32)).unwrap();
            // Then
            assert_eq!(added.unwrap().zeny, Some(50_000));
        });
    }

    #[tokio::test]
    async fn logout_save_does_not_write_zeny() {
        // Given DB zeny 500 and memory zeny 900
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let server = server();
            let char_id = runtime.block_on(throwaway_char_id(&repository, 1, "LogoutZeny", 500));
            let char_model = runtime
                .block_on(repository.character_fetch(THROWAWAY_ACCOUNT_ID as u32, 1))
                .unwrap();
            let skills = runtime.block_on(repository.character_skills(char_id as u32)).unwrap();
            let mut character = character_from_model(&server, &char_model, skills);
            character.status.zeny = 900;
            // When the logout save runs
            save_characters_now(server.character_service(), &runtime, &[&character]).unwrap();
            let zeny = runtime.block_on(zeny_of(&repository, char_id));
            runtime.block_on(repository.character_delete(char_id as u32)).unwrap();
            // Then
            assert_eq!(zeny, 500);
        });
    }

    #[tokio::test]
    async fn update_remove_refuses_negative_zeny() {
        // Given 100 zeny and one Red_Potion cell
        let repository = before_all_with_pg_repository().await;
        on_server_runtime(move |runtime| {
            let char_id = runtime.block_on(throwaway_char_id(&repository, 8, "SkillCostPoor", 100));
            let row = runtime
                .block_on(repository.character_inventory_update_add(&[update_for(char_id, RED_POTION, 1)], None))
                .unwrap()
                .rows[0];
            // When the removal would take 500 zeny
            let refused = runtime.block_on(repository.character_inventory_update_remove(char_id, &[(row.id, 1)], Some(-500)));
            let zeny_after_refusal = runtime.block_on(zeny_of(&repository, char_id));
            let rows_after_refusal = runtime.block_on(repository.character_inventory_fetch(char_id)).unwrap().len();
            let exact = runtime.block_on(repository.character_inventory_update_remove(char_id, &[], Some(-100)));
            runtime.block_on(repository.character_delete(char_id as u32)).unwrap();
            // Then nothing changed on refusal, and spending exactly the balance is allowed
            assert!(refused.is_err());
            assert_eq!((zeny_after_refusal, rows_after_refusal), (100, 1));
            assert_eq!(exact.unwrap(), Some(0));
        });
    }
}
