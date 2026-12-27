use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use models::status::KnownSkill;
use models::status_bonus::TemporaryStatusBonuses;
use sqlx::Error;
use sqlx::postgres::PgQueryResult;

use crate::repository::model::char_model::{CharInsertModel, CharSelectModel};
use crate::repository::model::item_model::{AddedItems, InsertedInventoryRow, InventoryItemModel};
use crate::repository::{
    CameraViewRepository, CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MobRepository,
    Repository, ScriptVariableRepository, on_game_thread,
};
use crate::server::model::camera_view::CameraView;
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate, SavePositionUpdate, StatusUpdate};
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
    pub transient_write_failures: AtomicUsize,
    pub ambiguous_failures: bool,
    pub permanent_failure_column: Option<String>,
    pub write_delay_millis: u64,
    pub writes_started: AtomicUsize,
    pub fail_hotkeys_save: bool,
    pub fail_characters_update: bool,
    pub fail_inventory_fetch: bool,
    pub write_log: Mutex<Vec<String>>,
    pub stored_zeny: AtomicI32,
    pub inventory_delay_millis: u64,
    pub panic_inventory_add: bool,
    pub inventory_add_calls: AtomicUsize,
    pub inventory_remove_calls: AtomicUsize,
    pub slot_card_calls: AtomicUsize,
    pub game_thread_calls: Mutex<Vec<&'static str>>,
    pub stored_inventory: Vec<InventoryItemModel>,
    pub stored_temporary_bonuses: TemporaryStatusBonuses,
    pub character_inventory_fetch_calls: AtomicUsize,
    pub saves_completed_at_char_fetch: Mutex<Vec<usize>>,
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

    pub fn with_transient_write_failures(count: usize) -> Self {
        Self {
            transient_write_failures: AtomicUsize::new(count),
            ..Default::default()
        }
    }

    pub fn write_log(&self) -> Vec<String> {
        self.write_log.lock().unwrap().clone()
    }

    pub fn last_status(&self, char_id: u32, column: &str) -> Option<u32> {
        let prefix = format!("status:{char_id}:{column}=");
        self.write_log()
            .iter()
            .rev()
            .find_map(|entry| entry.strip_prefix(&prefix).and_then(|value| value.parse().ok()))
    }

    pub fn log_count(&self, entry: &str) -> usize {
        self.write_log().iter().filter(|logged| logged.as_str() == entry).count()
    }

    pub fn log_position(&self, prefix: &str) -> Option<usize> {
        self.write_log().iter().position(|logged| logged.starts_with(prefix))
    }

    fn record_call(&self, name: &'static str) {
        if on_game_thread() {
            self.game_thread_calls.lock().unwrap().push(name);
        }
    }

    fn note_saves_completed(&self) {
        let completed = self.saves_completed();
        self.saves_completed_at_char_fetch.lock().unwrap().push(completed);
    }

    pub fn game_thread_calls(&self) -> Vec<&'static str> {
        self.game_thread_calls.lock().unwrap().clone()
    }

    pub fn character_inventory_fetch_calls(&self) -> usize {
        self.character_inventory_fetch_calls.load(Ordering::SeqCst)
    }

    pub fn saves_completed_at_char_fetch(&self) -> Vec<usize> {
        self.saves_completed_at_char_fetch.lock().unwrap().clone()
    }

    async fn inventory_delay(&self) {
        if self.inventory_delay_millis > 0 {
            tokio::time::sleep(Duration::from_millis(self.inventory_delay_millis)).await;
        }
    }

    fn log_write(&self, entry: String) {
        self.write_log.lock().unwrap().push(entry);
    }

    async fn begin_write(&self) -> Result<(), Error> {
        self.writes_started.fetch_add(1, Ordering::SeqCst);
        if self.write_delay_millis > 0 {
            tokio::time::sleep(Duration::from_millis(self.write_delay_millis)).await;
        }
        let injected = self
            .transient_write_failures
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| remaining.checked_sub(1));
        match injected {
            Ok(_) if self.ambiguous_failures => Err(Error::Io(std::io::Error::other("connection reset"))),
            Ok(_) => Err(Error::PoolTimedOut),
            Err(_) => Ok(()),
        }
    }

    fn reject_permanent_column(&self, column: &str) -> Result<(), Error> {
        match &self.permanent_failure_column {
            Some(bad) if bad == column => Err(Error::ColumnNotFound(column.to_string())),
            _ => Ok(()),
        }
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
        self.record_call("load_hotkeys");
        Ok(vec![])
    }

    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        self.record_call("save_hotkeys");
        if self.fail_hotkeys_save {
            return Err(Error::PoolTimedOut);
        }
        Ok(())
    }
}

#[async_trait]
impl CameraViewRepository for MockedRepository {
    async fn load_camera_view(&self, _char_id: u32) -> Result<Option<CameraView>, Error> {
        self.record_call("load_camera_view");
        Ok(None)
    }

    async fn save_camera_view(&self, _char_id: u32, _view: &CameraView) -> Result<(), Error> {
        self.record_call("save_camera_view");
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
        buy_cost: Option<i32>,
    ) -> Result<AddedItems, Error> {
        self.record_call("character_inventory_update_add");
        self.inventory_add_calls.fetch_add(1, Ordering::SeqCst);
        self.inventory_delay().await;
        if self.panic_inventory_add {
            panic!("mocked inventory add panic");
        }
        if self.fail_inventory_add {
            return Err(Error::RowNotFound);
        }
        let zeny = match buy_cost {
            Some(cost) => {
                if self.stored_zeny.load(Ordering::SeqCst) < cost {
                    return Err(Error::RowNotFound);
                }
                Some(self.stored_zeny.fetch_sub(cost, Ordering::SeqCst) - cost)
            }
            None => None,
        };
        Ok(AddedItems {
            rows: mocked_inserted_rows(&self.next_inventory_row_id, inventory_update_items),
            zeny,
        })
    }

    async fn character_inventory_update_remove(
        &self,
        _char_id: i32,
        _removals: &[(i32, i16)],
        zeny_delta: Option<i32>,
    ) -> Result<Option<i32>, Error> {
        self.record_call("character_inventory_update_remove");
        self.inventory_remove_calls.fetch_add(1, Ordering::SeqCst);
        self.inventory_delay().await;
        match zeny_delta {
            Some(zeny) => {
                if (self.stored_zeny.load(Ordering::SeqCst) as i64 + zeny as i64) < 0 {
                    return Err(Error::RowNotFound);
                }
                Ok(Some(self.stored_zeny.fetch_add(zeny, Ordering::SeqCst) + zeny))
            }
            None => Ok(None),
        }
    }

    async fn character_slot_card(
        &self,
        _char_id: i32,
        _card_inventory_item: &InventoryItemModel,
        _equipment_inventory_item: &InventoryItemModel,
    ) -> Result<i32, Error> {
        self.record_call("character_slot_card");
        self.slot_card_calls.fetch_add(1, Ordering::SeqCst);
        self.inventory_delay().await;
        Ok(0)
    }

    async fn character_inventory_consume(&self, consume: DeleteItems) -> Result<(), Error> {
        self.record_call("character_inventory_consume");
        self.begin_write().await?;
        self.log_write(format!("inventory_consume:{}", consume.char_id));
        Ok(())
    }

    async fn character_inventory_fetch(&self, _char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
        self.record_call("character_inventory_fetch");
        self.character_inventory_fetch_calls.fetch_add(1, Ordering::SeqCst);
        self.inventory_delay().await;
        if self.fail_inventory_fetch {
            return Err(Error::PoolTimedOut);
        }
        Ok(self.stored_inventory.clone())
    }

    async fn character_inventory_wearable_item_update(
        &self,
        _char_id: i32,
        _items: Vec<InventoryItemModel>,
    ) -> Result<PgQueryResult, Error> {
        self.record_call("character_inventory_wearable_item_update");
        self.begin_write().await?;
        self.log_write("equipped_update".to_string());
        Ok(Default::default())
    }
}

#[async_trait]
impl CharacterRepository for MockedRepository {
    async fn character_save_position(&self, char_id: u32, map_name: String, x: u16, y: u16) -> Result<(), Error> {
        self.record_call("character_save_position");
        self.begin_write().await?;
        self.log_write(format!("position:{char_id}:{map_name}:{x}:{y}"));
        Ok(())
    }

    async fn character_update_status(&self, char_id: u32, db_column: String, value: u32) -> Result<(), Error> {
        self.record_call("character_update_status");
        self.begin_write().await?;
        self.reject_permanent_column(&db_column)?;
        self.log_write(format!("status:{char_id}:{db_column}={value}"));
        Ok(())
    }

    async fn characters_apply_updates(&self, positions: &[SavePositionUpdate], statuses: &[StatusUpdate<u32>]) -> Result<(), Error> {
        self.record_call("characters_apply_updates");
        if positions.is_empty() && statuses.is_empty() {
            return Ok(());
        }
        self.begin_write().await?;
        for status in statuses {
            self.reject_permanent_column(&status.db_column)?;
        }
        self.log_write("batch".to_string());
        for position in positions {
            self.log_write(format!(
                "position:{}:{}:{}:{}",
                position.char_id,
                crate::Map::name_without_ext(&position.map_name),
                position.x,
                position.y
            ));
        }
        for status in statuses {
            self.log_write(format!("status:{}:{}={}", status.char_id, status.db_column, status.value));
        }
        Ok(())
    }

    async fn character_reset_skills(&self, char_id: i32, _skills: Vec<i32>) -> Result<(), Error> {
        self.record_call("character_reset_skills");
        self.begin_write().await?;
        self.log_write(format!("reset_skills:{char_id}"));
        Ok(())
    }

    async fn character_allocate_skill_point(&self, char_id: i32, skill_id: i32, _increment: u8) -> Result<(), Error> {
        self.record_call("character_allocate_skill_point");
        self.begin_write().await?;
        self.log_write(format!("skill_up:{char_id}:{skill_id}"));
        Ok(())
    }

    async fn character_zeny_add(&self, _char_id: i32, delta: i32) -> Result<Option<i32>, Error> {
        self.record_call("character_zeny_add");
        self.inventory_delay().await;
        let current = self.stored_zeny.load(Ordering::SeqCst);
        if (current as i64 + delta as i64) < 0 {
            return Ok(None);
        }
        Ok(Some(self.stored_zeny.fetch_add(delta, Ordering::SeqCst) + delta))
    }

    async fn character_fetch(&self, _account_id: u32, _char_num: u8) -> Result<CharSelectModel, Error> {
        self.record_call("character_fetch");
        self.character_fetch_calls.fetch_add(1, Ordering::SeqCst);
        self.note_saves_completed();
        if self.char_slots_empty {
            return Err(Error::RowNotFound);
        }
        Ok(self.stored_char())
    }

    async fn character_with_id_fetch(&self, _char_id: u32) -> Result<CharSelectModel, Error> {
        self.record_call("character_with_id_fetch");
        self.note_saves_completed();
        Ok(self.stored_char())
    }

    async fn character_skills(&self, _char_id: u32) -> Result<Vec<KnownSkill>, Error> {
        self.record_call("character_skills");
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
        self.record_call("characters_update");
        if self.fail_characters_update {
            return Err(Error::PoolTimedOut);
        }
        self.saved_char_batches.lock().unwrap().push(char_ids.clone());
        tokio::time::sleep(Duration::from_millis(self.slow_save_millis)).await;
        self.log_write(format!(
            "characters_update:{}",
            char_ids.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",")
        ));
        self.saves_completed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &models::status_bonus::TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        self.record_call("character_save_temporary_bonus");
        Ok(())
    }

    async fn character_load_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
    ) -> Result<models::status_bonus::TemporaryStatusBonuses, Error> {
        self.record_call("character_load_temporary_bonus");
        self.inventory_delay().await;
        Ok(self.stored_temporary_bonuses.clone())
    }

    async fn character_insert(&self, _char_model: &CharInsertModel) -> Result<(), Error> {
        self.record_call("character_insert");
        self.character_insert_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
