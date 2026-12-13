use std::fmt::Debug;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use models::enums::skill_enums::SkillEnum;
use models::status::{Status, StatusSnapshot};
use models::status_bonus::TemporaryStatusBonuses;

use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::events::inventory_tx::InventoryTx;
use crate::server::model::hotkey::Hotkey;

#[derive(Debug, PartialEq)]
pub enum PersistenceEvent {
    SaveMentorship(SaveMentorship),
    DeleteMentorship(u32),
    SaveMentorshipUsage(SaveMentorshipUsage),
    SaveCharacterPosition(SavePositionUpdate),
    UpdateCharacterStatusU32(StatusUpdate<u32>),
    DeleteItemsFromInventory(DeleteItems),
    InventoryTx(InventoryTx),
    UpdateEquippedItems(Vec<InventoryItemModel>),
    ResetSkills(ResetSkills),
    IncreaseSkillLevel(IncreaseSkillLevel),
    SaveCharacters(Vec<CharacterSaveSnapshot>),
    Flush(PersistenceFlush),
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct CharacterSaveSnapshot {
    pub char_id: u32,
    pub account_id: u32,
    pub status: Status,
    pub status_snapshot: StatusSnapshot,
    pub x: i16,
    pub y: i16,
    pub map_name: String,
    pub temporary_bonuses: TemporaryStatusBonuses,
    pub hotkeys: Vec<Hotkey>,
}

impl PartialEq for CharacterSaveSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.char_id == other.char_id
            && self.account_id == other.account_id
            && self.status_snapshot.hp() == other.status_snapshot.hp()
            && (self.x, self.y, &self.map_name) == (other.x, other.y, &other.map_name)
            && self.temporary_bonuses == other.temporary_bonuses
            && self.hotkeys == other.hotkeys
    }
}

#[derive(Debug)]
pub struct PersistenceFlush {
    ack: SyncSender<()>,
    token: Arc<()>,
}

impl PersistenceFlush {
    pub fn new() -> (Self, Receiver<()>) {
        let (ack, ack_receiver) = sync_channel(1);
        (Self { ack, token: Arc::new(()) }, ack_receiver)
    }

    pub(crate) fn acknowledge(&self) {
        self.ack.try_send(()).ok();
    }
}

impl PartialEq for PersistenceFlush {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.token, &other.token)
    }
}
#[derive(Debug, PartialEq)]
pub struct SaveMentorship {
    pub disciple_id: u32,
    pub mentor_id: u32,
}
#[derive(Debug, PartialEq)]
pub struct SaveMentorshipUsage {
    pub char_id: u32,
    pub day: i32,
    pub used_ticks: u32,
}
#[derive(Debug, PartialEq)]
pub struct SavePositionUpdate {
    pub char_id: u32,
    pub account_id: u32,
    pub map_name: String,
    pub x: u16,
    pub y: u16,
}
#[derive(Debug, PartialEq)]
pub struct StatusUpdate<T: Debug + Sized + PartialEq> {
    pub char_id: u32,
    pub(crate) db_column: String,
    pub(crate) value: T,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct InventoryItemUpdate {
    pub item_id: i32,
    pub char_id: i32,
    pub unique_id: i64,
    pub amount: i16,
    pub identified: bool,
    pub stackable: bool,
}

#[derive(Debug, PartialEq)]
pub struct DeleteItems {
    pub char_id: i32,
    pub item_inventory_id: i32,
    pub unique_id: i64,
    pub amount: i16,
}

#[derive(Debug, PartialEq)]
pub struct ResetSkills {
    pub char_id: i32,
    pub skills: Vec<i32>,
}
#[derive(Debug, PartialEq)]
pub struct IncreaseSkillLevel {
    pub char_id: i32,
    pub skill: SkillEnum,
    pub increment: u8,
}
