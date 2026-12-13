#[cfg(test)]
mod battle_service_test;
#[cfg(test)]
mod character_service_tests;
#[cfg(test)]
pub mod common;
#[cfg(test)]
mod connection_test;
#[cfg(test)]
mod fov_grid_test;
#[cfg(test)]
mod ghost_integration_test;
#[cfg(test)]
mod inventory_db_test;
#[cfg(test)]
mod inventory_service_test;
#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod inventory_tx_test;
#[cfg(test)]
mod item_service_test;
#[cfg(test)]
mod login_repository_test;
#[cfg(test)]
mod map_instance_loop_integration_test;
#[cfg(test)]
mod map_instance_service_test;
#[cfg(test)]
mod map_loader_test;
#[cfg(test)]
mod mentorship_test;
#[cfg(test)]
mod mob_service_test;
#[cfg(test)]
mod move_mode_test;
#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod outbound_test;
#[cfg(test)]
mod packet_parser_test;
#[cfg(test)]
mod persistence_test;
#[cfg(test)]
mod request_handler_atcommand_test;
#[cfg(test)]
mod request_handler_char_test;
#[cfg(test)]
mod request_handler_login_test;
#[cfg(test)]
mod request_handler_map_test;
#[cfg(test)]
mod server_service_test;
#[cfg(test)]
mod skill_service_test;
#[cfg(test)]
mod skill_tree_service_test;
#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod state_access_test;
#[cfg(test)]
mod status_effect_client_test;
#[cfg(test)]
mod status_effect_debuff_test;
#[cfg(test)]
mod status_effect_source_test;
#[cfg(test)]
mod status_effect_test;
#[cfg(test)]
mod status_service_test;
#[cfg(test)]
mod test_context_tests;
#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
pub(crate) mod world_loop_test;
