use crate::repository::model::item_model::{AddedItems, InventoryItemModel};
use crate::server::model::events::game_event::{CharacterAddItems, CharacterRemoveItem, CharacterRemoveItems, CharacterSlotCard};
use crate::server::model::events::persistence_event::InventoryItemUpdate;
use crate::server::model::hotkey::Hotkey;
use models::status::{Status, StatusSnapshot};
use models::status_bonus::TemporaryStatusBonuses;

#[derive(Debug, Clone, PartialEq)]
pub struct DbJobError(pub String);

impl From<sqlx::Error> for DbJobError {
    fn from(error: sqlx::Error) -> Self {
        DbJobError(error.to_string())
    }
}

impl std::fmt::Display for DbJobError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AddItemsOrigin {
    Event,
    Pickup {
        map_item_id: u32,
        map_name: String,
        map_instance_id: u8,
        x: u16,
        y: u16,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RemoveItemsOrigin {
    Sell,
    SkillCost,
    Drop {
        map_name: String,
        map_instance_id: u8,
        char_x: u16,
        char_y: u16,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingAddItems {
    pub add_items: CharacterAddItems,
    pub updates: Vec<InventoryItemUpdate>,
    pub origin: AddItemsOrigin,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingRemoveItems {
    pub remove_items: CharacterRemoveItems,
    pub removals: Vec<(i32, i16)>,
    pub items: Vec<(InventoryItemModel, CharacterRemoveItem)>,
    pub zeny_delta: Option<i32>,
    pub origin: RemoveItemsOrigin,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingSlotCard {
    pub args: CharacterSlotCard,
    pub card: InventoryItemModel,
    pub equipment: InventoryItemModel,
}

#[derive(Debug, Clone)]
pub struct CharactersSave {
    pub statuses: Vec<Status>,
    pub snapshots: Vec<StatusSnapshot>,
    pub char_ids: Vec<i32>,
    pub xs: Vec<i16>,
    pub ys: Vec<i16>,
    pub maps: Vec<String>,
    pub temporary_bonuses: Vec<(u32, u32, TemporaryStatusBonuses)>,
}

// Status and StatusSnapshot have no PartialEq; identity and position are enough to compare saves.
impl PartialEq for CharactersSave {
    fn eq(&self, other: &Self) -> bool {
        self.char_ids == other.char_ids
            && self.xs == other.xs
            && self.ys == other.ys
            && self.maps == other.maps
            && self.temporary_bonuses == other.temporary_bonuses
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DbJob {
    AddItems(PendingAddItems),
    RemoveItems(PendingRemoveItems),
    SlotCard(PendingSlotCard),
    ScriptZeny {
        char_id: u32,
        delta: i32,
    },
    ReloadInventory {
        char_id: u32,
    },
    LoadTemporaryBonuses {
        char_id: u32,
        account_id: u32,
    },
    SaveOnLeave {
        char_id: u32,
        save: CharactersSave,
        hotkeys: Vec<Hotkey>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum DbJobOutcome {
    AddItems {
        pending: PendingAddItems,
        result: Result<AddedItems, DbJobError>,
    },
    RemoveItems {
        pending: PendingRemoveItems,
        result: Result<Option<i32>, DbJobError>,
    },
    SlotCard {
        pending: PendingSlotCard,
        result: Result<i32, DbJobError>,
    },
    ScriptZeny {
        delta: i32,
        result: Result<Option<i32>, DbJobError>,
    },
    ReloadInventory {
        result: Result<Vec<InventoryItemModel>, DbJobError>,
    },
    LoadTemporaryBonuses {
        result: Result<TemporaryStatusBonuses, DbJobError>,
    },
    SaveOnLeave {
        save: Result<(), DbJobError>,
        hotkeys: Result<(), DbJobError>,
    },
}

impl DbJobOutcome {
    pub fn failed(job: DbJob, error: DbJobError) -> Self {
        match job {
            DbJob::AddItems(pending) => DbJobOutcome::AddItems {
                pending,
                result: Err(error),
            },
            DbJob::RemoveItems(pending) => DbJobOutcome::RemoveItems {
                pending,
                result: Err(error),
            },
            DbJob::SlotCard(pending) => DbJobOutcome::SlotCard {
                pending,
                result: Err(error),
            },
            DbJob::ScriptZeny { delta, .. } => DbJobOutcome::ScriptZeny { delta, result: Err(error) },
            DbJob::ReloadInventory { .. } => DbJobOutcome::ReloadInventory { result: Err(error) },
            DbJob::LoadTemporaryBonuses { .. } => DbJobOutcome::LoadTemporaryBonuses { result: Err(error) },
            DbJob::SaveOnLeave { .. } => DbJobOutcome::SaveOnLeave {
                save: Err(error.clone()),
                hotkeys: Err(error),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DbJobDone {
    pub char_id: u32,
    pub job_id: u64,
    pub outcome: DbJobOutcome,
}
