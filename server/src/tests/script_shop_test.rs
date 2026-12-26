#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use std::sync::Arc;

    use async_trait::async_trait;
    use packets::packets::{CzPurchaseItem, CzSellItem, PurchaseItem, SellItem};
    use rathena_script_lang_interpreter::lang::value::Value as ScriptValue;
    use rathena_script_lang_interpreter::util::scripts_compiler;
    use sqlx::Error;
    use tokio::runtime::Runtime;
    use tokio::sync::mpsc as tokio_mpsc;

    use crate::repository::ItemRepository;
    use crate::repository::model::item_model::GetItemModel;
    use crate::server::model::events::game_event::{CharacterRemoveItem, GameEvent};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::script::{PlayerScriptHandler, Value};
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::script_service::{ScriptService, buy_cost};
    use crate::server::model::item::MAX_ITEM_STACK;
    use crate::server::model::session::Session;
    use crate::server::request_handler::action::npc::send_to_script;
    use crate::server::script::interaction::{sell_entries_from_script, total_weight};
    use crate::server::script::shop::{parse_entries, validate_purchase_entries, validate_sell_entries};
    use crate::server::service::script_service::expand_non_stackable;
    use crate::tests::common;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::common::server_helper::create_test_server;
    use crate::tests::common::item_helper::create_inventory_item;

    const RED_POTION: u16 = 501;

    fn shop_with(itids: &[u16]) -> Vec<PurchaseItem> {
        itids
            .iter()
            .map(|itid| {
                let mut item = PurchaseItem::new();
                item.set_itid(*itid);
                item.set_price(50);
                item.set_discountprice(50);
                item
            })
            .collect()
    }

    fn purchase(itid: u16, count: i16) -> CzPurchaseItem {
        CzPurchaseItem { raw: vec![], count, itid }
    }

    fn sell_list_with(indexes: &[i16], price: i32) -> Vec<SellItem> {
        indexes
            .iter()
            .map(|index| {
                let mut item = SellItem::new();
                item.set_index(*index);
                item.set_price(price);
                item.set_overchargeprice(price);
                item
            })
            .collect()
    }

    fn sell(index: i16, count: i16) -> CzSellItem {
        CzSellItem { raw: vec![], index, count }
    }

    #[test]
    fn test_validate_purchase_entries_should_reject_negative_count() {
        let shop = shop_with(&[RED_POTION]);
        let validated = validate_purchase_entries(&shop, &[purchase(RED_POTION, -1)]);
        assert!(validated.is_empty(), "negative count must be dropped, got {validated:?}");
    }

    #[test]
    fn test_validate_purchase_entries_should_reject_out_of_range_count() {
        let shop = shop_with(&[RED_POTION]);
        let validated = validate_purchase_entries(&shop, &[purchase(RED_POTION, 0), purchase(RED_POTION, MAX_ITEM_STACK + 1)]);
        assert!(validated.is_empty(), "out of range counts must be dropped, got {validated:?}");
    }

    #[test]
    fn test_validate_purchase_entries_should_keep_valid_lines_next_to_invalid_ones() {
        let shop = shop_with(&[RED_POTION, 502]);
        let validated = validate_purchase_entries(&shop, &[purchase(RED_POTION, -1), purchase(502, 3), purchase(999, 1)]);
        assert_eq!(validated, vec![(502, 3, 50)]);
    }

    #[test]
    fn test_validate_purchase_entries_should_merge_duplicate_itid() {
        let shop = shop_with(&[RED_POTION, 502]);
        let overflowing = validate_purchase_entries(&shop, &[purchase(RED_POTION, 20000), purchase(RED_POTION, 20000)]);
        assert!(
            overflowing.is_empty(),
            "merged total above the stack limit must be dropped, got {overflowing:?}"
        );

        let merged = validate_purchase_entries(&shop, &[purchase(RED_POTION, 10), purchase(502, 1), purchase(RED_POTION, 10)]);
        assert_eq!(merged, vec![(RED_POTION, 20, 50), (502, 1, 50)]);
    }

    #[test]
    fn test_buy_cost_should_reject_non_positive_amount() {
        assert_eq!(buy_cost(&[(501, -30000)], &[(501, 50)]), None);
        assert_eq!(buy_cost(&[(501, 0)], &[(501, 50)]), None);
    }

    #[test]
    fn test_buy_cost_should_reject_overflow() {
        assert_eq!(buy_cost(&[(1, 30000)], &[(1, 100000)]), None);
    }

    #[test]
    fn test_buy_cost_should_reject_item_without_price() {
        assert_eq!(buy_cost(&[(1, 2)], &[(2, 10)]), None);
    }

    #[test]
    fn test_buy_cost_should_sum_valid_items() {
        assert_eq!(buy_cost(&[(1, 2), (2, 3)], &[(1, 10), (2, 5)]), Some(35));
    }

    #[test]
    fn test_total_weight_should_reject_negative_amount() {
        assert_eq!(total_weight(&[(501, 10)], &[(501, -1)]), None);
        assert_eq!(total_weight(&[(501, 10), (502, 10)], &[(501, 5), (502, -3)]), None);
    }

    #[test]
    fn test_total_weight_should_sum_and_accept_empty() {
        assert_eq!(total_weight(&[(501, 10), (502, 20)], &[(501, 2), (502, 3)]), Some(80));
        assert_eq!(total_weight(&[], &[]), Some(0));
    }

    #[test]
    fn test_validate_sell_entries_should_reject_non_positive_count() {
        let list = sell_list_with(&[2], 100);
        assert!(validate_sell_entries(&list, &[sell(2, 0), sell(2, -5)]).is_empty());
    }

    #[test]
    fn test_validate_sell_entries_should_drop_unknown_index_and_keep_valid() {
        let list = sell_list_with(&[2, 3], 100);
        assert_eq!(validate_sell_entries(&list, &[sell(9, 1), sell(3, 4)]), vec![(3, 4, 100)]);
    }

    #[test]
    fn test_parse_entries_should_stop_on_short_buffer() {
        let parse = |bytes: &[u8]| -> Result<u8, ()> { Ok(bytes[0]) };
        let entries = parse_entries(&[7, 1], 3, 2, parse);
        assert_eq!(entries, vec![7]);
    }

    #[test]
    fn test_parse_entries_should_read_declared_entries() {
        let parse = |bytes: &[u8]| -> Result<u8, ()> { Ok(bytes[0]) };
        assert_eq!(parse_entries(&[7, 0, 8, 0, 9, 0], 2, 2, parse), vec![7, 8]);
    }

    #[test]
    fn test_expand_non_stackable_should_split_equipment() {
        common::before_all();
        let knife = create_inventory_item("Knife", 3);
        let potion = create_inventory_item("Red_Potion", 3);
        let expanded = expand_non_stackable(vec![knife, potion]);
        let knives: Vec<i16> = expanded.iter().filter(|i| i.name_english == "Knife").map(|i| i.amount).collect();
        let potions: Vec<i16> = expanded
            .iter()
            .filter(|i| i.name_english == "Red Potion")
            .map(|i| i.amount)
            .collect();
        assert_eq!(knives, vec![1, 1, 1]);
        assert_eq!(potions, vec![3]);
    }

    #[test]
    fn test_sell_entries_from_script_should_keep_i32_price() {
        let entries = sell_entries_from_script(150000, &[4], &[2], &[100000]).expect("valid entry");
        assert_eq!(
            entries,
            vec![CharacterRemoveItem {
                char_id: 150000,
                index: 4,
                amount: 2,
                price: 100000
            }]
        );
    }

    #[test]
    fn test_sell_entries_from_script_should_reject_invalid_amount() {
        assert_eq!(sell_entries_from_script(1, &[4], &[0], &[10]), None);
        assert_eq!(sell_entries_from_script(1, &[4], &[-2], &[10]), None);
        assert_eq!(sell_entries_from_script(1, &[4], &[40000], &[10]), None);
    }

    #[test]
    fn test_send_to_script_should_return_false_without_running_script() {
        let session = Session::create_empty(1, 1, 0, 0);
        assert!(!send_to_script(&session, vec![0]));
    }

    #[test]
    fn test_send_to_script_should_not_block_when_channel_full() {
        let session = Session::create_empty(1, 1, 0, 0);
        let (tx, _rx) = tokio_mpsc::channel(1);
        tx.try_send(vec![1]).unwrap();
        assert!(session.try_begin_script(tx));
        let (done_tx, done_rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = done_tx.send(send_to_script(&session, vec![2]));
        });
        let result = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("send_to_script blocked on a full channel");
        assert!(!result);
    }

    #[test]
    fn test_send_to_script_should_deliver_when_channel_has_room() {
        let session = Session::create_empty(1, 1, 0, 0);
        let (tx, mut rx) = tokio_mpsc::channel(1);
        assert!(session.try_begin_script(tx));
        assert!(send_to_script(&session, vec![5]));
        assert_eq!(rx.try_recv().unwrap(), vec![5]);
    }

    struct RedPotionOnly;

    #[async_trait]
    impl ItemRepository for RedPotionOnly {
        async fn get_items(&self, ids_or_names: Vec<Value>) -> Result<Vec<GetItemModel>, Error> {
            Ok(ids_or_names
                .into_iter()
                .filter(|value| matches!(value, Value::Number(501)))
                .map(|_| GetItemModel {
                    id: 501,
                    item_type: "Healing".to_string(),
                    amount: 0,
                    weight: 70,
                    name_english: "Red Potion".to_string(),
                    name_aegis: "Red_Potion".to_string(),
                })
                .collect())
        }
    }

    fn scheduled_buy_costs(items: Vec<(Value, i16)>, unit_prices: Option<Vec<i32>>) -> Vec<Option<i32>> {
        common::before_all();
        let (sender, _receiver) = mpsc::sync_channel(16);
        let queue = Arc::new(TasksQueue::new());
        let service = ScriptService::new(
            sender,
            GlobalConfigService::instance(),
            Arc::new(RedPotionOnly),
            queue.clone(),
            common::test_script_vm(),
        );
        let runtime = Runtime::new().unwrap();
        service.schedule_get_items(150000, &runtime, items, unit_prices);
        queue
            .pop()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|event| match event {
                GameEvent::CharacterAddItems(add) => Some(add.buy_cost),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn purchase_uses_shop_prices() {
        let costs = scheduled_buy_costs(vec![(Value::Number(501), 2)], Some(vec![150_000]));
        assert_eq!(costs, vec![Some(300_000)]);
    }

    #[test]
    fn purchase_rejected_on_bad_prices() {
        let missing_price = scheduled_buy_costs(vec![(Value::Number(501), 1)], Some(vec![]));
        let negative_price = scheduled_buy_costs(vec![(Value::Number(501), 1)], Some(vec![-5]));
        let overflow = scheduled_buy_costs(vec![(Value::Number(501), 30_000)], Some(vec![100_000]));
        let unresolved_item = scheduled_buy_costs(vec![(Value::Number(501), 1), (Value::Number(502), 1)], Some(vec![50, 50]));
        assert_eq!(
            (missing_price, negative_price, overflow, unresolved_item),
            (vec![], vec![], vec![], vec![])
        );
    }

    #[test]
    fn script_negative_zeny_rejected() {
        let server = create_test_server(MockedRepository::default());
        let handler = PlayerScriptHandler {
            server: server.server.clone(),
            configuration_service: GlobalConfigService::instance(),
        };
        let handled = handler.store_special_char_variable(150000, "Zeny", &ScriptValue::new_number(-5));
        let mut queued = vec![];
        while let Some(tasks) = server.tasks_queue.pop() {
            queued.extend(tasks);
        }
        assert!(handled, "a rejected Zeny assignment must still be consumed");
        assert!(
            !queued.iter().any(|event| matches!(event, GameEvent::CharacterUpdateZeny(_))),
            "negative zeny must not reach the game loop, got {queued:?}"
        );
    }

    #[test]
    fn shop_template_compiles_with_purchase_prices() {
        let template = file_paths::at_str("..", "config/npc/pre-re/merchants/shop_template.txt");

        let (_, _, errors) = scripts_compiler::compile(
            vec![template],
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            rathena_script_lang_interpreter::lang::compiler::DebugFlag::None.value(),
        );

        assert!(errors.is_empty(), "shop template does not compile: {errors:?}");
    }
}
