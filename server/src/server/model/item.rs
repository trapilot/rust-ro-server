use models::item::DroppedItem;

use crate::server::model::map_item::{MapItem, MapItemType, ToMapItem};

impl ToMapItem for DroppedItem {
    fn to_map_item(&self) -> MapItem {
        MapItem::new(self.map_item_id, self.item_id as i16, MapItemType::DroppedItem)
    }
}

pub const MAX_ITEM_STACK: i16 = 30000;
pub const PICKUP_RANGE: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddItemFailure {
    InventoryFull,
    StackLimit,
    Database,
}

impl AddItemFailure {
    pub fn pickup_ack_result(&self) -> u8 {
        match self {
            AddItemFailure::InventoryFull => 4,
            AddItemFailure::StackLimit => 5,
            AddItemFailure::Database => 1,
        }
    }

    pub fn purchase_result(&self) -> u8 {
        match self {
            AddItemFailure::InventoryFull | AddItemFailure::StackLimit => 3,
            AddItemFailure::Database => 1,
        }
    }
}
