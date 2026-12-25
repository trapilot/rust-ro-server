#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::model::item_model::InventoryItemModel;
    use crate::repository::{InventoryRepository, PgRepository};
    use crate::server::model::events::persistence_event::InventoryItemUpdate;
    use crate::tests::common::integration_test::{before_all, before_all_with_pg_repository};

    const CHAR_ID: i32 = 150000;
    const RED_POTION: i32 = 501;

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
        // Given
        let server = before_all().await;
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
        // Given
        let repository = before_all_with_pg_repository().await;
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
    }
}
