use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicI8;
use std::sync::{Arc, RwLock};

use models::status::StatusSnapshot;
use movement::position::Position;

use crate::server::model::connection::Connection;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::map::MAP_EXT;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems, ToMapItem, ToMapItemSnapshot};
use crate::server::model::request::Request;
use crate::server::model::script::Script;
use crate::server::model::session::{Session, Sessions};
use crate::server::state::character::Character;
use crate::server::state::map_instance_view::{FovGrid, MapInstanceView};
use crate::util::hasher::NoopHasherU32;

pub struct DirectoryEntry {
    pub connection: Option<Arc<Connection>>,
    pub x: u16,
    pub y: u16,
}

#[derive(Default)]
pub struct CharacterDirectory {
    by_char: HashMap<u32, DirectoryEntry, NoopHasherU32>,
    // map name without ext -> instance id -> (char_id, x, y), in-game characters only
    by_map: HashMap<String, Vec<Vec<(u32, u16, u16)>>>,
}

impl CharacterDirectory {
    pub fn entry(&self, char_id: u32) -> Option<&DirectoryEntry> {
        self.by_char.get(&char_id)
    }

    pub fn characters_in(&self, map_name: &str, map_instance_id: u8) -> &[(u32, u16, u16)] {
        self.by_map
            .get(map_name_without_ext(map_name))
            .and_then(|instances| instances.get(map_instance_id as usize))
            .map_or(&[], Vec::as_slice)
    }
}

pub const MAX_DEFERRED_CLIENT_REQUESTS: usize = 32;

#[derive(Default)]
pub struct DbGate {
    job_id: Option<u64>,
    deferred: VecDeque<GameEvent>,
    deferred_client_requests: usize,
    overflow_logged: bool,
}

pub struct ServerState {
    map_items: MapItems,
    map_instances: HashMap<String, Vec<Arc<MapInstance>>>,
    map_instances_count: AtomicI8,
    sessions: Arc<RwLock<Sessions>>,
    characters: HashMap<u32, Character, NoopHasherU32>,
    leaving_characters: HashMap<u32, Character, NoopHasherU32>,
    fov_grids: HashMap<String, Vec<FovGrid>>,
    fov_generation: u64,
    mobs_fov_groups: HashMap<String, Vec<Vec<MapItemSnapshot>>>,
    characters_dirty: bool,
    db_gates: HashMap<u32, DbGate, NoopHasherU32>,
    next_db_job_id: u64,
    locked_map_item: HashSet<u32, NoopHasherU32>, /* map item that should be removed from map instance, in next tick, avoid to use them
                                                   * meanwhile. */
}

unsafe impl Sync for ServerState {}
unsafe impl Send for ServerState {}

impl ServerState {
    pub fn new(map_items: MapItems) -> Self {
        Self {
            map_items,
            map_instances: Default::default(),
            map_instances_count: Default::default(),
            sessions: Arc::new(RwLock::new(Sessions::default())),
            characters: Default::default(),
            leaving_characters: Default::default(),
            fov_grids: Default::default(),
            fov_generation: 0,
            mobs_fov_groups: Default::default(),
            characters_dirty: false,
            db_gates: Default::default(),
            next_db_job_id: 0,
            locked_map_item: Default::default(),
        }
    }

    pub fn fov_grid(&self, map_name: &str, map_instance_id: u8) -> Option<&FovGrid> {
        self.fov_grids.get(map_name).and_then(|grids| grids.get(map_instance_id as usize))
    }

    pub fn take_mobs_fov_groups(&mut self) -> HashMap<String, Vec<Vec<MapItemSnapshot>>> {
        std::mem::take(&mut self.mobs_fov_groups)
    }

    pub fn set_mobs_fov_groups(&mut self, groups: HashMap<String, Vec<Vec<MapItemSnapshot>>>) {
        self.mobs_fov_groups = groups;
    }

    pub fn advance_fov_generation(&mut self) -> u64 {
        self.fov_generation += 1;
        self.fov_generation
    }

    pub fn rebuild_fov_grid(&mut self, instance: &MapInstance, view: &MapInstanceView, cell: u16, generation: u64) {
        let map_name = instance.name();
        if !self.fov_grids.contains_key(map_name) {
            self.fov_grids.insert(map_name.to_string(), Vec::new());
        }
        let grids = self.fov_grids.get_mut(map_name).unwrap();
        let instance_index = instance.id() as usize;
        if grids.len() <= instance_index {
            grids.resize_with(instance_index + 1, Default::default);
        }
        grids[instance_index].rebuild(
            instance.x_size(),
            instance.y_size(),
            cell,
            fov_items(&self.characters, Some(instance), view),
            generation,
        );
    }

    pub fn get_character_unsafe(&self, char_id: u32) -> &Character {
        self.characters.get(&char_id).unwrap()
    }

    pub fn get_character(&self, char_id: u32) -> Option<&Character> {
        self.characters.get(&char_id)
    }

    pub fn get_character_from_context_unsafe(&self, context: &Request) -> &Character {
        let char_id = context.session().char_id.unwrap();
        self.characters.get(&char_id).unwrap()
    }

    #[allow(clippy::result_large_err)]
    pub fn insert_character(&mut self, character: Character) -> Result<(), Character> {
        if self.character_present(character.char_id) {
            return Err(character);
        }
        self.map_items.insert(character.char_id, character.to_map_item());
        self.characters.insert(character.char_id, character);
        self.characters_dirty = true;
        Ok(())
    }

    pub fn open_db_gate(&mut self, char_id: u32) -> u64 {
        self.next_db_job_id += 1;
        let job_id = self.next_db_job_id;
        self.db_gates.entry(char_id).or_default().job_id = Some(job_id);
        job_id
    }

    pub fn db_gate_holds(&self, char_id: u32) -> bool {
        self.db_gates.get(&char_id).is_some_and(|gate| gate.job_id.is_some())
    }

    pub fn db_gate_job_id(&self, char_id: u32) -> Option<u64> {
        self.db_gates.get(&char_id).and_then(|gate| gate.job_id)
    }

    pub fn defer_on_db_gate(&mut self, char_id: u32, event: GameEvent) -> bool {
        let gate = self.db_gates.entry(char_id).or_default();
        if event.is_client_request() {
            if gate.deferred_client_requests >= MAX_DEFERRED_CLIENT_REQUESTS {
                return false;
            }
            gate.deferred_client_requests += 1;
        }
        gate.deferred.push_back(event);
        true
    }

    pub fn first_overflow_on_db_gate(&mut self, char_id: u32) -> bool {
        self.db_gates
            .get_mut(&char_id)
            .is_some_and(|gate| !std::mem::replace(&mut gate.overflow_logged, true))
    }

    pub fn finish_db_job(&mut self, char_id: u32, job_id: u64) -> bool {
        let Some(gate) = self.db_gates.get_mut(&char_id) else {
            return false;
        };
        if gate.job_id != Some(job_id) {
            return false;
        }
        gate.job_id = None;
        if gate.deferred.is_empty() {
            self.db_gates.remove(&char_id);
        }
        true
    }

    pub fn next_deferred(&mut self, char_id: u32) -> Option<GameEvent> {
        let gate = self.db_gates.get_mut(&char_id)?;
        if gate.job_id.is_some() {
            return None;
        }
        let event = gate.deferred.pop_front();
        if event.as_ref().is_some_and(GameEvent::is_client_request) {
            gate.deferred_client_requests -= 1;
        }
        if gate.deferred.is_empty() {
            self.db_gates.remove(&char_id);
        }
        event
    }

    pub fn park_leaving_character(&mut self, char_id: u32) -> Option<&Character> {
        let character = self.characters.remove(&char_id)?;
        self.characters_dirty = true;
        Some(&*self.leaving_characters.entry(char_id).or_insert(character))
    }

    pub fn take_leaving_character(&mut self, char_id: u32) -> Option<Character> {
        self.leaving_characters.remove(&char_id)
    }

    pub fn character_present(&self, char_id: u32) -> bool {
        self.characters.contains_key(&char_id) || self.leaving_characters.contains_key(&char_id)
    }

    pub fn leaving_characters(&self) -> impl Iterator<Item = &Character> {
        self.leaving_characters.values()
    }

    pub fn remove_character(&mut self, char_id: u32) -> Option<Character> {
        self.characters_dirty = true;
        self.characters.remove(&char_id)
    }

    pub fn take_characters_dirty(&mut self) -> bool {
        std::mem::take(&mut self.characters_dirty)
    }

    pub fn build_directory(&self) -> CharacterDirectory {
        let sessions = self.sessions.read().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut directory = CharacterDirectory {
            by_char: HashMap::with_capacity_and_hasher(self.characters.len(), Default::default()),
            by_map: HashMap::new(),
        };
        for character in self.characters.values() {
            let connection = sessions
                .get(character.account_id)
                .and_then(|session| session.map_server_socket.clone());
            directory.by_char.insert(
                character.char_id,
                DirectoryEntry {
                    connection,
                    x: character.x(),
                    y: character.y(),
                },
            );
            if !character.loaded_from_client_side {
                continue;
            }
            let map_name = map_name_without_ext(character.current_map_name());
            if !directory.by_map.contains_key(map_name) {
                directory.by_map.insert(map_name.to_string(), Vec::new());
            }
            let instances = directory.by_map.get_mut(map_name).unwrap();
            let instance_index = character.current_map_instance() as usize;
            if instances.len() <= instance_index {
                instances.resize_with(instance_index + 1, Vec::new);
            }
            instances[instance_index].push((character.char_id, character.x(), character.y()));
        }
        directory
    }

    pub fn insert_map_item(&mut self, id: u32, map_item: MapItem) {
        self.map_items.insert(id, map_item);
    }

    pub fn sessions(&self) -> &Arc<RwLock<Sessions>> {
        &self.sessions
    }

    pub fn characters(&self) -> &HashMap<u32, Character, NoopHasherU32> {
        &self.characters
    }

    pub fn characters_mut(&mut self) -> &mut HashMap<u32, Character, NoopHasherU32> {
        &mut self.characters
    }

    pub fn map_instances(&self) -> &HashMap<String, Vec<Arc<MapInstance>>> {
        &self.map_instances
    }

    pub fn map_instances_mut(&mut self) -> &mut HashMap<String, Vec<Arc<MapInstance>>> {
        &mut self.map_instances
    }

    pub fn map_instances_count(&self) -> &AtomicI8 {
        &self.map_instances_count
    }

    pub fn insert_locked_map_item(&mut self, id: u32) {
        self.locked_map_item.insert(id);
    }

    pub fn contains_locked_map_item(&self, id: u32) -> bool {
        self.locked_map_item.contains(&id)
    }

    pub fn remove_locked_map_item(&mut self, id: u32) {
        self.locked_map_item.remove(&id);
    }

    #[inline]
    pub fn get_map_instance_from_character(&self, character: &Character) -> Option<Arc<MapInstance>> {
        self.get_map_instance(character.current_map_name(), character.current_map_instance())
    }

    #[inline]
    pub fn get_map_instance(&self, map_name: &String, map_instance_id: u8) -> Option<Arc<MapInstance>> {
        let map_name = if map_name.ends_with(MAP_EXT) {
            &map_name[..(map_name.len() - 4)]
        } else {
            map_name.as_str()
        };

        if let Some(instances) = self.map_instances().get(map_name) {
            for (id, map_instance) in instances.iter().enumerate() {
                if map_instance_id == id as u8 {
                    return Some(map_instance.clone());
                }
            }
        }
        None
    }

    #[inline]
    pub fn map_item_x_y(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<Position> {
        match map_item.object_type() {
            MapItemType::Character => {
                let characters = self.characters();
                if let Some(character) = characters.get(&map_item.id()) {
                    return Some(Position {
                        x: character.x(),
                        y: character.y(),
                        dir: 3,
                    }); // TODO add dir to character
                }
                None
            }
            MapItemType::Mob => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(mob) = map_instance.view().get_mob(map_item.id()) {
                        return Some(Position {
                            x: mob.x(),
                            y: mob.y(),
                            dir: 3,
                        }); // TODO add dir to character
                    }
                }
                None
            }
            MapItemType::Warp => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(warp) = map_instance.get_warp(map_item.id()) {
                        return Some(Position {
                            x: warp.x(),
                            y: warp.y(),
                            dir: 0,
                        });
                    }
                }
                None
            }
            MapItemType::Unknown => None,
            MapItemType::Npc => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(script) = map_instance.get_script(map_item.id()) {
                        return Some(Position {
                            x: script.x(),
                            y: script.y(),
                            dir: script.dir(),
                        });
                    }
                }
                None
            }
            MapItemType::DroppedItem => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(dropped_item) = map_instance.view().get_dropped_item(map_item.id()) {
                        return Some(Position {
                            x: dropped_item.x(),
                            y: dropped_item.y(),
                            dir: 0,
                        });
                    }
                }
                None
            }
        }
    }

    #[inline]
    pub fn map_item_name(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<String> {
        match map_item.object_type() {
            MapItemType::Character => {
                let characters = self.characters();
                if let Some(character) = characters.get(&map_item.id()) {
                    return Some(character.name.clone()); // TODO add dir to character
                }
                None
            }
            MapItemType::Mob => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(mob) = map_instance.view().get_mob(map_item.id()) {
                        return Some(mob.name_english.to_string()); // TODO add dir to character
                    }
                }
                None
            }
            MapItemType::Warp => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(warp) = map_instance.get_warp(map_item.id()) {
                        return Some(warp.name);
                    }
                }
                None
            }
            MapItemType::Unknown => None,
            MapItemType::Npc => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(script) = map_instance.get_script(map_item.id()) {
                        return Some(script.name().clone());
                    }
                }
                None
            }
            MapItemType::DroppedItem => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(dropped_item) = map_instance.view().get_dropped_item(map_item.id()) {
                        return Some(dropped_item.item_id().to_string());
                    }
                }
                None
            }
        }
    }

    #[inline]
    pub fn map_item(&self, map_item_id: u32, map_name: &String, map_instance_id: u8) -> Option<MapItem> {
        let characters = self.characters();
        if let Some(character) = characters.get(&map_item_id) {
            return Some(character.to_map_item());
        }
        if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
            if let Some(mob) = map_instance.view().get_mob(map_item_id) {
                return Some(mob.to_map_item());
            }
            if let Some(warp) = map_instance.get_warp(map_item_id) {
                return Some(warp.to_map_item());
            }
            if let Some(script) = map_instance.get_script(map_item_id) {
                return Some(script.to_map_item());
            }
        }
        None
    }

    pub fn map_item_script(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<Arc<Script>> {
        match map_item.object_type() {
            MapItemType::Npc => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(script) = map_instance.get_script(map_item.id()) {
                        return Some(script);
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn map_item_character(&self, map_item: &MapItem) -> Option<&Character> {
        match map_item.object_type() {
            MapItemType::Character => return Some(self.get_character_unsafe(map_item.id())),
            _ => None,
        }
    }

    pub fn map_item_mob_status(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<StatusSnapshot> {
        match map_item.object_type() {
            MapItemType::Mob => {
                if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
                    if let Some(mob) = map_instance.view().get_mob(map_item.id()) {
                        return Some(StatusSnapshot::clone(&mob.status));
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn map_item_snapshot(&self, map_item_id: u32, map_name: &String, map_instance_id: u8) -> Option<MapItemSnapshot> {
        let characters = self.characters();
        if let Some(character) = characters.get(&map_item_id) {
            return Some(character.to_map_item_snapshot());
        }
        if let Some(map_instance) = self.get_map_instance(map_name, map_instance_id) {
            if let Some(mob) = map_instance.view().get_mob(map_item_id) {
                return Some(mob.to_map_item_snapshot());
            }
            if let Some(_warp) = map_instance.get_warp(map_item_id) {
                return None;
            }
            if let Some(_script) = map_instance.get_script(map_item_id) {
                return None;
            }
        }
        None
    }
}

pub(crate) fn fov_items<'a>(
    characters: &'a HashMap<u32, Character, NoopHasherU32>,
    instance: Option<&'a MapInstance>,
    view: &'a MapInstanceView,
) -> impl Iterator<Item = (MapItem, Position)> + 'a {
    view.map_items().values().filter_map(move |item| {
        let position = match item.object_type() {
            MapItemType::Character => characters.get(&item.id()).map(|character| Position {
                x: character.x(),
                y: character.y(),
                dir: 3,
            }),
            MapItemType::Mob => view.get_mob(item.id()).map(|mob| Position {
                x: mob.x(),
                y: mob.y(),
                dir: 3,
            }),
            MapItemType::Warp => instance?.get_warp(item.id()).map(|warp| Position {
                x: warp.x(),
                y: warp.y(),
                dir: 0,
            }),
            MapItemType::Npc => instance?.get_script(item.id()).map(|script| Position {
                x: script.x(),
                y: script.y(),
                dir: script.dir(),
            }),
            MapItemType::DroppedItem => view.get_dropped_item(item.id()).map(|dropped_item| Position {
                x: dropped_item.x(),
                y: dropped_item.y(),
                dir: 0,
            }),
            MapItemType::Unknown => None,
        }?;
        Some((*item, position))
    })
}

pub(crate) fn map_name_without_ext(map_name: &str) -> &str {
    map_name.strip_suffix(MAP_EXT).unwrap_or(map_name)
}
