use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use rathena_script_lang_interpreter::lang::vm::Vm;
use tokio::runtime::Runtime;

use crate::repository::ItemRepository;
use crate::repository::model::item_model::InventoryItemModel;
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

    pub fn schedule_get_items(&self, char_id: u32, runtime: &Runtime, item_ids_amounts: Vec<(Value, i16)>, buy: bool) {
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
        let inventory_items: Vec<InventoryItemModel> = items
            .iter()
            .filter_map(|item| {
                let amount = item_ids_amounts
                    .iter()
                    .find(|(id, _amount)| match id {
                        Value::Number(v) => *v == item.id,
                        Value::String(v) => v.to_lowercase() == item.name_aegis.to_lowercase(),
                    })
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
                buy,
                items: expand_non_stackable(inventory_items),
            }));
    }
}

pub(crate) fn expand_non_stackable(items: Vec<InventoryItemModel>) -> Vec<InventoryItemModel> {
    items
        .into_iter()
        .flat_map(|item| {
            if item.item_type().is_stackable() || item.amount <= 1 {
                vec![item]
            } else {
                (0..item.amount)
                    .map(|_| InventoryItemModel {
                        amount: 1,
                        ..item.clone()
                    })
                    .collect()
            }
        })
        .collect()
}
