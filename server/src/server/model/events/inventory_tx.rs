use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::events::game_event::{CharacterRemoveItem, CharacterSlotCard};
use crate::server::model::events::persistence_event::InventoryItemUpdate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxDispatched {
    Yes,
    No,
}

impl TxDispatched {
    pub fn is_yes(self) -> bool {
        self == TxDispatched::Yes
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropTarget {
    pub map_name: String,
    pub map_instance: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InventoryTx {
    Add {
        char_id: u32,
        items: Vec<InventoryItemModel>,
        buy: bool,
        zeny_before: u32,
        zeny_after: Option<u32>,
    },
    Remove {
        char_id: u32,
        removals: Vec<(InventoryItemModel, CharacterRemoveItem)>,
        sell: bool,
        notify_client: bool,
        zeny_before: u32,
        zeny_after: Option<u32>,
        drop: Option<DropTarget>,
    },
    SlotCard {
        char_id: u32,
        args: CharacterSlotCard,
        card: InventoryItemModel,
        equipment: InventoryItemModel,
    },
}

impl InventoryTx {
    pub fn char_id(&self) -> u32 {
        match self {
            InventoryTx::Add { char_id, .. } | InventoryTx::Remove { char_id, .. } | InventoryTx::SlotCard { char_id, .. } => *char_id,
        }
    }

    pub fn inventory_item_updates(items: &[InventoryItemModel], char_id: u32) -> Vec<InventoryItemUpdate> {
        items
            .iter()
            .map(|item| InventoryItemUpdate {
                char_id: char_id as i32,
                item_id: item.item_id,
                amount: item.amount,
                stackable: item.item_type().is_stackable(),
                identified: item.is_identified,
                unique_id: if item.item_type().is_stackable() { 0 } else { item.unique_id },
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsertedInventoryRow {
    pub id: i32,
    pub item_id: i32,
    pub unique_id: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InventoryTxOutcome {
    Added(Vec<InsertedInventoryRow>),
    Removed,
    CardSlotted { slot_index: i32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct InventoryTxDone {
    pub tx: InventoryTx,
    pub result: Result<InventoryTxOutcome, String>,
}
