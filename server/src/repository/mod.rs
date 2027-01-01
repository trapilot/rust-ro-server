mod camera_view_repository;
pub mod character_repository;
mod hotkey_repository;
pub mod inventory_repository;
pub mod item_repository;
pub mod login_repository;
pub mod migration;
pub mod mob_repository;
pub mod model;
pub mod persistence_error;
pub mod script_variable_repository;

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use configuration::configuration::DatabaseConfig;
use models::status::{KnownSkill, Status, StatusSnapshot};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgQueryResult};
use sqlx::{Error, PgPool};
use tokio::runtime::Runtime;

use crate::repository::login_repository::LoginAccount;
use crate::repository::model::char_model::{CharDeleteInfo, CharInsertModel, CharSelectModel, CharacterInfoNeoUnionWrapped};
use crate::repository::model::item_model::{AddedItems, GetItemModel, InventoryItemModel, ItemBuySellModel, ItemModel};
use crate::repository::model::mob_model::MobModel;
use crate::server::model::camera_view::CameraView;
use crate::server::model::events::persistence_event::{DeleteItems, InventoryItemUpdate, SavePositionUpdate, StatusUpdate};
use crate::server::model::hotkey::Hotkey;
use crate::server::script::Value;

pub struct PgRepository {
    pub pool: PgPool,
    pub game_pool: PgPool,
    pub runtime: Arc<Runtime>,
}

thread_local! {
    static ON_GAME_THREAD: Cell<bool> = const { Cell::new(false) };
}

tokio::task_local! {
    static IN_GAME_CONTEXT: ();
}

pub async fn in_game_context<F: std::future::Future>(future: F) -> F::Output {
    IN_GAME_CONTEXT.scope((), future).await
}

#[cfg(test)]
pub fn on_game_thread() -> bool {
    ON_GAME_THREAD.with(Cell::get)
}

pub fn mark_game_thread(on: bool) {
    ON_GAME_THREAD.with(|flag| flag.set(on));
}

pub fn with_shared_pool<R>(f: impl FnOnce() -> R) -> R {
    let previous = ON_GAME_THREAD.with(|flag| flag.replace(false));
    let result = f();
    ON_GAME_THREAD.with(|flag| flag.set(previous));
    result
}

impl PgRepository {
    pub(crate) fn pool_options(configuration: &DatabaseConfig) -> PgPoolOptions {
        PgPoolOptions::new()
            .min_connections(configuration.max_connections)
            .max_connections(configuration.max_connections)
            .idle_timeout(Some(Duration::from_secs(60 * 60)))
            .max_lifetime(Some(Duration::from_secs(120 * 60)))
            .acquire_timeout(Duration::from_millis(configuration.acquire_timeout_ms))
    }

    fn game_pool_options(configuration: &DatabaseConfig) -> PgPoolOptions {
        PgPoolOptions::new()
            .min_connections(configuration.game_max_connections)
            .max_connections(configuration.game_max_connections)
            .idle_timeout(Some(Duration::from_secs(60 * 60)))
            .max_lifetime(Some(Duration::from_secs(120 * 60)))
            .acquire_timeout(Duration::from_millis(configuration.game_acquire_timeout_ms))
    }

    pub(crate) fn game_connect_options(base: PgConnectOptions, statement_timeout_ms: u64) -> PgConnectOptions {
        base.options([("statement_timeout", statement_timeout_ms.to_string())])
    }

    fn connect_options(configuration: &DatabaseConfig) -> Result<(PgConnectOptions, PgConnectOptions), Error> {
        // Queries omit the schema, and the default search_path only finds it when the user is named `ragnarok`.
        let shared = Self::connection_url(configuration)?
            .parse::<PgConnectOptions>()?
            .options([("search_path", "ragnarok,public")]);
        let game = Self::game_connect_options(shared.clone(), configuration.game_statement_timeout_ms);
        Ok((shared, game))
    }

    pub(crate) fn pool(&self) -> &PgPool {
        if ON_GAME_THREAD.with(Cell::get) || IN_GAME_CONTEXT.try_with(|_| ()).is_ok() {
            &self.game_pool
        } else {
            &self.pool
        }
    }

    pub fn from_pools(pool: PgPool, game_pool: PgPool, runtime: Arc<Runtime>) -> PgRepository {
        PgRepository { runtime, pool, game_pool }
    }

    pub(crate) fn connection_url(configuration: &DatabaseConfig) -> Result<String, Error> {
        let password = configuration
            .password
            .as_ref()
            .ok_or_else(|| Error::Configuration("database password is missing".into()))?;
        Ok(format!(
            "postgresql://{}:{}@{}:{}/{}", //?keepalives=1&keepalives_idle=7200
            configuration.username, password, configuration.host, configuration.port, configuration.db
        ))
    }

    pub async fn new_pg(configuration: &DatabaseConfig, runtime: Arc<Runtime>) -> Result<PgRepository, Error> {
        let (shared, game) = Self::connect_options(configuration)?;
        let pool = Self::pool_options(configuration).connect_with(shared).await?;
        let game_pool = Self::game_pool_options(configuration).connect_with(game).await?;
        Ok(PgRepository { runtime, pool, game_pool })
    }

    #[allow(dead_code)]
    pub fn new_pg_lazy(configuration: &DatabaseConfig, runtime: Arc<Runtime>) -> Result<PgRepository, Error> {
        let (shared, game) = Self::connect_options(configuration)?;
        let pool = Self::pool_options(configuration).connect_lazy_with(shared);
        let game_pool = Self::game_pool_options(configuration).connect_lazy_with(game);
        Ok(PgRepository { runtime, pool, game_pool })
    }
}

pub trait Repository:
    Sync
    + Send
    + CharacterRepository
    + ItemRepository
    + InventoryRepository
    + MobRepository
    + ScriptVariableRepository
    + LoginRepository
    + HotKeyRepository
    + CameraViewRepository
{
}

impl Repository for PgRepository {}

#[async_trait]
pub trait LoginRepository {
    async fn login(&self, _username: String, _password: String) -> Result<LoginAccount, Error> {
        todo!()
    }
}

#[async_trait]
pub trait CharacterRepository {
    async fn characters_list_for_simulator(&self) -> Result<Vec<CharSelectModel>, Error> {
        todo!()
    }
    async fn character_insert(&self, _char_model: &CharInsertModel) -> Result<(), Error> {
        todo!()
    }
    async fn character_info(&self, _account_id: i32, _char_name: &str) -> Result<CharacterInfoNeoUnionWrapped, Error> {
        todo!()
    }
    async fn characters_info(&self, _account_id: u32) -> Vec<CharacterInfoNeoUnionWrapped> {
        todo!()
    }
    async fn character_delete_reserved(&self, _account_id: u32, _char_id: u32, _delay_secs: u32) -> Result<Option<i32>, Error> {
        todo!()
    }
    async fn character_delete_cancel(&self, _account_id: u32, _char_id: u32) -> Result<bool, Error> {
        todo!()
    }
    async fn character_delete_info(&self, _account_id: u32, _char_id: u32) -> Result<Option<CharDeleteInfo>, Error> {
        todo!()
    }
    async fn character_delete(&self, _char_id: u32) -> Result<(), Error> {
        todo!()
    }
    async fn character_save_position(&self, _char_id: u32, _map_name: String, _x: u16, _y: u16) -> Result<(), Error> {
        todo!()
    }
    async fn character_update_status(&self, _char_id: u32, _db_column: String, _value: u32) -> Result<(), Error> {
        todo!()
    }
    async fn characters_apply_updates(&self, _positions: &[SavePositionUpdate], _statuses: &[StatusUpdate<u32>]) -> Result<(), Error> {
        todo!()
    }
    async fn character_zeny_add(&self, _char_id: i32, _delta: i32) -> Result<Option<i32>, Error> {
        todo!()
    }
    async fn character_allocated_skill_points(&self, _char_id: u32) -> Result<i32, Error> {
        todo!()
    }
    async fn character_skills(&self, _char_id: u32) -> Result<Vec<KnownSkill>, Error> {
        todo!()
    }
    async fn character_fetch(&self, _account_id: u32, _char_num: u8) -> Result<CharSelectModel, Error> {
        todo!()
    }
    async fn character_with_id_fetch(&self, _char_id: u32) -> Result<CharSelectModel, Error> {
        todo!()
    }
    async fn character_reset_skills(&self, _char_id: i32, _skills: Vec<i32>) -> Result<(), Error> {
        todo!()
    }
    async fn character_allocate_skill_point(&self, _char_id: i32, _skill_id: i32, _increment: u8) -> Result<(), Error> {
        todo!()
    }
    async fn characters_update(
        &self,
        statuses: Vec<&Status>,
        _statuses: Vec<StatusSnapshot>,
        _char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        todo!()
    }
    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &models::status_bonus::TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        todo!()
    }
    async fn character_load_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
    ) -> Result<models::status_bonus::TemporaryStatusBonuses, Error> {
        todo!()
    }
}

#[async_trait]
pub trait InventoryRepository {
    async fn character_inventory_update_add(
        &self,
        _inventory_update_items: &[InventoryItemUpdate],
        _buy_cost: Option<i32>,
    ) -> Result<AddedItems, Error> {
        todo!()
    }
    async fn character_inventory_update_remove(
        &self,
        _char_id: i32,
        _removals: &[(i32, i16)],
        _zeny_delta: Option<i32>,
    ) -> Result<Option<i32>, Error> {
        todo!()
    }
    async fn character_inventory_consume(&self, _consume: DeleteItems) -> Result<(), Error> {
        todo!()
    }
    async fn character_inventory_fetch(&self, _char_id: i32) -> Result<Vec<InventoryItemModel>, Error> {
        todo!()
    }
    async fn character_inventory_wearable_item_update(
        &self,
        _char_id: i32,
        _items: Vec<InventoryItemModel>,
    ) -> Result<PgQueryResult, Error> {
        todo!()
    }
    async fn character_slot_card(
        &self,
        _char_id: i32,
        _card_inventory_item: &InventoryItemModel,
        _equipment_inventory_item: &InventoryItemModel,
    ) -> Result<i32, Error> {
        todo!()
    }
}

#[async_trait]
pub trait CameraViewRepository {
    async fn load_camera_view(&self, _char_id: u32) -> Result<Option<CameraView>, Error> {
        todo!()
    }
    async fn save_camera_view(&self, _char_id: u32, _view: &CameraView) -> Result<(), Error> {
        todo!()
    }
}

#[async_trait]
pub trait HotKeyRepository {
    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        todo!()
    }
    async fn load_hotkeys(&self, _char_id: u32) -> Result<Vec<Hotkey>, Error> {
        todo!()
    }
}

#[async_trait]
pub trait ItemRepository: Sync + Send {
    async fn item_buy_sell_fetch_all_where_ids(&self, _ids: Vec<i32>) -> Result<Vec<ItemBuySellModel>, Error> {
        todo!()
    }
    async fn get_items(&self, _ids_or_names: Vec<Value>) -> Result<Vec<GetItemModel>, Error> {
        todo!()
    }
    async fn get_weight(&self, _ids: Vec<i32>) -> Result<Vec<(i32, i32)>, Error> {
        todo!()
    }
    async fn get_all_items(&self) -> Result<Vec<ItemModel>, Error> {
        todo!()
    }
    async fn update_script_compilation(&self, _to_update: Vec<(i32, Vec<u8>, u128)>) -> Result<(), Error> {
        todo!()
    }
}

#[async_trait]
pub trait MobRepository {
    async fn get_all_mobs(&self) -> Result<Vec<MobModel>, Error> {
        todo!()
    }
}

pub trait ScriptVariableRepository {
    fn script_variable_char_num_save(&self, _char_id: u32, _key: String, _index: u32, _value: i32) {
        todo!()
    }
    fn script_variable_char_str_save(&self, _char_id: u32, _key: String, _index: u32, _value: String) {
        todo!()
    }
    fn script_variable_account_num_save(&self, _account_id: u32, _key: String, _index: u32, _value: i32) {
        todo!()
    }
    fn script_variable_account_str_save(&self, _account_id: u32, _key: String, _index: u32, _value: String) {
        todo!()
    }
    fn script_variable_server_num_save(&self, _varname: String, _index: u32, _value: i32) {
        todo!()
    }
    fn script_variable_server_str_save(&self, _varname: String, _index: u32, _value: String) {
        todo!()
    }
    fn script_variable_char_str_fetch_one(&self, _char_id: u32, _variable_name: String, _index: u32) -> String {
        todo!()
    }
    fn script_variable_char_num_fetch_one(&self, _char_id: u32, _variable_name: String, _index: u32) -> i32 {
        todo!()
    }
    fn script_variable_account_str_fetch_one(&self, _account_id: u32, _variable_name: String, _index: u32) -> String {
        todo!()
    }
    fn script_variable_account_num_fetch_one(&self, _account_id: u32, _variable_name: String, _index: u32) -> i32 {
        todo!()
    }
    fn script_variable_server_str_fetch_one(&self, _variable_name: String, _index: u32) -> String {
        todo!()
    }
    fn script_variable_server_num_fetch_one(&self, _variable_name: String, _index: u32) -> i32 {
        todo!()
    }
    fn script_variable_char_str_fetch_all(&self, _char_id: u32, _variable_name: String) -> Vec<(u32, String)> {
        todo!()
    }
    fn script_variable_char_num_fetch_all(&self, _char_id: u32, _variable_name: String) -> Vec<(u32, i32)> {
        todo!()
    }
    fn script_variable_account_str_fetch_all(&self, _account_id: u32, _variable_name: String) -> Vec<(u32, String)> {
        todo!()
    }
    fn script_variable_account_num_fetch_all(&self, _account_id: u32, _variable_name: String) -> Vec<(u32, i32)> {
        todo!()
    }
    fn script_variable_server_str_fetch_all(&self, _variable_name: String) -> Vec<(u32, String)> {
        todo!()
    }
    fn script_variable_server_num_fetch_all(&self, _variable_name: String) -> Vec<(u32, i32)> {
        todo!()
    }
}
