use models::enums::item::ItemType;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};
use packets::packets::{
    CzPurchaseItem, CzSellItem, Packet, PacketZcPcPurchaseItemList, PacketZcPcPurchaseResult, PacketZcPcSellItemList,
    PacketZcSelectDealType, PurchaseItem, SellItem,
};
use rathena_script_lang_interpreter::lang::call_frame::CallFrame;
use rathena_script_lang_interpreter::lang::thread::Thread;
use rathena_script_lang_interpreter::lang::value::{Native, Value};

use crate::server::model::item::MAX_ITEM_STACK;
use crate::server::model::events::client_notification::{CharNotification, Notification};
use crate::server::script::{
    GlobalVariableEntry, GlobalVariableScope, PlayerInteractionScriptHandler, VM_THREAD_CONSTANT_INDEX_CHAR_ID,
    VM_THREAD_CONSTANT_INDEX_NPC_ID,
};

impl PlayerInteractionScriptHandler {
    pub fn handle_shop(&self, native: &Native, params: &Vec<Value>, execution_thread: &Thread, _call_frame: &CallFrame) -> bool {
        if native.name.eq("callshop") {
            let mut packet_zc_select_deal_type = PacketZcSelectDealType::new();
            packet_zc_select_deal_type.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
            packet_zc_select_deal_type.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_select_deal_type,
            );
            let Some(input_value) = self.block_recv().and_then(|bytes| bytes.first().copied()) else {
                return true;
            };
            let input_value = input_value as i32;
            execution_thread.push_constant_on_stack(Value::new_number(input_value));
            return true;
        } else if native.name.eq("sendcharinventory") {
            let char_id = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID);
            let sellable_items = self
                .server
                .read_character(char_id, |character| {
                    character
                        .inventory
                        .iter()
                        .enumerate()
                        .filter_map(|(index, item)| item.as_ref().map(|item| (index, item)))
                        .filter(|(_, item)| item.equip == 0)
                        .map(|(index, item)| (index, item.item_id))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut packet_zc_pc_sell_itemlist = PacketZcPcSellItemList::new();
            let mut packets_sell_items = vec![];
            sellable_items.into_iter().for_each(|(index, item_id)| {
                let mut sell_item = SellItem::new();
                sell_item.set_index(index as i16);
                let item = self.configuration_service.get_item(item_id);
                let mut price = item.price_sell.unwrap_or(0);
                if price == 0 {
                    price = item.price_buy.unwrap_or(0);
                }
                sell_item.set_price(price);
                sell_item.set_overchargeprice(price); // TODO take into account overcharge skill
                packets_sell_items.push(sell_item);
            });
            packet_zc_pc_sell_itemlist
                .set_packet_length((PacketZcPcSellItemList::BASE_LEN + packets_sell_items.len() * SellItem::BASE_LEN) as i16);
            packet_zc_pc_sell_itemlist.set_item_list(packets_sell_items.clone());
            packet_zc_pc_sell_itemlist.fill_raw();
            if let Err(err) = self.client_notification_channel.send(Notification::Char(CharNotification::new(
                char_id,
                packet_zc_pc_sell_itemlist.raw,
            ))) {
                error!("Failed to send sell item list to char {char_id}: {err}");
                return true;
            }
            self.await_player_click_on_sell(&packets_sell_items, execution_thread);
            return true;
        } else if native.name.eq("senditemlist") {
            let (owner_reference, reference) = params[0]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "senditemlist first argument should be array name"))
                .unwrap();
            let array_items = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let (owner_reference, reference) = params[1]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "senditemlist second argument should be array name"))
                .unwrap();
            let array_prices = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let mut packet_zc_pc_purchase_itemlist = PacketZcPcPurchaseItemList::new();
            // Retrieve items id and price from VM array
            let mut item_ids: Vec<i32> = vec![];
            let mut price_overrides: Vec<i32> = vec![];
            for i in 0..array_items.len() {
                let item_constant_ref = array_items.get(i).unwrap().unwrap();
                let price_constant_ref = array_prices.get(i).unwrap().unwrap();
                let array_element_item = execution_thread.vm.get_from_constant_pool(item_constant_ref).unwrap().value();
                let array_element_price = execution_thread.vm.get_from_constant_pool(price_constant_ref).unwrap().value();
                let item_id = array_element_item.number_value().unwrap();
                let price = array_element_price.number_value().unwrap();
                item_ids.push(item_id);
                price_overrides.push(price);
            }
            // Build array of PurchaseItem, retrieving some information from db (prices)
            let mut items_list: Vec<PurchaseItem> = vec![];
            for (item_id, price_override) in item_ids.iter().zip(price_overrides.iter()) {
                let item = self.configuration_service.get_item(*item_id);
                let price = if *price_override != -1 {
                    // when script contains price override
                    *price_override
                } else if let Some(price_buy) = item.price_buy {
                    price_buy
                } else {
                    warn!("Item {} has no buy price, removed from shop list", item.id);
                    continue;
                };
                let mut purchase_item = PurchaseItem::new();
                purchase_item.set_itid(item.id as u16);
                purchase_item.set_atype(ItemType::from_string(item.item_type.as_str()).value() as u8);
                purchase_item.set_price(price);
                purchase_item.set_discountprice(price); // TODO handle discount, one day
                items_list.push(purchase_item);
            }
            packet_zc_pc_purchase_itemlist.set_item_list(items_list.clone());
            packet_zc_pc_purchase_itemlist
                .set_packet_length((PacketZcPcPurchaseItemList::BASE_LEN + PurchaseItem::BASE_LEN * items_list.len()) as i16);
            packet_zc_pc_purchase_itemlist.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_pc_purchase_itemlist,
            );
            // Wait for player click on "buy"
            self.await_player_click_on_buy(&items_list, execution_thread);
            return true;
        } else if native.name.eq("closeshop") {
            let result = if !params.is_empty() {
                params[0].number_value().unwrap_or(0)
            } else {
                0
            };
            let mut packet_zc_pc_purchase_result = PacketZcPcPurchaseResult::new();
            packet_zc_pc_purchase_result.set_result(result as u8);
            packet_zc_pc_purchase_result.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_pc_purchase_result,
            );
            return true;
        }
        false
    }

    /// We feed character global variable for the shop script.
    /// We could execute get item logic here but we may want more flexibility
    /// for shop script, so instead we just feed global variables
    fn await_player_click_on_buy(&self, items_list: &[PurchaseItem], execution_thread: &Thread) {
        let Some(items) = self.block_recv() else {
            return;
        };
        let Some((declared, entry_bytes)) = items.split_first() else {
            return;
        };
        let char_id = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID);
        let entries = parse_entries(entry_bytes, *declared as usize, CzPurchaseItem::BASE_LEN, |bytes| {
            CzPurchaseItem::from(bytes).inspect_err(|_| warn!("Player {} sent a malformed purchase entry", char_id))
        });
        let mut script_variable_entries = vec![];
        for (i, (itid, count, price)) in validate_purchase_entries(items_list, &entries).into_iter().enumerate() {
            script_variable_entries.push(GlobalVariableEntry {
                name: "bought_nameid".to_string(),
                value: crate::server::script::Value::Number(itid as i32),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
            script_variable_entries.push(GlobalVariableEntry {
                name: "bought_quantity".to_string(),
                value: crate::server::script::Value::Number(count as i32),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
            script_variable_entries.push(GlobalVariableEntry {
                name: "bought_price".to_string(),
                value: crate::server::script::Value::Number(price),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
        }
        self.server.with_script_variable_store(char_id, move |store| {
            script_variable_entries.into_iter().for_each(|entry| store.push(entry));
        });
    }

    /// We feed character global variable for the shop script.
    /// We could execute remove item from inventory logic here but we may want
    /// more flexibility for shop script, so instead we just feed global
    /// variables
    fn await_player_click_on_sell(&self, items_list: &[SellItem], execution_thread: &Thread) {
        let Some(items) = self.block_recv() else {
            return;
        };
        let Some((declared, entry_bytes)) = items.split_first() else {
            return;
        };
        let char_id = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID);
        let entries = parse_entries(entry_bytes, *declared as usize, CzSellItem::BASE_LEN, |bytes| {
            CzSellItem::from(bytes).inspect_err(|_| warn!("Player {} sent a malformed sell entry", char_id))
        });
        let mut script_variable_entries = vec![];
        for (i, (index, count, price)) in validate_sell_entries(items_list, &entries).into_iter().enumerate() {
            script_variable_entries.push(GlobalVariableEntry {
                name: "sold_item_index".to_string(),
                value: crate::server::script::Value::Number(index as i32),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
            script_variable_entries.push(GlobalVariableEntry {
                name: "sold_quantity".to_string(),
                value: crate::server::script::Value::Number(count as i32),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
            script_variable_entries.push(GlobalVariableEntry {
                name: "sold_price".to_string(),
                value: crate::server::script::Value::Number(price),
                scope: GlobalVariableScope::CharTemporary,
                index: Some(i),
            });
        }
        self.server.with_script_variable_store(char_id, move |store| {
            script_variable_entries.into_iter().for_each(|entry| store.push(entry));
        });
    }
}

pub(crate) fn parse_entries<T, E>(bytes: &[u8], declared: usize, base_len: usize, parse: impl Fn(&[u8]) -> Result<T, E>) -> Vec<T> {
    bytes
        .chunks_exact(base_len)
        .take(declared)
        .filter_map(|entry_bytes| parse(entry_bytes).ok())
        .collect()
}

pub(crate) fn validate_purchase_entries(shop: &[PurchaseItem], entries: &[CzPurchaseItem]) -> Vec<(u16, i16, i32)> {
    let mut merged: Vec<(u16, i32, i32)> = vec![];
    for entry in entries {
        if !(1..=MAX_ITEM_STACK).contains(&entry.count) {
            warn!("Rejected purchase entry of item {} with count {}", entry.itid, entry.count);
            continue;
        }
        let Some(shop_item) = shop.iter().find(|item| item.itid == entry.itid) else {
            warn!("Attempted to purchase an item with id {} not available in the shop", entry.itid);
            continue;
        };
        match merged.iter_mut().find(|(itid, _, _)| *itid == entry.itid) {
            Some((_, total, _)) => *total += entry.count as i32,
            None => merged.push((entry.itid, entry.count as i32, shop_item.discountprice)),
        }
    }
    merged
        .into_iter()
        .filter_map(|(itid, total, price)| match i16::try_from(total) {
            Ok(count) if count <= MAX_ITEM_STACK => Some((itid, count, price)),
            _ => {
                warn!("Rejected merged purchase of item {} with total {}", itid, total);
                None
            }
        })
        .collect()
}

pub(crate) fn validate_sell_entries(list: &[SellItem], entries: &[CzSellItem]) -> Vec<(i16, i16, i32)> {
    entries
        .iter()
        .filter(|entry| entry.count >= 1)
        .filter_map(|entry| {
            list.iter()
                .find(|item| item.index == entry.index)
                .map(|item| (entry.index, entry.count, item.overchargeprice))
        })
        .collect()
}
