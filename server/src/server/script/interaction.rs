use packets::packets::{
    PacketZcCloseDialog, PacketZcMenuList, PacketZcNotifyPlayerChat, PacketZcNpcChat, PacketZcOpenEditDlg, PacketZcOpenEditDlgStr,
    PacketZcSayDialog, PacketZcShowImage, PacketZcWaitDialog,
};
use rathena_script_lang_interpreter::lang::call_frame::CallFrame;
use rathena_script_lang_interpreter::lang::thread::Thread;
use rathena_script_lang_interpreter::lang::value;
use rathena_script_lang_interpreter::lang::value::{Native, Value};

use crate::packets::packets::Packet;
use crate::server::model::events::game_event::{CharacterRemoveItem, CharacterRemoveItems, GameEvent};
use crate::server::model::item::MAX_ITEM_STACK;
use crate::server::script::{PlayerInteractionScriptHandler, VM_THREAD_CONSTANT_INDEX_CHAR_ID, VM_THREAD_CONSTANT_INDEX_NPC_ID};
use crate::util::string::StringUtil;

impl PlayerInteractionScriptHandler {
    pub fn handle_interaction(&self, native: &Native, params: &Vec<Value>, execution_thread: &Thread, call_frame: &CallFrame) -> bool {
        if native.name.eq("mes") {
            let mut packet_dialog = PacketZcSayDialog::new();
            packet_dialog.msg = params
                .iter()
                .map(|text| text.string_value().unwrap().clone())
                .collect::<Vec<String>>()
                .join("\n")
                .null_terminated();
            packet_dialog.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
            packet_dialog.packet_length = PacketZcSayDialog::BASE_LEN as i16 + packet_dialog.msg.len() as i16;
            packet_dialog.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_dialog,
            );
            return true;
        } else if native.name.eq("close") {
            let mut packet_dialog = PacketZcCloseDialog::new();
            packet_dialog.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
            packet_dialog.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_dialog,
            );
            return true;
        } else if native.name.eq("next") {
            let mut packet_dialog = PacketZcWaitDialog::new();
            packet_dialog.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
            packet_dialog.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_dialog,
            );
            if self.block_recv().is_none() {
                execution_thread.abort();
            }
            return true;
        } else if native.name.eq("input") {
            let variable_name = params[0].string_value().unwrap();
            if variable_name.ends_with('$') {
                let mut packet_zc_open_editdlgstr = PacketZcOpenEditDlgStr::new();
                packet_zc_open_editdlgstr.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
                packet_zc_open_editdlgstr.fill_raw();
                self.send_packet_to_char(
                    execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                    &mut packet_zc_open_editdlgstr,
                );
            } else {
                let mut packet_zc_open_editdlg = PacketZcOpenEditDlg::new();
                packet_zc_open_editdlg.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
                packet_zc_open_editdlg.fill_raw();
                self.send_packet_to_char(
                    execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                    &mut packet_zc_open_editdlg,
                );
            }
            let Some(input_value) = self.block_recv() else {
                execution_thread.abort();
                return true;
            };
            if variable_name.ends_with('$') {
                match String::from_utf8(input_value) {
                    Ok(message) => execution_thread.push_constant_on_stack(value::Value::new_string(message)),
                    Err(_) => execution_thread.abort(),
                }
            } else if let Ok(number_bytes) = <[u8; 4]>::try_from(&input_value[..]) {
                execution_thread.push_constant_on_stack(value::Value::new_number(i32::from_le_bytes(number_bytes)));
            } else {
                execution_thread.abort();
            }
            return true;
        } else if native.name.eq("dispbottom") {
            let message = params[0].string_value().unwrap();
            let green = "0x00FF00".to_string();
            let color = if params.len() > 1 {
                params[1].string_value().unwrap_or(&green).clone()
            } else {
                green
            };
            let color_rgb = if color.starts_with("0x") {
                u32::from_str_radix(format!("{}{}{}", &color[6..8], &color[4..6], &color[2..4]).as_str(), 16).unwrap_or(65280)
            } else {
                65280
            };
            let mut packet_zc_npc_chat = PacketZcNpcChat::new();
            packet_zc_npc_chat.set_msg(message.null_terminated());
            packet_zc_npc_chat.set_color(color_rgb);
            packet_zc_npc_chat.set_account_id(execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID));
            packet_zc_npc_chat.set_packet_length((PacketZcNpcChat::BASE_LEN + packet_zc_npc_chat.msg.len()) as i16);
            packet_zc_npc_chat.fill_raw();
            packet_zc_npc_chat.pretty_debug();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_npc_chat,
            );
            return true;
        } else if native.name.eq("cutin") {
            let file_name = params[0].string_value().unwrap();
            let position = params[1].number_value().unwrap();
            let mut file_name_array: [char; 64] = [0 as char; 64];
            file_name.fill_char_array(file_name_array.as_mut());
            let mut packet_zc_show_image2 = PacketZcShowImage::new();
            packet_zc_show_image2.set_image_name(file_name_array);
            packet_zc_show_image2.set_atype(position as u8);
            packet_zc_show_image2.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_show_image2,
            );
            return true;
        } else if native.name.eq("purchaseitems") {
            let (owner_reference, reference) = params[0]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "purchaseitems first argument should be array reference"))
                .unwrap();
            let items_ids_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let (owner_reference, reference) = params[1]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "purchaseitems second argument should be array reference"))
                .unwrap();
            let items_amount_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let (owner_reference, reference) = params[2]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "purchaseitems third argument should be array reference"))
                .unwrap();
            let items_price_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let raw_amounts: Vec<i32> = execution_thread
                .array_constants(items_amount_array)
                .iter()
                .filter_map(|constant| constant.value().number_value().ok())
                .collect();
            let unit_prices: Vec<i32> = execution_thread
                .array_constants(items_price_array)
                .iter()
                .filter_map(|constant| constant.value().number_value().ok())
                .collect();
            if unit_prices.len() != raw_amounts.len() || unit_prices.iter().any(|price| *price < 0) {
                warn!("purchaseitems rejected: unit prices do not match the purchased items");
                return true;
            }
            let mut items_ids_amount: Vec<(crate::server::script::Value, i16)> = vec![];
            for (i, constant) in execution_thread.array_constants(items_ids_array).iter().enumerate() {
                let Some(amount) = raw_amounts.get(i).copied().and_then(checked_stack_amount) else {
                    warn!("purchaseitems rejected: invalid amount at position {i}");
                    return true;
                };
                if constant.value().is_number() {
                    // TODO handle string
                    items_ids_amount.push((
                        crate::server::script::Value::Number(constant.value().number_value().unwrap()),
                        amount,
                    ))
                } else {
                    items_ids_amount.push((
                        crate::server::script::Value::String(constant.value().string_value().unwrap().clone()),
                        amount,
                    ))
                }
            }

            self.server.script_service().schedule_get_items(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &self.runtime,
                items_ids_amount,
                Some(unit_prices),
            );
            return true;
        } else if native.name.eq("sellitems") {
            let char_id = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID);
            let (owner_reference, reference) = params[0]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "sellitems first argument should be array reference"))
                .unwrap();
            let items_ids_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let (owner_reference, reference) = params[1]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "sellitems second argument should be array reference"))
                .unwrap();
            let items_amount_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let items_amounts: Vec<i32> = execution_thread
                .array_constants(items_amount_array)
                .iter()
                .map(|constant| *constant.value().number_value().as_ref().unwrap())
                .collect::<Vec<i32>>();

            let (owner_reference, reference) = params[2]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "sellitems third argument should be array reference"))
                .unwrap();
            let items_price_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let items_prices: Vec<i32> = execution_thread
                .array_constants(items_price_array)
                .iter()
                .map(|constant| *constant.value().number_value().as_ref().unwrap())
                .collect::<Vec<i32>>();
            let items_indexes: Vec<i32> = execution_thread
                .array_constants(items_ids_array)
                .iter()
                .filter_map(|constant| constant.value().number_value().ok())
                .collect();
            let Some(items_to_remove) = sell_entries_from_script(char_id, &items_indexes, &items_amounts, &items_prices) else {
                warn!("sellitems rejected for char {char_id}: invalid index, amount or price");
                return true;
            };
            self.server.add_to_next_tick(GameEvent::CharacterSellItems(CharacterRemoveItems {
                char_id,
                sell: true,
                items: items_to_remove,
                notify_client: true,
            }));
            return true;
        } else if native.name.eq("checkweight2") {
            let (owner_reference, reference) = params[0]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "purchaseitems first argument should be array reference"))
                .unwrap();
            let items_ids_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            let (owner_reference, reference) = params[1]
                .reference_value()
                .map_err(|err| execution_thread.new_runtime_from_temporary(err, "purchaseitems second argument should be array reference"))
                .unwrap();
            let items_amount_array = execution_thread.vm.array_from_heap_reference(owner_reference, reference).unwrap();
            self.runtime.block_on(async {
                let items_amounts: Vec<i32> = execution_thread
                    .array_constants(items_amount_array)
                    .iter()
                    .map(|constant| *constant.value().number_value().as_ref().unwrap())
                    .collect::<Vec<i32>>();
                let items_ids_amount: Vec<(i32, i32)> = execution_thread
                    .array_constants(items_ids_array)
                    .iter()
                    .enumerate()
                    .filter(|(_, constant)| constant.value().is_number())
                    .map(|(i, constant)| (constant.value().number_value().unwrap(), items_amounts[i]))
                    .collect();
                let items_ids: Vec<i32> = items_ids_amount.iter().map(|(id, _)| *id).collect();
                let items_total_weight = match self.server.repository.get_weight(items_ids).await {
                    Ok(weights) => total_weight(&weights, &items_ids_amount),
                    Err(err) => {
                        warn!("checkweight2 could not read item weights: {err}");
                        None
                    }
                };
                let char_id = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID);
                let can_carry = match items_total_weight {
                    Some(items_total_weight) => self
                        .server
                        .on_game_thread(move |server, state| {
                            state
                                .get_character(char_id)
                                .map(|character| server.character_service().can_carry_weight(character, items_total_weight))
                        })
                        .flatten()
                        .unwrap_or(false),
                    None => false,
                };
                execution_thread.push_constant_on_stack(value::Value::new_number(if can_carry { 1 } else { 0 }));
            });
            return true;
        } else if native.name.eq("select") {
            self.handle_menu(execution_thread, params);
            return true;
        } else if native.name.eq("menu") {
            if let Some(_option) = self.handle_menu(execution_thread, params) {}
            return true;
        } else if native.name.eq("message") {
            let _char_name = params[0].string_value().unwrap();
            let message = params[1].string_value().unwrap();
            let mut packet_zc_notify_playerchat = PacketZcNotifyPlayerChat::new();
            packet_zc_notify_playerchat.set_msg(message.null_terminated());
            packet_zc_notify_playerchat
                .set_packet_length((PacketZcNotifyPlayerChat::BASE_LEN + packet_zc_notify_playerchat.msg.len()) as i16);
            packet_zc_notify_playerchat.fill_raw();
            self.send_packet_to_char(
                execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
                &mut packet_zc_notify_playerchat,
            );
        } else if self.handle_shop(native, params, execution_thread, call_frame) {
            return true;
        }
        false
    }

    fn handle_menu(&self, execution_thread: &Thread, params: &Vec<value::Value>) -> Option<usize> {
        let menu_str = params
            .iter()
            .map(|p| {
                if p.is_number() {
                    format!("{}", p.number_value().unwrap())
                } else if p.is_string() {
                    p.string_value().unwrap().clone()
                } else {
                    String::new()
                }
            })
            .collect::<Vec<String>>()
            .join(":");
        let mut packet_zc_menu_list = PacketZcMenuList::new();
        packet_zc_menu_list.naid = execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_NPC_ID);
        packet_zc_menu_list.msg = menu_str.null_terminated();
        packet_zc_menu_list.packet_length = PacketZcMenuList::BASE_LEN as i16 + packet_zc_menu_list.msg.len() as i16;
        packet_zc_menu_list.fill_raw();
        self.send_packet_to_char(
            execution_thread.get_constant(VM_THREAD_CONSTANT_INDEX_CHAR_ID),
            &mut packet_zc_menu_list,
        );
        let Some(selected_option) = self.block_recv().and_then(|answer| answer.first().copied()) else {
            execution_thread.abort();
            return None;
        };
        if selected_option == 255 {
            execution_thread.abort();
            return None;
        }
        execution_thread.push_constant_on_stack(value::Value::Number(Some(selected_option as i32)));
        Some(selected_option as usize)
    }
}

pub(crate) fn checked_stack_amount(amount: i32) -> Option<i16> {
    i16::try_from(amount).ok().filter(|amount| (1..=MAX_ITEM_STACK).contains(amount))
}

pub(crate) fn sell_entries_from_script(char_id: u32, indexes: &[i32], amounts: &[i32], prices: &[i32]) -> Option<Vec<CharacterRemoveItem>> {
    if indexes.len() != amounts.len() || indexes.len() != prices.len() {
        return None;
    }
    indexes
        .iter()
        .zip(amounts)
        .zip(prices)
        .map(|((index, amount), price)| {
            Some(CharacterRemoveItem {
                char_id,
                index: usize::try_from(*index).ok()?,
                amount: checked_stack_amount(*amount)?,
                price: *price,
            })
        })
        .collect()
}

pub(crate) fn total_weight(weights: &[(i32, i32)], amounts: &[(i32, i32)]) -> Option<u32> {
    let mut total: i64 = 0;
    for (id, amount) in amounts {
        if *amount < 1 {
            return None;
        }
        let weight = weights
            .iter()
            .find(|(weight_id, _)| weight_id == id)
            .map_or(0, |(_, weight)| *weight);
        total += *amount as i64 * weight as i64;
    }
    u32::try_from(total).ok()
}
