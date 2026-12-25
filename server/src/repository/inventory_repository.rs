use async_trait::async_trait;
use sqlx::postgres::PgQueryResult;
use sqlx::{Error, Executor, Row};

use crate::repository::model::item_model::{InsertedInventoryRow, InventoryItemModel};
use crate::repository::persistence_error::PersistenceError;
use crate::repository::{InventoryRepository, PgRepository};
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate};

#[async_trait]
impl InventoryRepository for PgRepository {
    async fn character_inventory_update_add(
        &self,
        inventory_update_items: &[InventoryItemUpdate],
        buy: bool,
    ) -> Result<Vec<InsertedInventoryRow>, Error> {
        if inventory_update_items.is_empty() {
            return Ok(vec![]);
        }
        let stackable_items = inventory_update_items
            .iter()
            .filter(|item| item.stackable)
            .collect::<Vec<&InventoryItemUpdate>>();
        let not_stackable_items = inventory_update_items
            .iter()
            .filter(|item| !item.stackable)
            .collect::<Vec<&InventoryItemUpdate>>();
        let mut tx = self.pool.begin().await?;
        let updated_item_ids_amounts: Vec<(i32, i16)> = inventory_update_items.iter().map(|item| (item.item_id, item.amount)).collect();
        let stackable_rows = tx
            .fetch_all(
                sqlx::query(
                    "INSERT INTO inventory (char_id, nameid, amount, identified) (SELECT * FROM UNNEST($1::int4[], $2::int4[], $3::int2[], \
                 $4::bool[])) ON CONFLICT (char_id, nameid, unique_id)DO UPDATE set amount = inventory.amount + EXCLUDED.amount \
                 RETURNING id, nameid, unique_id",
                )
                .bind(stackable_items.iter().map(|i| i.char_id).collect::<Vec<i32>>())
                .bind(stackable_items.iter().map(|i| i.item_id).collect::<Vec<i32>>())
                .bind(stackable_items.iter().map(|i| i.amount).collect::<Vec<i16>>())
                .bind(stackable_items.iter().map(|i| i.identified).collect::<Vec<bool>>()),
            )
            .await?;
        let not_stackable_rows = tx
            .fetch_all(
                sqlx::query(
                    "INSERT INTO inventory (char_id, nameid, amount, identified, unique_id) (SELECT * FROM UNNEST($1::int4[], $2::int4[], \
                 $3::int2[], $4::bool[], $5::int8[])) RETURNING id, nameid, unique_id",
                )
                .bind(not_stackable_items.iter().map(|i| i.char_id).collect::<Vec<i32>>())
                .bind(not_stackable_items.iter().map(|i| i.item_id).collect::<Vec<i32>>())
                .bind(not_stackable_items.iter().map(|i| i.amount).collect::<Vec<i16>>())
                .bind(not_stackable_items.iter().map(|i| i.identified).collect::<Vec<bool>>())
                .bind(not_stackable_items.iter().map(|i| i.unique_id).collect::<Vec<i64>>()),
            )
            .await?;
        let inserted_rows: Vec<InsertedInventoryRow> = stackable_rows
            .iter()
            .chain(not_stackable_rows.iter())
            .map(|row| InsertedInventoryRow {
                id: row.get(0),
                item_id: row.get(1),
                unique_id: row.get(2),
            })
            .collect();
        if buy {
            let item_ids_prices = tx
                .fetch_all(
                    sqlx::query("SELECT DISTINCT id, price_buy FROM item_db WHERE id IN (SELECT * FROM UNNEST($1::int4[]))")
                        .bind(updated_item_ids_amounts.iter().map(|(id, _amount)| *id).collect::<Vec<i32>>()),
                )
                .await?;
            let prices: Vec<(i32, i32)> = item_ids_prices
                .iter()
                .filter_map(|item_price| Some((item_price.get::<i32, _>(0), item_price.try_get::<Option<i32>, _>(1).ok()??)))
                .collect();
            let Some(cost) = buy_cost(&updated_item_ids_amounts, &prices) else {
                tx.rollback().await?;
                return Err(PersistenceError::new("Rollbacking buy: invalid amount or cost".to_string()).into());
            };
            let updated_zeny = tx
                .fetch_one(
                    sqlx::query("UPDATE char set zeny = zeny - $1 WHERE char_id = $2 RETURNING zeny;")
                        .bind(cost)
                        .bind(inventory_update_items[0].char_id),
                )
                .await?;
            let zeny: i32 = updated_zeny.get(0);
            if zeny >= 0 {
                tx.commit().await.map(|_| inserted_rows)
            } else {
                tx.rollback().await?;
                Err(PersistenceError::new("Rollbacking buy: not enough zeny".to_string()).into())
            }
        } else {
            tx.commit().await.map(|_| inserted_rows)
        }
    }

    async fn character_inventory_update_remove(
        &self,
        inventory_update_items: &Vec<(InventoryItemModel, CharacterRemoveItem)>,
        sell_zeny: Option<i32>,
    ) -> Result<(), Error> {
        if inventory_update_items.is_empty() {
            return Ok(());
        }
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
        let updated_rows = tx
            .execute(
                sqlx::query(
                    "UPDATE inventory as inv SET amount = new.amount FROM (select unnest($1::int4[]) as id,unnest($2::int2[]) as amount) \
                     as new WHERE inv.id = new.id ",
                )
                .bind(item_to_update.iter().map(|(id, _)| *id).collect::<Vec<i32>>())
                .bind(item_to_update.iter().map(|(_, amount)| *amount).collect::<Vec<i16>>()),
            )
            .await?
            .rows_affected();
        let deleted_rows = tx
            .execute(
                sqlx::query("DELETE FROM inventory as inv WHERE inv.id IN (SELECT * FROM UNNEST($1::int4[])) and inv.equip = 0")
                    .bind(&item_to_delete),
            )
            .await?
            .rows_affected();
        if updated_rows != item_to_update.len() as u64 || deleted_rows != item_to_delete.len() as u64 {
            tx.rollback().await?;
            return Err(PersistenceError::new(format!(
                "inventory remove: row mismatch, updated {updated_rows}/{} deleted {deleted_rows}/{}",
                item_to_update.len(),
                item_to_delete.len()
            ))
            .into());
        }
        if let Some(zeny) = sell_zeny {
            tx.execute(
                sqlx::query("UPDATE char set zeny = zeny + $1 WHERE char_id = $2")
                    .bind(zeny)
                    .bind(inventory_update_items[0].1.char_id as i32),
            )
            .await?;
        }
        tx.commit().await
    }

    async fn character_inventory_delete(&self, delete_items: DeleteItems) -> Result<PgQueryResult, Error> {
        let result = if delete_items.amount > 0 && delete_items.unique_id == 0 {
            sqlx::query("UPDATE inventory SET amount = $1 WHERE char_id = $2 AND id = $3 ")
                .bind(delete_items.amount)
                .bind(delete_items.char_id)
                .bind(delete_items.item_inventory_id)
                .execute(&self.pool)
                .await?
        } else {
            sqlx::query("DELETE FROM inventory WHERE char_id = $1 AND id = $2")
                .bind(delete_items.char_id)
                .bind(delete_items.item_inventory_id)
                .execute(&self.pool)
                .await?
        };
        if result.rows_affected() == 0 {
            warn!(
                "No inventory row matched for char {} row {} amount {}",
                delete_items.char_id, delete_items.item_inventory_id, delete_items.amount
            );
        }
        Ok(result)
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
                let stack_decremented = tx
                    .execute(
                        sqlx::query("UPDATE inventory SET amount = amount - 1 WHERE id = $1 AND char_id = $2 AND amount > 1")
                            .bind(card_inventory_item.id)
                            .bind(char_id),
                    )
                    .await?
                    .rows_affected();
                if stack_decremented == 0 {
                    let card_deleted = tx
                        .execute(
                            sqlx::query("DELETE FROM inventory WHERE id = $1 AND char_id = $2 AND amount = 1 AND equip = 0")
                                .bind(card_inventory_item.id)
                                .bind(char_id),
                        )
                        .await?
                        .rows_affected();
                    if card_deleted == 0 {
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

pub(crate) fn buy_cost(items: &[(i32, i16)], prices: &[(i32, i32)]) -> Option<i32> {
    let mut total: i64 = 0;
    for (id, amount) in items {
        if *amount < 1 {
            return None;
        }
        let price = prices.iter().find(|(price_id, _)| price_id == id).map(|(_, price)| *price)?;
        total += *amount as i64 * price as i64;
    }
    i32::try_from(total).ok()
}
