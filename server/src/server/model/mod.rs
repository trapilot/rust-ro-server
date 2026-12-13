pub mod action;
pub mod events;
pub mod fov_grid;
pub mod hotkey;
pub mod item;
pub mod map;
pub mod map_instance;
pub mod map_instance_view;
pub mod map_item;
pub mod mentorship;
pub mod mob_spawn;
pub use movement;
pub use movement::{path, position};
pub mod move_mode;
pub mod request;
pub mod response;
pub mod script;
pub mod session;
pub mod status;
pub mod status_effect;
pub mod tasks_queue;
pub mod warp;

pub trait Npc {
    fn get_map_name(&self) -> String;
}
