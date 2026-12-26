use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use models::enums::class::{EquipClassFlag, JobName};
use models::enums::item::{EquipmentLocation, ItemType};
use models::enums::look::LookType;
use models::enums::{EnumWithMaskValueU64, EnumWithNumberValue};
use models::item::{EquippedItem, Wearable};
use packets::packets::{
    EquipSlotInfo, EquipmentItemExtraInfo, NormalItemExtraInfo, Packet, PacketZcAckItemComposition, PacketZcAttackRange,
    PacketZcEquipArrow, PacketZcEquipmentItemList, PacketZcItemCompositionList, PacketZcItemPickupAck, PacketZcItemThrowAck,
    PacketZcNormalItemList, PacketZcPcPurchaseResult, PacketZcPcSellResult, PacketZcReqTakeOffEquipAck, PacketZcReqWearEquipAck,
    PacketZcSkillInfoList, PacketZcSpriteChange, SkillInfo,
};
use rand::RngCore;
use tokio::runtime::Runtime;

use crate::Server;
use crate::repository::InventoryRepository;
use crate::repository::model::item_model::{AddedItems, InventoryItemModel, ItemModel};
use crate::server::model::db_job::{AddItemsOrigin, DbJobError, PendingAddItems, PendingRemoveItems, PendingSlotCard, RemoveItemsOrigin};
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::game_event::GameEvent::CharacterUpdateWeight;
use crate::server::model::events::game_event::{
    CharacterAddItems, CharacterEquipItem, CharacterRemoveItem, CharacterRemoveItems, CharacterRequestCardCompositionList,
    CharacterSlotCard, GameEvent,
};
use crate::server::model::events::map_event::{CharacterDropItems, MapEvent};
use crate::server::model::events::persistence_event::{EquippedItems, InventoryItemUpdate, PersistenceEvent};
use crate::server::model::item::{AddItemFailure, MAX_ITEM_STACK};
use crate::server::model::map_instance::MapInstance;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::character::character_service::zeny_change_packet;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::util::packet::{chain_packets, chain_packets_raws_by_value};

#[derive(Debug, PartialEq, Eq)]
pub enum RemovalError {
    UnknownItem(usize),
    InvalidAmount(usize),
    Equipped(usize),
    DuplicateIndex(usize),
    Empty,
}

pub struct InventoryService {
    client_notification_sender: SyncSender<Notification>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
    repository: Arc<dyn InventoryRepository + Sync>,
    configuration_service: &'static GlobalConfigService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
}

impl InventoryService {
    pub fn new(
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        repository: Arc<dyn InventoryRepository + Sync>,
        configuration_service: &'static GlobalConfigService,
        task_queue: Arc<TasksQueue<GameEvent>>,
    ) -> Self {
        Self {
            client_notification_sender,
            persistence_event_sender,
            repository,
            configuration_service,
            server_task_queue: task_queue,
        }
    }

    pub fn prepare_add_items(
        &self,
        character: &Character,
        mut add_items: CharacterAddItems,
        origin: AddItemsOrigin,
    ) -> Option<PendingAddItems> {
        if add_items.should_perform_check {
            if let Err(failure) = self.check_can_add(character, &add_items.items) {
                self.notify_add_items_failure(character.char_id, &add_items, failure);
                return None;
            }
        }
        let mut rng = rand::thread_rng();
        for item in add_items.items.iter_mut() {
            item.unique_id = if item.item_type().is_stackable() {
                0
            } else {
                rng.next_u32() as i64
            };
        }
        let updates = add_items
            .items
            .iter()
            .map(|item| InventoryItemUpdate {
                char_id: add_items.char_id as i32,
                item_id: item.item_id,
                amount: item.amount,
                stackable: item.item_type().is_stackable(),
                identified: item.is_identified,
                unique_id: item.unique_id,
            })
            .collect();
        Some(PendingAddItems {
            add_items,
            updates,
            origin,
        })
    }

    pub fn apply_added_items(
        &self,
        character: &mut Character,
        pending: PendingAddItems,
        result: Result<AddedItems, DbJobError>,
    ) -> Result<(), AddItemFailure> {
        let mut add_items = pending.add_items;
        let added = match result {
            Ok(added) => added,
            Err(error) => {
                self.notify_add_items_failure(character.char_id, &add_items, AddItemFailure::Database);
                error!("Failed to add items of char {}: {error}", character.char_id);
                return Err(AddItemFailure::Database);
            }
        };
        let mut needs_reload = false;
        for item in add_items.items.iter_mut() {
            let Some(row) = added
                .rows
                .iter()
                .find(|row| row.item_id == item.item_id && row.unique_id == item.unique_id)
            else {
                error!(
                    "No inventory row returned for item {} of char {}",
                    item.item_id, character.char_id
                );
                needs_reload = true;
                continue;
            };
            item.id = row.id;
            let stack_id_differs = item.item_type().is_stackable()
                && character
                    .find_stackable_item(item.item_id)
                    .is_some_and(|in_memory| in_memory.id != row.id);
            if stack_id_differs {
                warn!(
                    "Inventory stack of item {} for char {} differs from database row {}",
                    item.item_id, character.char_id, row.id
                );
                needs_reload = true;
            }
        }
        if needs_reload {
            self.server_task_queue
                .add_to_first_index(GameEvent::CharacterInitInventory(character.char_id));
        }
        let mut packets = vec![];
        character.add_items(add_items.items).iter().for_each(|(index, item)| {
            let item_info = self.configuration_service.get_item(item.item_id);
            let mut packet_zc_item_pickup_ack3 = PacketZcItemPickupAck::new();
            packet_zc_item_pickup_ack3.set_itid(item.item_id as u16);
            packet_zc_item_pickup_ack3.set_count(item.amount as u16);
            packet_zc_item_pickup_ack3.set_index(*index as u16);
            packet_zc_item_pickup_ack3.set_is_identified(item.is_identified);
            packet_zc_item_pickup_ack3.set_atype(item.item_type().to_client_type() as u8);
            packet_zc_item_pickup_ack3.set_location(item_info.location as u16);
            packet_zc_item_pickup_ack3.fill_raw();
            packets.push(packet_zc_item_pickup_ack3)
        });
        let mut packets_raws_by_value = chain_packets_raws_by_value(packets.iter().map(|packet| packet.raw.clone()).collect());
        if let Some(zeny) = added.zeny {
            packets_raws_by_value.extend(Self::sync_zeny(character, zeny));
        }
        if add_items.buy_cost.is_some() {
            let mut packet_zc_pc_purchase_result = PacketZcPcPurchaseResult::new();
            packet_zc_pc_purchase_result.set_result(0);
            packet_zc_pc_purchase_result.fill_raw();
            packets_raws_by_value.extend(packet_zc_pc_purchase_result.raw);
        }
        self.server_task_queue.add_to_first_index(CharacterUpdateWeight(character.char_id));
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                packets_raws_by_value,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_pc_purchase_result to client"));
        Ok(())
    }

    pub fn prepare_remove_items(
        &self,
        character: &Character,
        remove_items: CharacterRemoveItems,
        origin: RemoveItemsOrigin,
    ) -> Option<PendingRemoveItems> {
        if let Err(err) = Self::validate_removal(character, &remove_items) {
            warn!("Rejected item removal of char {}: {:?}", character.char_id, err);
            if remove_items.sell {
                self.send_sell_result(character.char_id, 1);
            }
            return None;
        }
        let mut items = Vec::with_capacity(remove_items.items.len());
        let mut removals = Vec::with_capacity(remove_items.items.len());
        for remove_item in remove_items.items.iter() {
            if let Some(item) = character.get_item_from_inventory(remove_item.index) {
                removals.push((item.id, remove_item.amount));
                let mut item = item.clone();
                item.amount -= remove_item.amount;
                items.push((item, *remove_item));
            }
        }
        let sell_zeny = if remove_items.sell {
            let Some(total) = Self::sell_total(character, &items) else {
                warn!("Rejected sell of char {}: zeny total out of bounds", character.char_id);
                self.send_sell_result(character.char_id, 1);
                return None;
            };
            Some(total)
        } else {
            None
        };
        Some(PendingRemoveItems {
            remove_items,
            removals,
            items,
            sell_zeny,
            origin,
        })
    }

    pub fn apply_removed_items(
        &self,
        character: &mut Character,
        pending: PendingRemoveItems,
        result: Result<Option<i32>, DbJobError>,
    ) -> Result<Vec<(InventoryItemModel, CharacterRemoveItem)>, String> {
        let remove_items = pending.remove_items;
        let new_zeny = match result {
            Ok(new_zeny) => new_zeny,
            Err(error) => {
                error!("Failed to remove items of char {}: {error}", character.char_id);
                if remove_items.sell {
                    self.send_sell_result(character.char_id, 1);
                    return Err("Cannot sell items".to_string());
                }
                return Err("Cannot drop item".to_string());
            }
        };
        let mut packets = vec![];
        for remove_item in remove_items.items.iter() {
            character.del_item_from_inventory(remove_item.index, remove_item.amount);
            if remove_items.notify_client {
                let mut packet_zc_item_throw_ack = PacketZcItemThrowAck::new();
                packet_zc_item_throw_ack.set_index(remove_item.index as u16);
                packet_zc_item_throw_ack.set_count(remove_item.amount);
                packet_zc_item_throw_ack.fill_raw();
                packets.push(packet_zc_item_throw_ack.raw);
            }
        }
        self.server_task_queue.add_to_first_index(CharacterUpdateWeight(character.char_id));
        if let Some(zeny) = new_zeny {
            packets.push(Self::sync_zeny(character, zeny));
        }
        if remove_items.sell {
            let mut packet_zc_pc_sell_result = PacketZcPcSellResult::new();
            packet_zc_pc_sell_result.set_result(0);
            packet_zc_pc_sell_result.fill_raw();
            packets.push(packet_zc_pc_sell_result.raw);
        }
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                chain_packets_raws_by_value(packets),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification of removed items to client"));
        Ok(pending.items)
    }

    pub fn prepare_slot_card(&self, character: &Character, slot_card_args: CharacterSlotCard) -> Option<PendingSlotCard> {
        let card = character.get_item_from_inventory(slot_card_args.card_index).cloned();
        let equipment = character.get_item_from_inventory(slot_card_args.equip_index).cloned();
        let (Some(card), Some(equipment)) = (card, equipment) else {
            error!(
                "Card {} or equipment {} not found in inventory",
                slot_card_args.card_index, slot_card_args.equip_index
            );
            self.send_card_composition_ack(character.char_id, 1, None);
            return None;
        };
        let card_info = self.configuration_service.get_item(card.item_id);
        let equipment_info = self.configuration_service.get_item(equipment.item_id);
        if slot_card_args.card_index == slot_card_args.equip_index || !Self::can_slot_card(&card, card_info, &equipment, equipment_info) {
            warn!(
                "Rejected card slotting of char {}: card {} equipment {}",
                character.char_id, slot_card_args.card_index, slot_card_args.equip_index
            );
            self.send_card_composition_ack(character.char_id, 1, None);
            return None;
        }
        Some(PendingSlotCard {
            args: slot_card_args,
            card,
            equipment,
        })
    }

    pub fn apply_slot_card(&self, character: &mut Character, pending: PendingSlotCard, result: Result<i32, DbJobError>) {
        let args = pending.args;
        let indexes = Some((args.card_index, args.equip_index));
        match result {
            Ok(slot_index) => {
                character.del_item_from_inventory(args.card_index, 1);
                if let Some(Some(equipment)) = character.inventory.get_mut(args.equip_index) {
                    equipment.set_card_at(slot_index as usize, pending.card.item_id as i16);
                }
                self.send_card_composition_ack(character.char_id, 0, indexes);
            }
            Err(err) => {
                error!("failed to slotted card: {}", err);
                self.send_card_composition_ack(character.char_id, 1, indexes);
            }
        }
    }

    pub fn check_can_add(&self, character: &Character, items: &[InventoryItemModel]) -> Result<(), AddItemFailure> {
        let mut added_amount_by_stackable_item: HashMap<i32, i32> = HashMap::new();
        let mut new_slots = 0;
        for item in items {
            if item.amount < 1 {
                return Err(AddItemFailure::StackLimit);
            }
            if item.item_type().is_stackable() {
                let added_amount = added_amount_by_stackable_item.entry(item.item_id).or_insert(0);
                if *added_amount == 0 && character.find_stackable_item(item.item_id).is_none() {
                    new_slots += 1;
                }
                *added_amount += item.amount as i32;
            } else {
                new_slots += 1;
            }
        }
        for (item_id, added_amount) in added_amount_by_stackable_item {
            let current_amount = character.find_stackable_item(item_id).map_or(0, |item| item.amount as i32);
            if current_amount + added_amount > MAX_ITEM_STACK as i32 {
                return Err(AddItemFailure::StackLimit);
            }
        }
        let used_slots = character.inventory.iter().flatten().count();
        if used_slots + new_slots > self.configuration_service.config().game.max_inventory as usize {
            return Err(AddItemFailure::InventoryFull);
        }
        Ok(())
    }

    fn notify_add_items_failure(&self, char_id: u32, add_items: &CharacterAddItems, failure: AddItemFailure) {
        let raw = if add_items.buy_cost.is_some() {
            let mut packet_zc_pc_purchase_result = PacketZcPcPurchaseResult::new();
            packet_zc_pc_purchase_result.set_result(failure.purchase_result());
            packet_zc_pc_purchase_result.fill_raw();
            packet_zc_pc_purchase_result.raw
        } else {
            let mut packet_zc_item_pickup_ack = PacketZcItemPickupAck::new();
            if let Some(item) = add_items.items.first() {
                packet_zc_item_pickup_ack.set_itid(item.item_id as u16);
                packet_zc_item_pickup_ack.set_count(item.amount as u16);
            }
            packet_zc_item_pickup_ack.set_result(failure.pickup_ack_result());
            packet_zc_item_pickup_ack.fill_raw();
            packet_zc_item_pickup_ack.raw
        };
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(char_id, raw)))
            .unwrap_or_else(|_| error!("Failed to send add items failure notification to client"));
    }

    pub fn add_items_in_inventory(
        &self,
        runtime: &Runtime,
        add_items: CharacterAddItems,
        character: &mut Character,
    ) -> Result<(), AddItemFailure> {
        let failure = add_items
            .should_perform_check
            .then(|| self.check_can_add(character, &add_items.items).err())
            .flatten();
        let Some(pending) = self.prepare_add_items(character, add_items, AddItemsOrigin::Event) else {
            return Err(failure.unwrap_or(AddItemFailure::Database));
        };
        let result = runtime
            .block_on(
                self.repository
                    .character_inventory_update_add(&pending.updates, pending.add_items.buy_cost),
            )
            .map_err(DbJobError::from);
        self.apply_added_items(character, pending, result)
    }

    pub fn character_sell_items(&self, runtime: &Runtime, character: &mut Character, remove_items: CharacterRemoveItems) {
        let char_id = character.char_id;
        if let Err(err) = self.remove_item_from_inventory(runtime, remove_items, character) {
            error!("Failed to sell items of char {char_id}: {err}");
        }
    }

    pub fn character_drop_items(
        &self,
        runtime: &Runtime,
        character: &mut Character,
        remove_items: CharacterRemoveItems,
        map_instance: &MapInstance,
    ) {
        if let Ok(inventory_items) = self.remove_item_from_inventory(runtime, remove_items, character) {
            Self::notify_items_dropped(map_instance, character.char_id, character.x, character.y, inventory_items);
        }
    }

    pub fn notify_items_dropped(
        map_instance: &MapInstance,
        owner_id: u32,
        char_x: u16,
        char_y: u16,
        item_removal_info: Vec<(InventoryItemModel, CharacterRemoveItem)>,
    ) {
        map_instance.add_to_next_tick(MapEvent::CharDropItems(CharacterDropItems {
            owner_id,
            char_x,
            char_y,
            item_removal_info,
        }));
    }

    pub fn validate_removal(character: &Character, remove_items: &CharacterRemoveItems) -> Result<(), RemovalError> {
        if remove_items.items.is_empty() {
            return Err(RemovalError::Empty);
        }
        let mut seen_indexes = HashSet::new();
        for remove_item in remove_items.items.iter() {
            if !seen_indexes.insert(remove_item.index) {
                return Err(RemovalError::DuplicateIndex(remove_item.index));
            }
            let Some(item) = character.get_item_from_inventory(remove_item.index) else {
                return Err(RemovalError::UnknownItem(remove_item.index));
            };
            if remove_item.amount < 1 || remove_item.amount > item.amount {
                return Err(RemovalError::InvalidAmount(remove_item.index));
            }
            if item.equip != 0 {
                return Err(RemovalError::Equipped(remove_item.index));
            }
        }
        Ok(())
    }

    fn send_sell_result(&self, char_id: u32, result: u8) {
        let mut packet_zc_pc_sell_result = PacketZcPcSellResult::new();
        packet_zc_pc_sell_result.set_result(result);
        packet_zc_pc_sell_result.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(char_id, packet_zc_pc_sell_result.raw)))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_pc_sell_result to client"));
    }

    pub fn remove_single_item_from_inventory(
        &self,
        runtime: &Runtime,
        item_index: usize,
        character: &mut Character,
        notify_client: bool,
    ) -> Result<(InventoryItemModel, CharacterRemoveItem), String> {
        let result = self.remove_item_from_inventory(
            runtime,
            CharacterRemoveItems {
                char_id: character.char_id,
                sell: false,
                items: vec![CharacterRemoveItem {
                    char_id: character.char_id,
                    index: item_index,
                    amount: 1,
                    price: 0,
                }],
                notify_client,
            },
            character,
        );
        result.and_then(|removed| {
            removed
                .into_iter()
                .next()
                .ok_or_else(|| format!("No item removed at index {item_index}"))
        })
    }

    fn sell_total(character: &Character, items: &[(InventoryItemModel, CharacterRemoveItem)]) -> Option<i32> {
        let total = items.iter().try_fold(0i64, |acc, (_, remove_item)| {
            let line = (remove_item.amount as i64).checked_mul(remove_item.price as i64)?;
            acc.checked_add(line)
        })?;
        let zeny_after_sell = (character.get_zeny() as i64).checked_add(total)?;
        if total < 0 || zeny_after_sell > i32::MAX as i64 {
            return None;
        }
        Some(total as i32)
    }

    pub fn remove_item_from_inventory(
        &self,
        runtime: &Runtime,
        remove_items: CharacterRemoveItems,
        character: &mut Character,
    ) -> Result<Vec<(InventoryItemModel, CharacterRemoveItem)>, String> {
        let Some(pending) = self.prepare_remove_items(character, remove_items, RemoveItemsOrigin::Sell) else {
            return Err("Invalid item removal".to_string());
        };
        let result = runtime
            .block_on(
                self.repository
                    .character_inventory_update_remove(character.char_id as i32, &pending.removals, pending.sell_zeny),
            )
            .map_err(DbJobError::from);
        self.apply_removed_items(character, pending, result)
    }

    fn sync_zeny(character: &mut Character, zeny: i32) -> Vec<u8> {
        let zeny = u32::try_from(zeny).unwrap_or_else(|_| {
            error!("DB returned negative zeny {zeny} for char {}", character.char_id);
            0
        });
        character.change_zeny(zeny);
        zeny_change_packet(zeny)
    }

    pub fn reload_inventory(&self, runtime: &Runtime, char_id: u32, character: &mut Character) -> Result<(), sqlx::Error> {
        let items = match runtime.block_on(self.repository.character_inventory_fetch(char_id as i32)) {
            Ok(items) => items,
            Err(error) => {
                error!("Failed to reload inventory of char {char_id}: {error}");
                return Err(error);
            }
        };
        character.inventory = vec![];
        character.status.takeoff_all_equipment();
        character.add_items(items);
        //PacketZcNormalItemList
        let mut packet_zc_equipment_itemlist3 = PacketZcEquipmentItemList::new();
        let mut equipments = vec![];
        for (index, item) in character.inventory_equip().iter() {
            let item_info = self.configuration_service.get_item(item.item_id);
            let mut equipmentitem_extrainfo301 = EquipmentItemExtraInfo::new();
            equipmentitem_extrainfo301.set_itid(item.item_id as u16);
            equipmentitem_extrainfo301.set_atype(item.item_type().value() as u8);
            equipmentitem_extrainfo301.set_index(*index as i16);
            equipmentitem_extrainfo301.set_is_damaged(item.is_damaged);
            equipmentitem_extrainfo301.set_is_identified(item.is_identified);
            equipmentitem_extrainfo301.set_location(item_info.location as u16);
            equipmentitem_extrainfo301.set_wear_state(item.equip as u16);
            equipmentitem_extrainfo301.set_refining_level(item.refine as u8);
            let mut equipslotinfo = EquipSlotInfo::new();
            equipslotinfo.set_card1(item.card0 as u16);
            equipslotinfo.set_card2(item.card1 as u16);
            equipslotinfo.set_card3(item.card2 as u16);
            equipslotinfo.set_card4(item.card3 as u16);
            equipmentitem_extrainfo301.set_slot(equipslotinfo);
            equipmentitem_extrainfo301.fill_raw();
            equipments.push(equipmentitem_extrainfo301);
        }
        let mut ammo: Option<(usize, &InventoryItemModel)> = None;
        for (index, item) in character.inventory_wearable().iter() {
            if matches!(item.item_type(), ItemType::Ammo) {
                ammo = Some((*index, item));
                break;
            }
        }
        let mut maybe_packet_zc_equip_arrow = None;
        if let Some((index, ammo)) = ammo {
            let mut packet_zc_equip_arrow = PacketZcEquipArrow::new();
            let item_info = self.configuration_service.get_item(ammo.item_id);
            character.wear_equip_item(index, ammo.equip as u64, item_info);
            packet_zc_equip_arrow.set_index(index as i16);
            packet_zc_equip_arrow.fill_raw();
            maybe_packet_zc_equip_arrow = Some(packet_zc_equip_arrow.raw);
        }
        for item in equipments.iter() {
            let item_info = self.configuration_service.get_item(item.itid as i32);
            character.wear_equip_item(item.index as usize, item.wear_state as u64, item_info);
        }
        packet_zc_equipment_itemlist3
            .set_packet_length((PacketZcEquipmentItemList::BASE_LEN + equipments.len() * EquipmentItemExtraInfo::BASE_LEN) as i16);
        packet_zc_equipment_itemlist3.set_item_info(equipments);
        packet_zc_equipment_itemlist3.fill_raw();
        let mut packet_zc_normal_itemlist3 = PacketZcNormalItemList::new();
        let mut normal_items = vec![];
        character.inventory_normal().iter().for_each(|(index, item)| {
            let mut extrainfo3 = NormalItemExtraInfo::new();
            extrainfo3.set_itid(item.item_id as u16);
            extrainfo3.set_atype(item.item_type().to_client_type() as u8);
            extrainfo3.set_index(*index as i16);
            extrainfo3.set_count(item.amount);
            extrainfo3.set_is_identified(item.is_identified);
            extrainfo3.set_wear_state(item.equip as u16);
            let mut equipslotinfo = EquipSlotInfo::new();
            equipslotinfo.set_card1(item.card0 as u16);
            equipslotinfo.set_card2(item.card1 as u16);
            equipslotinfo.set_card3(item.card2 as u16);
            equipslotinfo.set_card4(item.card3 as u16);
            extrainfo3.set_slot(equipslotinfo);
            extrainfo3.fill_raw();
            normal_items.push(extrainfo3);
        });
        packet_zc_normal_itemlist3
            .set_packet_length((PacketZcNormalItemList::BASE_LEN + normal_items.len() * NormalItemExtraInfo::BASE_LEN) as i16);
        packet_zc_normal_itemlist3.set_item_info(normal_items);
        packet_zc_normal_itemlist3.fill_raw();
        let packet_zc_attack_range = self.packet_attack_range(character);
        self.server_task_queue.add_to_first_index(CharacterUpdateWeight(character.char_id));
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                chain_packets(vec![
                    &packet_zc_equipment_itemlist3,
                    &packet_zc_normal_itemlist3,
                    &packet_zc_attack_range,
                ]),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_normal_itemlist3 to client"));
        if let Some(packet) = maybe_packet_zc_equip_arrow {
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(character.char_id, packet)))
                .unwrap_or_else(|_| error!("Failed to send notification equip arrow to client"));
        }
        Ok(())
    }

    fn packet_attack_range(&self, character: &mut Character) -> PacketZcAttackRange {
        let mut packet_zc_attack_range = PacketZcAttackRange::new();
        packet_zc_attack_range.set_current_att_range(character.status.attack_range() as i16);
        packet_zc_attack_range.fill_raw();
        packet_zc_attack_range
    }

    pub fn reload_equipped_item_sprites(&self, character: &Character) {
        let mut packets: Vec<u8> = vec![];
        character.status.equipped_gears().iter().for_each(|item| {
            if let Some(packet) = self.sprite_change_packet_for_item(character, item, false) {
                packets.extend(packet);
            }
        });
        character.status.equipped_weapons().iter().for_each(|item| {
            if let Some(packet) = self.sprite_change_packet_for_item(character, item, false) {
                packets.extend(packet);
            }
        });
        self.client_notification_sender
            .send(Notification::Area(AreaNotification {
                map_name: character.current_map_name().clone(),
                map_instance_id: character.current_map_instance(),
                range_type: AreaNotificationRangeType::Fov {
                    x: character.x(),
                    y: character.y(),
                    exclude_id: None,
                },
                packet: packets,
            }))
            .unwrap_or_else(|_| error!("Failed to send notification reload equipment sprite to client"));
    }

    fn left_hand_view(&self, character: &Character) -> u16 {
        let left_hand = EquipmentLocation::HandLeft.as_flag();
        let is_left_hand_only = |location: u64| location & left_hand > 0 && location & EquipmentLocation::HandRight.as_flag() == 0;
        let item_id = character
            .status
            .equipped_gears()
            .iter()
            .find(|gear| is_left_hand_only(gear.location))
            .map(|gear| gear.item_id)
            .or_else(|| {
                character
                    .status
                    .equipped_weapons()
                    .iter()
                    .find(|weapon| is_left_hand_only(weapon.location))
                    .map(|weapon| weapon.item_id)
            });
        item_id.map_or(0, |id| self.configuration_service.get_item(id).view.unwrap_or(id) as u16)
    }

    pub fn sprite_change_packet_for_item(&self, character: &Character, item: &dyn Wearable, is_takeoff: bool) -> Option<Vec<u8>> {
        let mut packet_zc_sprite_change = PacketZcSpriteChange::new();
        packet_zc_sprite_change.set_gid(character.char_id);
        let item_info = self.configuration_service.get_item(item.item_id());
        if item.location() & EquipmentLocation::HandRight.as_flag() > 0 {
            packet_zc_sprite_change.set_atype(LookType::Weapon.value() as u8);
            packet_zc_sprite_change.set_value(item_info.view.unwrap_or(item.item_id()) as u16);
            packet_zc_sprite_change.set_value2(self.left_hand_view(character));
        } else if item.location() & EquipmentLocation::HandLeft.as_flag() > 0 {
            packet_zc_sprite_change.set_atype(LookType::Shield.value() as u8);
            packet_zc_sprite_change.set_value(item_info.view.unwrap_or(item.item_id()) as u16);
        } else if item.location() & EquipmentLocation::HeadTop.as_flag() > 0 {
            packet_zc_sprite_change.set_atype(LookType::HeadTop.value() as u8);
            packet_zc_sprite_change.set_value(item_info.view.unwrap_or(item.item_id()) as u16);
        } else if item.location() & EquipmentLocation::HeadMid.as_flag() > 0 {
            packet_zc_sprite_change.set_atype(LookType::HeadMid.value() as u8);
            packet_zc_sprite_change.set_value(item_info.view.unwrap_or(item.item_id()) as u16);
        } else if item.location() & EquipmentLocation::HeadLow.as_flag() > 0 {
            packet_zc_sprite_change.set_atype(LookType::HeadBottom.value() as u8);
            packet_zc_sprite_change.set_value(item_info.view.unwrap_or(item.item_id()) as u16);
        }
        if is_takeoff {
            packet_zc_sprite_change.set_value(0_u16);
        }
        if packet_zc_sprite_change.atype != 0 {
            packet_zc_sprite_change.fill_raw();
            return Some(packet_zc_sprite_change.raw);
        }
        None
    }

    pub fn equip_item(&self, character: &mut Character, character_equip_item: CharacterEquipItem) -> Option<EquippedItem> {
        let mut packet_zc_req_wear_equip_ack = PacketZcReqWearEquipAck::new();
        let mut packet_zc_equip_arrow = PacketZcEquipArrow::new();
        let index = character_equip_item.index;
        packet_zc_req_wear_equip_ack.set_index(index as u16);
        packet_zc_req_wear_equip_ack.set_result(1);
        packet_zc_req_wear_equip_ack.set_view_id(0);
        packet_zc_req_wear_equip_ack.set_wear_location(0);
        packet_zc_equip_arrow.set_index(index as i16);

        let mut packets_raws_by_value = vec![];

        let mut equipped_item = None;
        if let Some(inventory_item) = character.get_item_from_inventory(index) {
            let item_to_equip_model = self.configuration_service.get_item(inventory_item.item_id);
            let location = item_to_equip_model.location as i32; // it won't work for shadow gear
            let item_id = item_to_equip_model.id;
            let mut equipped_take_off_items: Vec<EquippedItem> = vec![];
            if !item_to_equip_model.item_type.is_wearable() {
                return None;
            }
            let usable = inventory_item.is_identified && !inventory_item.is_damaged;
            // TODO check if can carry (< 90% weight)
            if usable
                && self.check_base_level_requirement(character, item_to_equip_model)
                && self.check_job_requirement(character, item_to_equip_model)
            {
                if location & EquipmentLocation::AccessoryLeft.as_flag() as i32 != 0
                    || location & EquipmentLocation::AccessoryRight.as_flag() as i32 != 0
                {
                    // Remove equipped accessory if both(right and left) slots are occupied,
                    // otherwise just equip the item in the free slot (right or left)
                    let accessories: Vec<(usize, &InventoryItemModel)> = character
                        .inventory
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| {
                            if let Some(j) = i {
                                j.item_type().is_equipment() && (j.equip & location != 0)
                            } else {
                                false
                            }
                        })
                        .map(|(index, item)| (index, item.as_ref().unwrap()))
                        .collect();
                    if accessories.len() == 2 {
                        equipped_take_off_items.push(EquippedItem {
                            item_id,
                            location: EquipmentLocation::AccessoryLeft.as_flag(),
                            index,
                        });
                        // When the 2 accessories slot are occupied, remove left accessory and equip new
                        // one in the left slot
                        let (item_to_remove_index, _) = accessories
                            .iter()
                            .find(|(_index, item)| item.equip & EquipmentLocation::AccessoryLeft.as_flag() as i32 != 0)
                            .unwrap();
                        let item_to_remove_index = *item_to_remove_index;
                        drop(accessories);
                        let item = character.get_item_from_inventory(item_to_remove_index).unwrap();
                        equipped_take_off_items.push(EquippedItem {
                            item_id: item.item_id,
                            location: item.equip as u64,
                            index: item_to_remove_index,
                        });
                        character.takeoff_equip_item(item_to_remove_index);
                        equipped_item = character.wear_equip_item(index, EquipmentLocation::AccessoryLeft.as_flag(), item_to_equip_model);
                    } else if accessories.len() == 1 {
                        // When only 1 accessory slot is occupied, equip the new item in the free slot
                        [
                            EquipmentLocation::AccessoryRight.as_flag() as i32,
                            EquipmentLocation::AccessoryLeft.as_flag() as i32,
                        ]
                        .iter()
                        .find(|item_mask| accessories[0].1.equip & **item_mask == 0)
                        .map(|item_mask| {
                            equipped_take_off_items.push(EquippedItem {
                                item_id,
                                location: *item_mask as u64,
                                index,
                            });
                            equipped_item = character.wear_equip_item(index, *item_mask as u64, item_to_equip_model);
                        });
                    } else {
                        equipped_take_off_items.push(EquippedItem {
                            item_id,
                            location: EquipmentLocation::AccessoryLeft.as_flag(),
                            index,
                        });
                        equipped_item = character.wear_equip_item(index, EquipmentLocation::AccessoryLeft.as_flag(), item_to_equip_model);
                    }
                } else {
                    equipped_take_off_items.push(EquippedItem {
                        item_id,
                        location: location as u64,
                        index,
                    });
                    // Remove equipped items in same location. E.g: when goggle item is equipped it
                    // remove top and mid head items, when a 2h weapon is equipped it remove shield
                    // and weapon items...
                    let mut items_index_to_remove = vec![];
                    character
                        .inventory
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| {
                            if let Some(j) = i {
                                j.item_type().is_equipment() && (j.equip & location != 0)
                            } else {
                                false
                            }
                        })
                        .for_each(|(item_index, inventory_item)| {
                            let inventory_item = inventory_item.as_ref().unwrap();
                            equipped_take_off_items.push(EquippedItem {
                                item_id: inventory_item.id,
                                location: inventory_item.equip as u64,
                                index: item_index,
                            });
                            items_index_to_remove.push(item_index);
                        });
                    items_index_to_remove.iter().for_each(|index| {
                        character.takeoff_equip_item(*index);
                    });
                    equipped_item = character.wear_equip_item(index, location as u64, item_to_equip_model);
                }
                let item_view = item_to_equip_model.view.unwrap_or(0);
                packet_zc_req_wear_equip_ack.set_view_id(item_view as u16);
                packet_zc_req_wear_equip_ack.set_result(0);
                packet_zc_req_wear_equip_ack.set_wear_location(equipped_take_off_items[0].location as u16);
                let mut take_off_items_packets = vec![];
                if !equipped_take_off_items.is_empty() {
                    for i in 1..equipped_take_off_items.len() {
                        let mut packet_zc_req_takeoff_equip_ack2 = PacketZcReqTakeOffEquipAck::new();
                        packet_zc_req_takeoff_equip_ack2.set_index(equipped_take_off_items[i].index as u16);
                        packet_zc_req_takeoff_equip_ack2.set_wear_location(equipped_take_off_items[i].location as u16);
                        packet_zc_req_takeoff_equip_ack2.set_result(0);
                        packet_zc_req_takeoff_equip_ack2.fill_raw();
                        take_off_items_packets.push(packet_zc_req_takeoff_equip_ack2);
                    }
                }
                packets_raws_by_value =
                    chain_packets_raws_by_value(take_off_items_packets.iter().map(|packet| packet.raw.clone()).collect());
            }
            if matches!(item_to_equip_model.item_type, ItemType::Ammo) {
                packet_zc_equip_arrow.fill_raw();
                packets_raws_by_value.extend(packet_zc_equip_arrow.raw);
            } else {
                packet_zc_req_wear_equip_ack.fill_raw();
                packets_raws_by_value.extend(packet_zc_req_wear_equip_ack.raw);
            }
            if matches!(item_to_equip_model.item_type, ItemType::Weapon) {
                let packet_zc_attack_range = self.packet_attack_range(character);
                packets_raws_by_value.extend(packet_zc_attack_range.raw);
            }
            if let Some(equipped_item) = equipped_item.as_ref() {
                if let Some(script_change_packet) = self.sprite_change_packet_for_item(character, equipped_item, false) {
                    packets_raws_by_value.extend(script_change_packet);
                }
            }
        } else {
            packet_zc_req_wear_equip_ack.fill_raw();
            packets_raws_by_value.extend(packet_zc_req_wear_equip_ack.raw);
        }
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                packets_raws_by_value,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification equip item to client"));
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: character
                    .inventory_wearable()
                    .iter()
                    .cloned()
                    .map(|(_m, item)| item.clone())
                    .collect::<Vec<InventoryItemModel>>(),
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
        equipped_item
    }

    pub fn check_base_level_requirement(&self, character: &Character, equip_item: &ItemModel) -> bool {
        character.status.base_level >= (equip_item.equip_level_min.unwrap_or(0) as u32)
    }

    pub fn check_job_requirement(&self, character: &Character, equip_item: &ItemModel) -> bool {
        let equip_class_flag = EquipClassFlag::flag_from_job_name(JobName::from_value(character.status.job as usize));
        equip_item.job_flags & equip_class_flag != 0
    }

    pub fn takeoff_equip_item(&self, character: &mut Character, index: usize) -> Option<EquippedItem> {
        let mut packet_zc_req_takeoff_equip_ack2 = PacketZcReqTakeOffEquipAck::new();
        packet_zc_req_takeoff_equip_ack2.set_index(index as u16);
        let takeoff_equipement = character.takeoff_equip_item(index);
        let mut packets_raws_by_value = vec![];
        if let Some(takeoff_equipement) = takeoff_equipement.as_ref() {
            packet_zc_req_takeoff_equip_ack2.set_wear_location(takeoff_equipement.location() as u16);
            packet_zc_req_takeoff_equip_ack2.set_result(0);

            if takeoff_equipement.location & EquipmentLocation::HandRight.as_flag() > 0
                || takeoff_equipement.location & EquipmentLocation::HandLeft.as_flag() > 0
            {
                let packet_zc_attack_range = self.packet_attack_range(character);
                packets_raws_by_value.extend(packet_zc_attack_range.raw);
            }
            if let Some(script_change_packet) = self.sprite_change_packet_for_item(character, takeoff_equipement, true) {
                packets_raws_by_value.extend(script_change_packet);
            }
        } else {
            packet_zc_req_takeoff_equip_ack2.set_result(1);
        }
        packet_zc_req_takeoff_equip_ack2.fill_raw();
        packets_raws_by_value.extend(packet_zc_req_takeoff_equip_ack2.raw);
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                packets_raws_by_value,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification takeoff item to client"));
        self.persistence_event_sender
            .send(PersistenceEvent::UpdateEquippedItems(EquippedItems {
                char_id: character.char_id as i32,
                items: character
                    .inventory_wearable()
                    .iter()
                    .cloned()
                    .map(|(_m, item)| item.clone())
                    .collect::<Vec<InventoryItemModel>>(),
            }))
            .unwrap_or_else(|_| error!("Failed to send event to persistence thread"));
        self.server_task_queue
            .add_to_first_index(GameEvent::CharacterUpdateClientSideStats(character.char_id));
        takeoff_equipement
    }

    pub fn can_slot_card(
        _card: &InventoryItemModel,
        card_info: &ItemModel,
        equipment: &InventoryItemModel,
        equipment_info: &ItemModel,
    ) -> bool {
        card_info.item_type.is_card()
            && equipment_info.item_type.is_equipment()
            && card_info.location & equipment_info.location != 0
            && equipment.equip == 0
            && equipment.is_identified
            && !equipment.is_damaged
            && equipment.has_free_slot(equipment_info)
    }

    pub fn send_card_composition_list(&self, character: &mut Character, char_equip_item: CharacterEquipItem) {
        let mut packet_zc_item_composition_list = PacketZcItemCompositionList::new();

        let mut slotable_items: Vec<u16> = vec![];

        if let Some(card_item) = character.get_item_from_inventory(char_equip_item.index) {
            let card_info = self.configuration_service.get_item(card_item.item_id);
            for (index, inventory_item) in character.inventory.iter().enumerate() {
                if let Some(item) = inventory_item {
                    let item_info = self.configuration_service.get_item(item.item_id);
                    if Self::can_slot_card(card_item, card_info, item, item_info) {
                        slotable_items.push(index as u16);
                    }
                }
            }
        }

        packet_zc_item_composition_list.set_packet_length((PacketZcItemCompositionList::BASE_LEN + (slotable_items.len() * 2)) as i16);
        packet_zc_item_composition_list.set_itidlist(slotable_items);
        packet_zc_item_composition_list.fill_raw();

        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                packet_zc_item_composition_list.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send PacketZcItemCompositionList to client"));
    }

    fn send_card_composition_ack(&self, char_id: u32, result: u8, indexes: Option<(usize, usize)>) {
        let mut packet_zc_ack_item_composition = PacketZcAckItemComposition::new();
        if let Some((card_index, equip_index)) = indexes {
            packet_zc_ack_item_composition.set_card_index(card_index as i16);
            packet_zc_ack_item_composition.set_equip_index(equip_index as i16);
        }
        packet_zc_ack_item_composition.set_result(result);
        packet_zc_ack_item_composition.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                char_id,
                packet_zc_ack_item_composition.raw,
            )))
            .unwrap_or_else(|_| error!("Failed to send notification PacketZcAckItemComposition to client"));
    }

    pub fn slot_card(&self, runtime: &Runtime, character: &mut Character, slot_card_args: CharacterSlotCard) {
        let Some(pending) = self.prepare_slot_card(character, slot_card_args) else {
            return;
        };
        let result = runtime
            .block_on(
                self.repository
                    .character_slot_card(pending.args.char_id as i32, &pending.card, &pending.equipment),
            )
            .map_err(DbJobError::from);
        self.apply_slot_card(character, pending, result);
    }
}
