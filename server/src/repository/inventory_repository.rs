use async_trait::async_trait;
use sqlx::postgres::PgQueryResult;
use sqlx::{Error, Executor, Row};

use crate::repository::model::item_model::{AddedItems, InsertedInventoryRow, InventoryItemModel};
use crate::repository::persistence_error::PersistenceError;
use crate::repository::{InventoryRepository, PgRepository};
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate};

#[async_trait]
impl InventoryRepository for PgRepository {
    async fn character_inventory_update_add(
        &self,
        inventory_update_items: &[InventoryItemUpdate],
        requested_cost: Option<i32>,
    ) -> Result<AddedItems, Error> {
        if inventory_update_items.is_empty() {
            return Ok(AddedItems { rows: vec![], zeny: None });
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
        if requested_cost.is_some() {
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
                tx.commit().await.map(|_| AddedItems {
                    rows: inserted_rows,
                    zeny: Some(zeny),
                })
            } else {
                tx.rollback().await?;
                Err(PersistenceError::new("Rollbacking buy: not enough zeny".to_string()).into())
            }
        } else {
            tx.commit().await.map(|_| AddedItems {
                rows: inserted_rows,
                zeny: None,
            })
        }
    }

    async fn character_inventory_update_remove(
        &self,
        char_id: i32,
        removals: &[(i32, i16)],
        sell_zeny: Option<i32>,
    ) -> Result<Option<i32>, Error> {
        let row_ids: Vec<i32> = removals.iter().map(|(row_id, _)| *row_id).collect();
        let removed: Vec<i16> = removals.iter().map(|(_, amount)| *amount).collect();
        let mut tx = self.pool.begin().await?;
        // Delete before decrementing: a decremented row could otherwise match the delete condition.
        let deleted = tx
            .execute(
                sqlx::query(
                    "DELETE FROM inventory AS inv USING (SELECT unnest($2::int4[]) AS id, unnest($3::int2[]) AS removed) AS r \
                     WHERE inv.id = r.id AND inv.char_id = $1 AND inv.amount = r.removed AND inv.equip = 0",
                )
                .bind(char_id)
                .bind(&row_ids)
                .bind(&removed),
            )
            .await?
            .rows_affected();
        let decremented = tx
            .execute(
                sqlx::query(
                    "UPDATE inventory AS inv SET amount = inv.amount - r.removed \
                     FROM (SELECT unnest($2::int4[]) AS id, unnest($3::int2[]) AS removed) AS r \
                     WHERE inv.id = r.id AND inv.char_id = $1 AND inv.amount > r.removed",
                )
                .bind(char_id)
                .bind(&row_ids)
                .bind(&removed),
            )
            .await?
            .rows_affected();
        if (deleted + decremented) as usize != removals.len() {
            tx.rollback().await?;
            return Err(PersistenceError::new(format!("Rollbacking remove: rows of char {char_id} do not match the removal")).into());
        }
        let zeny = match sell_zeny {
            Some(sell_zeny) => {
                let row = tx
                    .fetch_one(
                        sqlx::query("UPDATE char SET zeny = zeny + $1 WHERE char_id = $2 RETURNING zeny")
                            .bind(sell_zeny)
                            .bind(char_id),
                    )
                    .await?;
                Some(row.get::<i32, _>(0))
            }
            None => None,
        };
        tx.commit().await?;
        Ok(zeny)
    }

    async fn character_inventory_consume(&self, consume: DeleteItems) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        let decremented = tx
            .execute(
                sqlx::query("UPDATE inventory SET amount = amount - $3 WHERE char_id = $1 AND id = $2 AND amount > $3")
                    .bind(consume.char_id)
                    .bind(consume.item_inventory_id)
                    .bind(consume.consumed),
            )
            .await?
            .rows_affected();
        if decremented == 0 {
            let deleted = tx
                .execute(
                    sqlx::query("DELETE FROM inventory WHERE char_id = $1 AND id = $2 AND amount = $3 AND equip = 0")
                        .bind(consume.char_id)
                        .bind(consume.item_inventory_id)
                        .bind(consume.consumed),
                )
                .await?
                .rows_affected();
            if deleted == 0 {
                warn!(
                    "Consuming {} from inventory row {} of char {} matched nothing",
                    consume.consumed, consume.item_inventory_id, consume.char_id
                );
            }
        }
        tx.commit().await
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

    async fn character_inventory_wearable_item_update(
        &self,
        char_id: i32,
        items: Vec<InventoryItemModel>,
    ) -> Result<PgQueryResult, Error> {
        sqlx::query(
            "UPDATE inventory as inv SET equip = new.equip FROM (select unnest($1::int4[]) as id,unnest($2::int4[]) as equip) as new \
             WHERE inv.id = new.id AND inv.char_id = $3",
        )
        .bind(items.iter().map(|i| i.id).collect::<Vec<i32>>())
        .bind(items.iter().map(|i| i.equip).collect::<Vec<i32>>())
        .bind(char_id)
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
