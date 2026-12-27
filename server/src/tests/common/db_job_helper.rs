use tokio::runtime::Runtime;

use crate::repository::model::item_model::InventoryItemModel;
use crate::server::Server;
use crate::server::db_job_runner::execute;
use crate::server::model::db_job::{AddItemsOrigin, DbJob, DbJobError, RemoveItemsOrigin};
use crate::server::model::events::game_event::{CharacterAddItems, CharacterRemoveItem, CharacterRemoveItems, CharacterSlotCard};
use crate::server::model::item::AddItemFailure;
use crate::server::model::map_instance::MapInstance;
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;
use crate::util::tick::get_tick;

pub fn pickup_item_now(
    server: &Server,
    server_state: &mut ServerState,
    character: &mut Character,
    map_item_id: u32,
    map_instance: &MapInstance,
) {
    let Some(pending) = server
        .server_service()
        .character_pickup_item(server_state, character, map_item_id, map_instance)
    else {
        return;
    };
    let outcome = server
        .runtime()
        .block_on(execute(server.repository.as_ref(), DbJob::AddItems(pending)));
    if let Some(map_item_id) = server
        .server_service()
        .apply_db_job_outcome(Some(character), Some(map_instance), outcome)
    {
        server_state.remove_locked_map_item(map_item_id);
    }
}

pub fn add_items_now(
    service: &InventoryService,
    runtime: &Runtime,
    add_items: CharacterAddItems,
    character: &mut Character,
) -> Result<(), AddItemFailure> {
    let failure = add_items
        .should_perform_check
        .then(|| service.check_can_add(character, &add_items.items).err())
        .flatten();
    let Some(pending) = service.prepare_add_items(character, add_items, AddItemsOrigin::Event) else {
        return Err(failure.unwrap_or(AddItemFailure::Database));
    };
    let result = runtime
        .block_on(
            service
                .repository()
                .character_inventory_update_add(&pending.updates, pending.add_items.buy_cost),
        )
        .map_err(DbJobError::from);
    service.apply_added_items(character, pending, result)
}

pub fn remove_items_now(
    service: &InventoryService,
    runtime: &Runtime,
    remove_items: CharacterRemoveItems,
    character: &mut Character,
) -> Result<Vec<(InventoryItemModel, CharacterRemoveItem)>, String> {
    let Some(pending) = service.prepare_remove_items(character, remove_items, RemoveItemsOrigin::Sell) else {
        return Err("Invalid item removal".to_string());
    };
    let result = runtime
        .block_on(
            service
                .repository()
                .character_inventory_update_remove(character.char_id as i32, &pending.removals, pending.zeny_delta),
        )
        .map_err(DbJobError::from);
    service.apply_removed_items(character, pending, result)
}

pub fn sell_items_now(service: &InventoryService, runtime: &Runtime, character: &mut Character, remove_items: CharacterRemoveItems) {
    let _ = remove_items_now(service, runtime, remove_items, character);
}

pub fn drop_items_now(
    service: &InventoryService,
    runtime: &Runtime,
    character: &mut Character,
    remove_items: CharacterRemoveItems,
    map_instance: &MapInstance,
) {
    if let Ok(items) = remove_items_now(service, runtime, remove_items, character) {
        InventoryService::notify_items_dropped(map_instance, character.char_id, character.x, character.y, items);
    }
}

pub fn slot_card_now(service: &InventoryService, runtime: &Runtime, character: &mut Character, slot_card_args: CharacterSlotCard) {
    let Some(pending) = service.prepare_slot_card(character, slot_card_args) else {
        return;
    };
    let result = runtime
        .block_on(
            service
                .repository()
                .character_slot_card(pending.args.char_id as i32, &pending.card, &pending.equipment),
        )
        .map_err(DbJobError::from);
    service.apply_slot_card(character, pending, result);
}

pub fn set_zeny_now(service: &CharacterService, runtime: &Runtime, character: &mut Character, target: u32) {
    let Some(delta) = service.prepare_script_zeny(character, target) else {
        return;
    };
    let result = runtime
        .block_on(service.repository().character_zeny_add(character.char_id as i32, delta))
        .map_err(DbJobError::from);
    service.apply_script_zeny(character, delta, result);
}

pub fn reload_inventory_now(service: &InventoryService, runtime: &Runtime, character: &mut Character) -> Result<(), DbJobError> {
    let result = runtime
        .block_on(service.repository().character_inventory_fetch(character.char_id as i32))
        .map_err(DbJobError::from);
    let fetched = result.as_ref().map(|_| ()).map_err(Clone::clone);
    service.apply_inventory_reload(character, result);
    fetched
}

pub fn disconnect_now(server: &Server, char_id: u32) {
    let mut state = server.state_mut();
    let Some(job) = server.leave_save_job(state.as_mut(), char_id) else {
        return;
    };
    let outcome = server.runtime().block_on(execute(server.repository.as_ref(), job));
    server.finish_leave_save(state.as_mut(), char_id, 0, outcome);
}

pub fn save_characters_now(service: &CharacterService, runtime: &Runtime, characters: &[&Character]) -> Result<(), sqlx::Error> {
    let save = service.build_characters_save(characters, get_tick());
    runtime.block_on(service.write_characters_save(save))
}
