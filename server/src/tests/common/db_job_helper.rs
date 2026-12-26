use crate::server::Server;
use crate::server::db_job_runner::execute;
use crate::server::model::db_job::DbJob;
use crate::server::model::map_instance::MapInstance;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;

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
