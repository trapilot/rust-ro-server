use async_trait::async_trait;
use sqlx::postgres::PgQueryResult;
use sqlx::{Error, Executor, Row};

use crate::repository::model::item_model::InventoryItemModel;
use crate::repository::persistence_error::PersistenceError;
use crate::repository::{InventoryRepository, PgRepository};
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::events::inventory_tx::InsertedInventoryRow;
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate};

#[async_trait]
impl InventoryRepository for PgRepository {
    async fn character_inventory_update_add(
        &self,
        inventory_update_items: &[InventoryItemUpdate],
        zeny: Option<(u32, i32)>,
    ) -> Result<Vec<InsertedInventoryRow>, Error> {
        let mut merged_stackables: Vec<InventoryItemUpdate> = vec![];
        for item in inventory_update_items.iter().filter(|item| item.stackable) {
            match merged_stackables
                .iter_mut()
                .find(|merged| merged.char_id == item.char_id && merged.item_id == item.item_id)
            {
                Some(merged) => {
                    merged.amount = merged
                        .amount
                        .checked_add(item.amount)
                        .ok_or_else(|| PersistenceError::new(format!("Stack of item {} overflows", item.item_id)))?;
                }
                None => merged_stackables.push(*item),
            }
        }
        let not_stackable_items = inventory_update_items.iter().filter(|item| !item.stackable).collect::<Vec<_>>();
        let mut tx = self.pool.begin().await?;
        let mut inserted_rows: Vec<InsertedInventoryRow> = vec![];
        if !merged_stackables.is_empty() {
            let rows = tx
                .fetch_all(
                    sqlx::query(
                        "INSERT INTO inventory (char_id, nameid, amount, identified) (SELECT * FROM UNNEST($1::int4[], $2::int4[], \
                         $3::int2[], $4::bool[])) ON CONFLICT (char_id, nameid, unique_id) DO UPDATE SET amount = inventory.amount + \
                         EXCLUDED.amount RETURNING id, nameid, unique_id",
                    )
                    .bind(merged_stackables.iter().map(|i| i.char_id).collect::<Vec<i32>>())
                    .bind(merged_stackables.iter().map(|i| i.item_id).collect::<Vec<i32>>())
                    .bind(merged_stackables.iter().map(|i| i.amount).collect::<Vec<i16>>())
                    .bind(merged_stackables.iter().map(|i| i.identified).collect::<Vec<bool>>()),
                )
                .await?;
            inserted_rows.extend(rows.iter().map(inserted_row));
        }
        if !not_stackable_items.is_empty() {
            let rows = tx
                .fetch_all(
                    sqlx::query(
                        "INSERT INTO inventory (char_id, nameid, amount, identified, unique_id) (SELECT * FROM UNNEST($1::int4[], \
                         $2::int4[], $3::int2[], $4::bool[], $5::int8[])) RETURNING id, nameid, unique_id",
                    )
                    .bind(not_stackable_items.iter().map(|i| i.char_id).collect::<Vec<i32>>())
                    .bind(not_stackable_items.iter().map(|i| i.item_id).collect::<Vec<i32>>())
                    .bind(not_stackable_items.iter().map(|i| i.amount).collect::<Vec<i16>>())
                    .bind(not_stackable_items.iter().map(|i| i.identified).collect::<Vec<bool>>())
                    .bind(not_stackable_items.iter().map(|i| i.unique_id).collect::<Vec<i64>>()),
                )
                .await?;
            inserted_rows.extend(rows.iter().map(inserted_row));
        }
        if let Some((zeny, char_id)) = zeny {
            update_zeny(&mut tx, zeny, char_id).await?;
        }
        tx.commit().await?;
        Ok(inserted_rows)
    }

    async fn character_inventory_update_remove(
        &self,
        inventory_update_items: &Vec<(InventoryItemModel, CharacterRemoveItem)>,
        zeny: Option<(u32, i32)>,
    ) -> Result<(), Error> {
        let item_to_delete = inventory_update_items
            .iter()
            .filter(|(item, _)| item.amount <= 0)
            .map(|(item, _)| item.id)
            .collect::<Vec<i32>>();
        let item_to_update = inventory_update_items
            .iter()
            .filter(|(item, _)| item.amount > 0)
            .map(|(item, _)| (item.id, item.amount))
            .collect::<Vec<(i32, i16)>>();

        let mut tx = self.pool.begin().await?;
        tx.execute(
            sqlx::query(
                "UPDATE inventory as inv SET amount = new.amount FROM (select unnest($1::int4[]) as id,unnest($2::int2[]) as amount) as \
                 new WHERE inv.id = new.id ",
            )
            .bind(item_to_update.iter().map(|(id, _)| *id).collect::<Vec<i32>>())
            .bind(item_to_update.iter().map(|(_, amount)| *amount).collect::<Vec<i16>>()),
        )
        .await?;
        tx.execute(
            sqlx::query("DELETE FROM inventory as inv WHERE inv.id IN (SELECT * FROM UNNEST($1::int4[])) and inv.equip = 0")
                .bind(item_to_delete),
        )
        .await?;
        if let Some((zeny, char_id)) = zeny {
            update_zeny(&mut tx, zeny, char_id).await?;
        }
        tx.commit().await
    }

    async fn character_inventory_delete(&self, delete_items: DeleteItems) -> Result<PgQueryResult, Error> {
        if delete_items.amount > 0 && delete_items.unique_id == 0 {
            sqlx::query("UPDATE inventory SET amount = $1 WHERE char_id = $2 AND id = $3 ")
                .bind(delete_items.amount)
                .bind(delete_items.char_id)
                .bind(delete_items.item_inventory_id)
                .execute(&self.pool)
                .await
        } else {
            sqlx::query("DELETE FROM inventory WHERE char_id = $1 AND id = $2")
                .bind(delete_items.char_id)
                .bind(delete_items.item_inventory_id)
                .bind(delete_items.unique_id)
                .execute(&self.pool)
                .await
        }
    }

    async fn character_inventory_fetch(&self, char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
        sqlx::query_as(
            "SELECT inv.id, inv.unique_id, inv.nameid, inv.amount, inv.damaged, inv.refine, inv.identified, inv.equip, item.name_english, \
             item.type, item.weight, inv.card0, inv.card1, inv.card2, inv.card3
                            FROM inventory inv JOIN item_db item ON inv.nameid = item.id where inv.char_id = $1",
        )
        .bind(char_id)
        .fetch_all(&self.pool)
        .await
    }

    async fn character_inventory_wearable_item_update(&self, items: Vec<InventoryItemModel>) -> Result<PgQueryResult, Error> {
        sqlx::query(
            "UPDATE inventory as inv SET equip = new.equip FROM (select unnest($1::int4[]) as id,unnest($2::int4[]) as equip) as new \
             WHERE inv.id = new.id",
        )
        .bind(items.iter().map(|i| i.id).collect::<Vec<i32>>())
        .bind(items.iter().map(|i| i.equip).collect::<Vec<i32>>())
        .execute(&self.pool)
        .await
    }

    async fn character_slot_card(
        &self,
        char_id: i32,
        card_inventory_item: &InventoryItemModel,
        equipment_inventory_item: &InventoryItemModel,
    ) -> Result<i32, Error> {
        let mut tx = self.pool.begin().await?;

        // Try to find an empty card slot and update it, returning which slot was
        // updated
        let updated_slot = tx.fetch_optional(
            sqlx::query(r#"
                 WITH old_values AS (
                      SELECT card0 as old_card0, card1 as old_card1, card2 as old_card2, card3 as old_card3
                      FROM inventory
                      WHERE id = $2 AND char_id = $3
                  )
                  UPDATE inventory
                  SET card0 = CASE WHEN card0 = 0 THEN $1 ELSE card0 END,
                      card1 = CASE WHEN card0 != 0  AND card1 = 0  THEN $1 ELSE card1 END,
                      card2 = CASE WHEN card0 != 0  AND card1 != 0  AND card2 = 0  THEN $1 ELSE card2 END,
                      card3 = CASE WHEN card0 != 0  AND card1 != 0  AND card2 != 0  AND card3 = 0  THEN $1 ELSE card3 END
                  FROM old_values
                  WHERE inventory.id = $2 AND inventory.char_id = $3
                  AND (inventory.card0 = 0  OR inventory.card1 = 0  OR inventory.card2 = 0 OR inventory.card3 = 0)
                  RETURNING
                      CASE
                          WHEN old_values.old_card0 = 0 AND inventory.card0 = $1 THEN 0
                          WHEN old_values.old_card0 != 0 AND old_values.old_card1 = 0 AND inventory.card1 = $1 THEN 1
                          WHEN old_values.old_card0 != 0 AND old_values.old_card1 != 0 AND old_values.old_card2 = 0 AND inventory.card2 = $1 THEN 2
                          WHEN old_values.old_card0 != 0 AND old_values.old_card1 != 0 AND old_values.old_card2 != 0 AND old_values.old_card3 = 0 AND inventory.card3 = $1 THEN 3
                          ELSE -1
                      END as slot_index
            "#)
                .bind(card_inventory_item.item_id)
                .bind(equipment_inventory_item.id)
                .bind(char_id)
        ).await?;

        debug!(
            "character_slot_card statement params: {}, {}, {}",
            card_inventory_item.item_id, equipment_inventory_item.id, char_id
        );

        // Check if any row was updated (meaning we found an empty slot)
        match updated_slot {
            Some(row) => {
                let slot_index: i32 = row.get("slot_index");
                debug!("Card slotted in slot {}", slot_index);
                let deleted = tx
                    .execute(
                        sqlx::query("DELETE FROM inventory WHERE id = $1 AND char_id = $2 AND amount <= 1 AND equip = 0")
                            .bind(card_inventory_item.id)
                            .bind(char_id),
                    )
                    .await?
                    .rows_affected();
                if deleted == 0 {
                    let decremented = tx
                        .execute(
                            sqlx::query("UPDATE inventory SET amount = amount - 1 WHERE id = $1 AND char_id = $2 AND amount > 1")
                                .bind(card_inventory_item.id)
                                .bind(char_id),
                        )
                        .await?
                        .rows_affected();
                    if decremented == 0 {
                        tx.rollback().await?;
                        return Err(Error::RowNotFound);
                    }
                }
                tx.commit().await?;
                Ok(slot_index)
            }
            None => {
                // No empty slots available, rollback transaction
                tx.rollback().await?;
                Err(Error::RowNotFound)
            }
        }
    }
}

fn inserted_row(row: &sqlx::postgres::PgRow) -> InsertedInventoryRow {
    InsertedInventoryRow {
        id: row.get("id"),
        item_id: row.get("nameid"),
        unique_id: row.get("unique_id"),
    }
}

async fn update_zeny(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, zeny: u32, char_id: i32) -> Result<(), Error> {
    let zeny = i32::try_from(zeny).map_err(|e| Error::Encode(Box::new(e)))?;
    let updated = tx
        .execute(
            sqlx::query("UPDATE \"char\" SET zeny = $1 WHERE char_id = $2")
                .bind(zeny)
                .bind(char_id),
        )
        .await?
        .rows_affected();
    if updated == 0 {
        return Err(Error::RowNotFound);
    }
    Ok(())
}
