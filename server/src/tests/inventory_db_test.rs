#![cfg(feature = "integration_tests")]

use std::sync::atomic::{AtomicI32, Ordering};

use sqlx::{Executor, Row};

use crate::repository::model::item_model::InventoryItemModel;
use crate::repository::{CharacterRepository, InventoryRepository};
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::events::inventory_tx::InsertedInventoryRow;
use crate::server::model::events::persistence_event::InventoryItemUpdate;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common::integration_test::{before_all, pg_repository, server};

async fn on_server_runtime<F: std::future::Future<Output = ()> + Send + 'static>(future: F) {
    if let Err(e) = server().runtime().spawn(future).await {
        std::panic::resume_unwind(e.into_panic());
    }
}

async fn align_inventory_sequence_with_seed() {
    static ALIGNED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    ALIGNED
        .get_or_init(|| async {
            pg_repository()
                .pool
                .execute("SELECT setval('ragnarok.inventory_id_seq', (SELECT max(id) FROM ragnarok.inventory) + 1000)")
                .await
                .unwrap();
        })
        .await;
}

async fn seed_character(zeny: i32) -> i32 {
    align_inventory_sequence_with_seed().await;
    static NEXT_CHAR_ID: AtomicI32 = AtomicI32::new(0);
    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as i32
        % 100_000;
    let char_id = 7_000_000 + run * 10 + NEXT_CHAR_ID.fetch_add(1, Ordering::SeqCst);
    pg_repository()
        .pool
        .execute(
            sqlx::query(
                "INSERT INTO ragnarok.\"char\" (char_id, account_id, char_num, name, zeny, sex) VALUES ($1, 2000000, 9, $2, $3, 'M')",
            )
            .bind(char_id)
            .bind(format!("s6_{char_id}"))
            .bind(zeny),
        )
        .await
        .unwrap();
    char_id
}

async fn zeny_of(char_id: i32) -> i32 {
    pg_repository().character_zeny_fetch(char_id as u32).await.unwrap()
}

fn item_id(name: &str) -> i32 {
    GlobalConfigService::instance().get_item_id_from_name(name) as i32
}

fn stackable(char_id: i32, name: &str, amount: i16) -> InventoryItemUpdate {
    InventoryItemUpdate {
        item_id: item_id(name),
        char_id,
        unique_id: 0,
        amount,
        identified: true,
        stackable: true,
    }
}

fn unique(char_id: i32, name: &str, unique_id: i64) -> InventoryItemUpdate {
    InventoryItemUpdate {
        item_id: item_id(name),
        char_id,
        unique_id,
        amount: 1,
        identified: true,
        stackable: false,
    }
}

async fn bag(char_id: i32) -> Vec<InventoryItemModel> {
    pg_repository().character_inventory_fetch(char_id).await.unwrap()
}

fn row_of(rows: &[InsertedInventoryRow], name: &str) -> InsertedInventoryRow {
    *rows.iter().find(|row| row.item_id == item_id(name)).unwrap()
}

fn removal(
    char_id: i32,
    model: &InventoryItemModel,
    removed: i16,
    remaining: i16,
    price: i32,
) -> (InventoryItemModel, CharacterRemoveItem) {
    let mut after = model.clone();
    after.amount = remaining;
    (
        after,
        CharacterRemoveItem {
            char_id: char_id as u32,
            index: 0,
            amount: removed,
            price,
        },
    )
}

#[tokio::test]
async fn s6_db_sell_new_item_no_dupe() {
    before_all().await;
    on_server_runtime(async move {
        // Given a knife that was just added: its row id only exists in the database
        let repository = pg_repository();
        let char_id = seed_character(100).await;
        let rows = repository
            .character_inventory_update_add(&[unique(char_id, "Knife", 424_242)], None)
            .await
            .unwrap();
        let knife_row = row_of(&rows, "Knife");
        assert!(knife_row.id > 0);
        assert_eq!(knife_row.unique_id, 424_242);
        // When it is sold using the row id returned by the add
        let mut knife = bag(char_id)
            .await
            .into_iter()
            .find(|item| item.item_id == item_id("Knife"))
            .unwrap();
        assert_eq!(knife.id, knife_row.id);
        knife.id = knife_row.id;
        repository
            .character_inventory_update_remove(&vec![removal(char_id, &knife, 1, 0, 10)], Some((110, char_id)))
            .await
            .unwrap();
        // Then the row is gone from the database and the zeny is the one handed over
        assert!(bag(char_id).await.is_empty());
        assert_eq!(zeny_of(char_id).await, 110);
    })
    .await;
}

#[tokio::test]
async fn s6_db_add_returns_rows_and_sets_zeny() {
    before_all().await;
    on_server_runtime(async move {
        // Given a buyer
        let repository = pg_repository();
        let char_id = seed_character(1000).await;
        // When adding a stackable, a duplicate of it and two unique pieces in one
        // transaction with the new zeny
        let rows = repository
            .character_inventory_update_add(
                &[
                    stackable(char_id, "Red_Potion", 2),
                    stackable(char_id, "Red_Potion", 3),
                    unique(char_id, "Knife", 111),
                    unique(char_id, "Knife", 222),
                ],
                Some((640, char_id)),
            )
            .await
            .unwrap();
        // Then every row id is returned, stackables by item id and unique pieces by
        // unique id, and zeny is the given value
        let potion_rows: Vec<_> = rows.iter().filter(|row| row.item_id == item_id("Red_Potion")).collect();
        assert!(!potion_rows.is_empty() && potion_rows.iter().all(|row| row.id == potion_rows[0].id));
        let knife_rows: Vec<_> = rows.iter().filter(|row| row.item_id == item_id("Knife")).collect();
        assert_eq!(knife_rows.len(), 2);
        assert_ne!(knife_rows[0].id, knife_rows[1].id);
        assert_eq!(
            knife_rows
                .iter()
                .map(|row| row.unique_id)
                .collect::<std::collections::BTreeSet<_>>(),
            [111, 222].into()
        );
        assert_eq!(zeny_of(char_id).await, 640);
        let stored = bag(char_id).await;
        assert_eq!(
            stored.iter().find(|item| item.item_id == item_id("Red_Potion")).unwrap().amount,
            5
        );
        // And a failing batch leaves the previous zeny untouched
        let bad = repository
            .character_inventory_update_add(&[unique(char_id, "Knife", 111)], Some((1, char_id)))
            .await;
        assert!(bad.is_err());
        assert_eq!(zeny_of(char_id).await, 640);
        let _ = repository.pool.fetch_one(sqlx::query("SELECT 1")).await.unwrap().get::<i32, _>(0);
    })
    .await;
}

#[tokio::test]
async fn s6_db_relogin_after_sell_consistent() {
    before_all().await;
    on_server_runtime(async move {
        // Given five potions and a knife bought and then partly sold
        let repository = pg_repository();
        let char_id = seed_character(1000).await;
        let rows = repository
            .character_inventory_update_add(
                &[stackable(char_id, "Red_Potion", 5), unique(char_id, "Knife", 99_001)],
                Some((900, char_id)),
            )
            .await
            .unwrap();
        let potion_row = row_of(&rows, "Red_Potion");
        let current_bag = bag(char_id).await;
        let potions = current_bag.iter().find(|item| item.item_id == item_id("Red_Potion")).unwrap();
        let knife = current_bag.iter().find(|item| item.item_id == item_id("Knife")).unwrap();
        repository
            .character_inventory_update_remove(
                &vec![removal(char_id, potions, 2, 3, 30), removal(char_id, knife, 1, 0, 40)],
                Some((1000, char_id)),
            )
            .await
            .unwrap();
        // When the character logs in again, the bag read from the database
        let after_relogin = bag(char_id).await;
        // Then it matches what the server held in memory
        assert_eq!(after_relogin.len(), 1);
        assert_eq!(after_relogin[0].item_id, item_id("Red_Potion"));
        assert_eq!(after_relogin[0].amount, 3);
        assert_eq!(after_relogin[0].id, potion_row.id);
        assert_eq!(zeny_of(char_id).await, 1000);
        // And adding potions again merges into the same row, even twice in one batch
        let rows = repository
            .character_inventory_update_add(
                &[stackable(char_id, "Red_Potion", 1), stackable(char_id, "Red_Potion", 1)],
                None,
            )
            .await
            .unwrap();
        assert!(rows.iter().all(|row| row.id == potion_row.id));
        let merged = bag(char_id).await;
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].amount, 5);
    })
    .await;
}
