#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::InventoryRepository;
    use crate::server::model::events::persistence_event::InventoryItemUpdate;
    use crate::tests::common::integration_test::before_all;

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
}
