use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicI8;
use std::sync::{Arc, OnceLock, RwLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use models::status::StatusSnapshot;
use movement::position::Position;

use crate::server::model::events::game_event::GameEvent;
use crate::server::model::map::MAP_EXT;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_instance_view::MapInstanceView;
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems, ToMapItem, ToMapItemSnapshot};
use crate::server::model::mentorship::Mentorships;
use crate::server::model::request::Request;
use crate::server::model::script::Script;
use crate::server::model::session::Session;
use crate::server::state::character::Character;
use crate::util::hasher::NoopHasherU32;

pub struct ServerState {
    map_items: MapItems,
    map_instances: HashMap<String, Vec<Arc<MapInstance>>>,
    map_instances_count: AtomicI8,
    sessions: Arc<RwLock<HashMap<u32, Arc<Session>>>>,
    connection_index: RwLock<HashMap<u64, u32>>,
    characters: HashMap<u32, Character, NoopHasherU32>,
    pub mentorships: Mentorships,
    locked_map_item: HashSet<u32, NoopHasherU32>, /* map item that should be removed from map instance, in next tick, avoid to use them
                                                   * meanwhile. */
    inventory_gate: HashMap<u32, VecDeque<GameEvent>, NoopHasherU32>,
    /// Game loop thread only.
    pub status_rng: fastrand::Rng,
    #[cfg_attr(not(test), allow(dead_code))]
    owner: Arc<OnceLock<ThreadId>>,
}

unsafe impl Sync for ServerState {}
unsafe impl Send for ServerState {}

impl ServerState {
    pub fn new(map_items: MapItems) -> Self {
        Self {
            map_items,
            map_instances: Default::default(),
            map_instances_count: Default::default(),
            sessions: Arc::new(RwLock::new(HashMap::<u32, Arc<Session>>::new())),
            connection_index: RwLock::new(HashMap::new()),
            characters: Default::default(),
            mentorships: Mentorships::default(),
            locked_map_item: Default::default(),
            inventory_gate: Default::default(),
            status_rng: fastrand::Rng::new(),
            owner: Default::default(),
        }
    }

    pub(crate) fn share_owner(&mut self, owner: Arc<OnceLock<ThreadId>>) {
        self.owner = owner;
    }

    #[cfg(test)]
    fn assert_read_owner(&self) {
        if let Some(owner) = self.owner.get() {
            assert!(*owner == std::thread::current().id(), "ServerState read off its owner thread");
        }
    }

    #[cfg(not(test))]
    #[inline(always)]
    fn assert_read_owner(&self) {}

    pub fn character_and_status_rng_mut(&mut self, char_id: u32) -> Option<(&mut Character, &mut fastrand::Rng)> {
        let character = self.characters.get_mut(&char_id)?;
        Some((character, &mut self.status_rng))
    }

    pub fn remove_session(&self, session_id: u32) {
        let mut sessions = self.sessions.write().unwrap();
        sessions.remove(&session_id);
        self.unbind_account_connections(session_id);
    }

    pub fn take_expired_handoffs(&self, now: Instant, timeout: Duration) -> Vec<Arc<Session>> {
        let mut sessions = self.sessions.write().unwrap();
        let expired_ids: Vec<u32> = sessions
            .iter()
            .filter(|(_, session)| {
                !session.is_simulated
                    && session.map_connection_id.is_none()
                    && session
                        .handoff_started_at
                        .is_some_and(|started_at| now.saturating_duration_since(started_at) >= timeout)
            })
            .map(|(account_id, _)| *account_id)
            .collect();
        expired_ids
            .into_iter()
            .filter_map(|account_id| {
                let session = sessions.remove(&account_id)?;
                self.unbind_account_connections(account_id);
                Some(session)
            })
            .collect()
    }

    pub fn bind_connection(&self, connection_id: u64, account_id: u32) {
        self.connection_index.write().unwrap().insert(connection_id, account_id);
    }

    pub fn rebind_account(&self, connection_id: u64, account_id: u32) {
        let mut index = self.connection_index.write().unwrap();
        index.retain(|_, bound_account| *bound_account != account_id);
        index.insert(connection_id, account_id);
    }

    pub fn unbind_account_connections(&self, account_id: u32) {
        self.connection_index
            .write()
            .unwrap()
            .retain(|_, bound_account| *bound_account != account_id);
    }

    pub fn unbind_connection(&self, connection_id: u64) {
        self.connection_index.write().unwrap().remove(&connection_id);
    }

    pub fn session_id_for_connection(&self, connection_id: u64) -> Option<u32> {
        self.connection_index.read().unwrap().get(&connection_id).copied()
    }

    pub fn add_session(&self, session_id: u32, session: Arc<Session>) {
        let mut sessions = self.sessions.write().unwrap();
        sessions.insert(session_id, session);
    }

    pub fn get_session(&self, session_id: u32) -> Arc<Session> {
        let sessions = self.sessions.read().unwrap();
        let session_ref = sessions.get(&session_id).unwrap();
        session_ref.clone()
    }

    pub fn get_character_unsafe(&self, char_id: u32) -> &Character {
        self.assert_read_owner();
        self.characters.get(&char_id).unwrap()
    }

    pub fn get_character(&self, char_id: u32) -> Option<&Character> {
        self.assert_read_owner();
        self.characters.get(&char_id)
    }

    pub fn get_character_from_context_unsafe(&self, context: &Request) -> &Character {
        self.assert_read_owner();
        let char_id = context.session().char_id.unwrap();
        self.characters.get(&char_id).unwrap()
    }

    pub fn insert_character(&mut self, character: Character) {
        self.map_items.insert(character.char_id, character.to_map_item());
        self.characters.insert(character.char_id, character);
    }

    pub fn remove_character(&mut self, char_id: u32) -> Option<Character> {
        self.map_items.remove(char_id);
        self.discard_inventory_gate(char_id);
        self.characters.remove(&char_id)
    }

    pub fn is_inventory_gated(&self, char_id: u32) -> bool {
        self.assert_read_owner();
        self.inventory_gate.contains_key(&char_id)
    }

    pub fn open_inventory_gate(&mut self, char_id: u32) {
        self.assert_read_owner();
        self.inventory_gate.entry(char_id).or_default();
    }

    /// Hands the event back when the character has no transaction in flight.
    pub fn defer_if_inventory_gated(&mut self, char_id: u32, event: GameEvent) -> Option<GameEvent> {
        self.assert_read_owner();
        match self.inventory_gate.get_mut(&char_id) {
            Some(deferred) => {
                deferred.push_back(event);
                None
            }
            None => Some(event),
        }
    }

    pub fn close_inventory_gate(&mut self, char_id: u32) -> VecDeque<GameEvent> {
        self.assert_read_owner();
        self.inventory_gate.remove(&char_id).unwrap_or_default()
    }

    pub fn discard_inventory_gate(&mut self, char_id: u32) {
        let dropped = self.close_inventory_gate(char_id).len();
        if dropped > 0 {
            warn!("Dropped {dropped} inventory events deferred for character {char_id} who left");
        }
    }

    pub fn insert_map_item(&mut self, id: u32, map_item: MapItem) {
        self.map_items.insert(id, map_item);
    }

    pub fn sessions(&self) -> &Arc<RwLock<HashMap<u32, Arc<Session>>>> {
        &self.sessions
    }

    pub fn characters(&self) -> &HashMap<u32, Character, NoopHasherU32> {
        self.assert_read_owner();
        &self.characters
    }

    pub fn characters_mut(&mut self) -> &mut HashMap<u32, Character, NoopHasherU32> {
        &mut self.characters
    }

    pub fn map_instances(&self) -> &HashMap<String, Vec<Arc<MapInstance>>> {
        self.assert_read_owner();
        &self.map_instances
    }

    pub fn map_instances_mut(&mut self) -> &mut HashMap<String, Vec<Arc<MapInstance>>> {
        &mut self.map_instances
    }

    pub fn map_instances_count(&self) -> &AtomicI8 {
        &self.map_instances_count
    }

    pub fn characters_and_mentorships_mut(&mut self) -> (&mut HashMap<u32, Character, NoopHasherU32>, &mut Mentorships) {
        (&mut self.characters, &mut self.mentorships)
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
    #[allow(clippy::ptr_arg)] // a different type would change this public signature
    pub fn get_map_instance(&self, map_name: &String, map_instance_id: u8) -> Option<Arc<MapInstance>> {
        self.assert_read_owner();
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
        self.assert_read_owner();
        match map_item.object_type() {
            MapItemType::Character => self.character_position(map_item.id()),
            MapItemType::Unknown => None,
            _ => {
                let map_instance = self.get_map_instance(map_name, map_instance_id)?;
                self.map_item_x_y_in_view(map_item, &map_instance, &map_instance.view())
            }
        }
    }

    pub fn map_item_x_y_in_view(&self, map_item: &MapItem, map_instance: &MapInstance, view: &MapInstanceView) -> Option<Position> {
        self.assert_read_owner();
        match map_item.object_type() {
            MapItemType::Character => self.character_position(map_item.id()),
            MapItemType::Mob | MapItemType::DroppedItem => view.position_of(map_item),
            MapItemType::Warp => map_instance.get_warp(map_item.id()).map(|warp| Position {
                x: warp.x(),
                y: warp.y(),
                dir: 0,
            }),
            MapItemType::Npc => map_instance.get_script(map_item.id()).map(|script| Position {
                x: script.x(),
                y: script.y(),
                dir: script.dir(),
            }),
            MapItemType::Unknown => None,
        }
    }

    fn character_position(&self, char_id: u32) -> Option<Position> {
        self.characters().get(&char_id).map(|character| Position {
            x: character.x(),
            y: character.y(),
            dir: 3, // TODO add dir to character
        })
    }

    #[inline]
    pub fn map_item_name(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<String> {
        self.assert_read_owner();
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
                        return Some(mob.name_english.clone()); // TODO add dir to character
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
        self.assert_read_owner();
        if let Some(character) = self.characters().get(&map_item_id) {
            return Some(character.to_map_item());
        }
        let map_instance = self.get_map_instance(map_name, map_instance_id)?;
        self.map_item_in_view(map_item_id, &map_instance, &map_instance.view())
    }

    pub fn map_item_in_view(&self, map_item_id: u32, map_instance: &MapInstance, view: &MapInstanceView) -> Option<MapItem> {
        self.assert_read_owner();
        if let Some(character) = self.characters().get(&map_item_id) {
            return Some(character.to_map_item());
        }
        if let Some(mob) = view.get_mob(map_item_id) {
            return Some(mob.to_map_item());
        }
        if let Some(warp) = map_instance.get_warp(map_item_id) {
            return Some(warp.to_map_item());
        }
        map_instance.get_script(map_item_id).map(|script| script.to_map_item())
    }

    pub fn map_item_script(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<Arc<Script>> {
        self.assert_read_owner();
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
        self.assert_read_owner();
        match map_item.object_type() {
            MapItemType::Character => Some(self.get_character_unsafe(map_item.id())),
            _ => None,
        }
    }

    pub fn map_item_mob_status(&self, map_item: &MapItem, map_name: &String, map_instance_id: u8) -> Option<StatusSnapshot> {
        self.assert_read_owner();
        let map_instance = self.get_map_instance(map_name, map_instance_id)?;
        self.map_item_mob_status_in_view(map_item, &map_instance.view())
    }

    pub fn map_item_mob_status_in_view(&self, map_item: &MapItem, view: &MapInstanceView) -> Option<StatusSnapshot> {
        self.assert_read_owner();
        match map_item.object_type() {
            MapItemType::Mob => view.get_mob(map_item.id()).map(|mob| mob.status.clone()),
            _ => None,
        }
    }

    pub fn map_item_snapshot(&self, map_item_id: u32, map_name: &String, map_instance_id: u8) -> Option<MapItemSnapshot> {
        self.assert_read_owner();
        if let Some(character) = self.characters().get(&map_item_id) {
            return Some(character.to_map_item_snapshot());
        }
        let map_instance = self.get_map_instance(map_name, map_instance_id)?;
        self.map_item_snapshot_in_view(map_item_id, &map_instance.view())
    }

    /// Warps and scripts have no snapshot.
    pub fn map_item_snapshot_in_view(&self, map_item_id: u32, view: &MapInstanceView) -> Option<MapItemSnapshot> {
        self.assert_read_owner();
        if let Some(character) = self.characters().get(&map_item_id) {
            return Some(character.to_map_item_snapshot());
        }
        view.get_mob(map_item_id).map(|mob| mob.to_map_item_snapshot())
    }
}
