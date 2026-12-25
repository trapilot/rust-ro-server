use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use models::status::KnownSkill;
use sqlx::Error;
use sqlx::postgres::PgQueryResult;

use crate::repository::model::char_model::{CharInsertModel, CharSelectModel};
use crate::repository::model::item_model::{InsertedInventoryRow, InventoryItemModel};
use crate::repository::{
    CameraViewRepository, CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MobRepository,
    Repository, ScriptVariableRepository,
};
use crate::server::model::camera_view::CameraView;
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate};
use crate::server::model::hotkey::Hotkey;

#[derive(Default)]
pub struct MockedRepository {
    pub char_slots_empty: bool,
    pub stored_char_id: i32,
    pub stored_char_last_map: String,
    pub character_fetch_calls: AtomicUsize,
    pub character_insert_calls: AtomicUsize,
    pub saved_char_batches: Mutex<Vec<Vec<i32>>>,
    pub slow_save_millis: u64,
    pub saves_completed: AtomicUsize,
    pub fail_inventory_add: bool,
    pub next_inventory_row_id: AtomicI32,
}

pub const FIRST_MOCKED_INVENTORY_ROW_ID: i32 = 1000;

pub fn mocked_inserted_rows(next_row_id: &AtomicI32, items: &[InventoryItemUpdate]) -> Vec<InsertedInventoryRow> {
    items
        .iter()
        .map(|item| InsertedInventoryRow {
            id: FIRST_MOCKED_INVENTORY_ROW_ID + next_row_id.fetch_add(1, Ordering::SeqCst),
            item_id: item.item_id,
            unique_id: item.unique_id,
        })
        .collect()
}

impl MockedRepository {
    pub fn with_stored_char(char_id: i32, last_map: &str) -> Self {
        Self {
            stored_char_id: char_id,
            stored_char_last_map: last_map.to_string(),
            ..Default::default()
        }
    }

    pub fn with_empty_char_slots() -> Self {
        Self {
            char_slots_empty: true,
            ..Default::default()
        }
    }

    pub fn character_fetch_calls(&self) -> usize {
        self.character_fetch_calls.load(Ordering::SeqCst)
    }

    pub fn with_slow_save(millis: u64) -> Self {
        Self {
            slow_save_millis: millis,
            ..Default::default()
        }
    }

    pub fn saved_char_batches(&self) -> Vec<Vec<i32>> {
        self.saved_char_batches.lock().unwrap().clone()
    }

    pub fn saves_completed(&self) -> usize {
        self.saves_completed.load(Ordering::SeqCst)
    }

    pub fn character_insert_calls(&self) -> usize {
        self.character_insert_calls.load(Ordering::SeqCst)
    }

    fn stored_char(&self) -> CharSelectModel {
        CharSelectModel {
            char_id: self.stored_char_id,
            last_map: self.stored_char_last_map.clone(),
            ..Default::default()
        }
    }
}

impl Repository for MockedRepository {}

#[async_trait]
impl HotKeyRepository for MockedRepository {
    async fn load_hotkeys(&self, _char_id: u32) -> Result<Vec<Hotkey>, Error> {
        Ok(vec![])
    }

    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        Ok(())
    }
}

#[async_trait]
impl CameraViewRepository for MockedRepository {
    async fn load_camera_view(&self, _char_id: u32) -> Result<Option<CameraView>, Error> {
        Ok(None)
    }

    async fn save_camera_view(&self, _char_id: u32, _view: &CameraView) -> Result<(), Error> {
        Ok(())
    }
}

impl ItemRepository for MockedRepository {}

impl MobRepository for MockedRepository {}

impl ScriptVariableRepository for MockedRepository {}

impl LoginRepository for MockedRepository {}

#[async_trait]
impl InventoryRepository for MockedRepository {
    async fn character_inventory_update_add(
        &self,
        inventory_update_items: &[InventoryItemUpdate],
        _buy: bool,
    ) -> Result<Vec<InsertedInventoryRow>, Error> {
        if self.fail_inventory_add {
            return Err(Error::RowNotFound);
        }
        Ok(mocked_inserted_rows(&self.next_inventory_row_id, inventory_update_items))
    }

    async fn character_inventory_update_remove(
        &self,
        _inventory_update_items: &Vec<(InventoryItemModel, CharacterRemoveItem)>,
        _sell_zeny: Option<i32>,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn character_inventory_delete(&self, _delete_items: DeleteItems) -> Result<PgQueryResult, Error> {
        Ok(Default::default())
    }

    async fn character_inventory_fetch(&self, _char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
        Ok(Default::default())
    }

    async fn character_inventory_wearable_item_update(&self, _items: Vec<InventoryItemModel>) -> Result<PgQueryResult, Error> {
        Ok(Default::default())
    }
}

#[async_trait]
impl CharacterRepository for MockedRepository {
    async fn character_save_position(&self, _char_id: u32, _map_name: String, _x: u16, _y: u16) -> Result<(), Error> {
        Ok(())
    }

    async fn character_update_status(&self, _char_id: u32, _db_column: String, _value: u32) -> Result<(), Error> {
        Ok(())
    }

    async fn character_zeny_fetch(&self, _char_id: u32) -> Result<i32, Error> {
        Ok(Default::default())
    }

    async fn character_fetch(&self, _account_id: u32, _char_num: u8) -> Result<CharSelectModel, Error> {
        self.character_fetch_calls.fetch_add(1, Ordering::SeqCst);
        if self.char_slots_empty {
            return Err(Error::RowNotFound);
        }
        Ok(self.stored_char())
    }

    async fn character_with_id_fetch(&self, _char_id: u32) -> Result<CharSelectModel, Error> {
        Ok(self.stored_char())
    }

    async fn character_skills(&self, _char_id: u32) -> Result<Vec<KnownSkill>, Error> {
        Ok(vec![])
    }

    async fn characters_update(
        &self,
        _statuses: Vec<&models::status::Status>,
        _snapshots: Vec<models::status::StatusSnapshot>,
        char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        self.saved_char_batches.lock().unwrap().push(char_ids);
        tokio::time::sleep(Duration::from_millis(self.slow_save_millis)).await;
        self.saves_completed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &models::status_bonus::TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn character_load_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
    ) -> Result<models::status_bonus::TemporaryStatusBonuses, Error> {
        Ok(Default::default())
    }

    async fn character_insert(&self, _char_model: &CharInsertModel) -> Result<(), Error> {
        self.character_insert_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
