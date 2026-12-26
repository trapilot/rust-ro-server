use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use rathena_script_lang_interpreter::lang::vm::Vm;
use tokio::runtime::Runtime;

use crate::repository::ItemRepository;
use crate::repository::model::item_model::{GetItemModel, InventoryItemModel};
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterAddItems, GameEvent};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::script::Value;
use crate::server::service::global_config_service::GlobalConfigService;

#[allow(dead_code)]
pub struct ScriptService {
    client_notification_sender: SyncSender<Notification>,
    configuration_service: &'static GlobalConfigService,
    repository: Arc<dyn ItemRepository>,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
    pub vm: Arc<Vm>,
}

impl ScriptService {
    pub(crate) fn new(
        client_notification_sender: SyncSender<Notification>,
        configuration_service: &'static GlobalConfigService,
        repository: Arc<dyn ItemRepository>,
        server_task_queue: Arc<TasksQueue<GameEvent>>,
        vm: Arc<Vm>,
    ) -> Self {
        ScriptService {
            client_notification_sender,
            configuration_service,
            repository,
            server_task_queue,
            vm,
        }
    }

    pub fn schedule_get_items(&self, char_id: u32, runtime: &Runtime, item_ids_amounts: Vec<(Value, i16)>, unit_prices: Option<Vec<i32>>) {
        if let Some(prices) = &unit_prices {
            if prices.len() != item_ids_amounts.len() || prices.iter().any(|price| *price < 0) {
                warn!("Rejected purchase of char {char_id}: shop prices {prices:?} do not match the purchased items");
                return;
            }
        }
        let items = match runtime.block_on(async {
            self.repository
                .get_items(item_ids_amounts.iter().map(|(v, _)| v.clone()).collect())
                .await
        }) {
            Ok(items) => items,
            Err(err) => {
                error!("Failed to fetch items for char {char_id}: {err}");
                return;
            }
        };
        let is_requested = |requested: &Value, item: &GetItemModel| match requested {
            Value::Number(v) => *v == item.id,
            Value::String(v) => v.to_lowercase() == item.name_aegis.to_lowercase(),
        };
        let buy_cost = match &unit_prices {
            Some(prices) => {
                let all_resolved = item_ids_amounts
                    .iter()
                    .all(|(requested, _)| items.iter().any(|item| is_requested(requested, item)));
                let amounts_by_position: Vec<(i32, i16)> = item_ids_amounts
                    .iter()
                    .enumerate()
                    .map(|(position, (_, amount))| (position as i32, *amount))
                    .collect();
                let prices_by_position: Vec<(i32, i32)> = prices
                    .iter()
                    .enumerate()
                    .map(|(position, price)| (position as i32, *price))
                    .collect();
                let cost = all_resolved.then(|| buy_cost(&amounts_by_position, &prices_by_position)).flatten();
                let Some(cost) = cost else {
                    warn!("Rejected purchase of char {char_id}: unresolved item, invalid amount or total out of bounds");
                    return;
                };
                Some(cost)
            }
            None => None,
        };
        let inventory_items: Vec<InventoryItemModel> = items
            .iter()
            .filter_map(|item| {
                let amount = item_ids_amounts
                    .iter()
                    .find(|(requested, _amount)| is_requested(requested, item))
                    .map(|(_, amount)| *amount);
                if amount.is_none() {
                    warn!("Item {} was returned without a matching requested amount, ignored", item.id);
                }
                amount.map(|amount| InventoryItemModel::from_item_model(self.configuration_service.get_item(item.id), amount, true))
            })
            .collect();
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterAddItems(CharacterAddItems {
                char_id,
                should_perform_check: true,
                buy_cost,
                items: expand_non_stackable(inventory_items),
            }));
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

pub(crate) fn expand_non_stackable(items: Vec<InventoryItemModel>) -> Vec<InventoryItemModel> {
    items
        .into_iter()
        .flat_map(|item| {
            if item.item_type().is_stackable() || item.amount <= 1 {
                vec![item]
            } else {
                (0..item.amount).map(|_| InventoryItemModel { amount: 1, ..item.clone() }).collect()
            }
        })
        .collect()
}
