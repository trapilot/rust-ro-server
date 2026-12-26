use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use accessor::Setters;
use models::enums::item::ItemType;
use models::enums::look::LookType;
use models::item::EquippedItem;
use models::status::Status;
use movement::position::Position;
use skills::Skill;

use crate::repository::model::item_model::{InventoryItemModel, ItemModel};
use crate::server::model::action::{Attack, PendingSkill, SkillInUse};
use crate::server::model::camera_view::CameraView;
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, ToMapItem, ToMapItemSnapshot};
use crate::server::model::movement::{Movable, Movement};
use crate::server::script::ScriptGlobalVariableStore;

const CHAT_FLOOD_WINDOW_MS: u128 = 5000;
const CHAT_FLOOD_MAX_MESSAGES: u8 = 5;

#[derive(Default)]
pub struct ChatFloodGuard {
    window_start_ms: u128,
    count: u8,
}

impl ChatFloodGuard {
    pub fn allow(&mut self, now_ms: u128) -> bool {
        if now_ms.saturating_sub(self.window_start_ms) >= CHAT_FLOOD_WINDOW_MS {
            self.window_start_ms = now_ms;
            self.count = 0;
        }
        if self.count >= CHAT_FLOOD_MAX_MESSAGES {
            return false;
        }
        self.count += 1;
        true
    }
}

pub struct CharacterTiming {
    /// Tick when character can move again
    pub canmove_tick: AtomicU64,
    /// Tick when character can act again (attack/skill)
    pub canact_tick: AtomicU64,
    pub last_move_request_tick: AtomicU64,
}

impl CharacterTiming {
    pub fn new() -> Self {
        Self {
            canmove_tick: AtomicU64::new(0),
            canact_tick: AtomicU64::new(0),
            last_move_request_tick: AtomicU64::new(0),
        }
    }

    /// Set canmove_tick (called by game loop)
    pub fn set_canmove_tick(&self, tick: u128) {
        self.canmove_tick.store(tick as u64, Ordering::Release);
    }

    /// Get canmove_tick (called by movement thread)
    pub fn get_canmove_tick(&self) -> u128 {
        self.canmove_tick.load(Ordering::Acquire) as u128
    }

    /// Set canact_tick (called by game loop)
    pub fn set_canact_tick(&self, tick: u128) {
        self.canact_tick.store(tick as u64, Ordering::Release);
    }

    /// Get canact_tick
    pub fn get_canact_tick(&self) -> u128 {
        self.canact_tick.load(Ordering::Acquire) as u128
    }

    /// Set by the packet thread when a move request arrives, read by the game loop to drop older attack requests
    pub fn set_last_move_request_tick(&self, tick: u128) {
        self.last_move_request_tick.store(tick as u64, Ordering::Release);
    }

    pub fn get_last_move_request_tick(&self) -> u128 {
        self.last_move_request_tick.load(Ordering::Acquire) as u128
    }
}

impl Default for CharacterTiming {
    fn default() -> Self {
        Self::new()
    }
}

/// Character action state machine
#[derive(Clone, Debug, Default)]
pub enum CharacterAction {
    /// Character is idle
    #[default]
    Idle,
    /// Character is attacking a target
    Attacking { target_id: u32, repeat: bool },
    /// Character is casting/using a skill
    UsingSkill { target_id: Option<u32>, skill_id: u32 },
    /// Character is sitting
    Sitting,
    /// Character is dead
    Dead,
}

/// Character state
#[derive(Setters)]
pub struct Character {
    /// Name of the character, this value is never mutated
    #[set]
    pub name: String,
    /// Id of the character, this value is never mutated
    #[set]
    pub char_id: u32,
    /// Id of the account, this value is never mutated
    pub account_id: u32,
    pub status: Status,
    /// Character state only exist when player has join the game.
    /// Once a player join the game its character is always assigned to a map.
    /// map_instance_key is the key of the map instance on which character is
    /// currently assigned.
    pub map_instance_key: MapInstanceKey,
    pub loaded_from_client_side: bool,
    /// x position of the character on the map
    pub x: u16,
    /// y position of the character on the map
    pub y: u16,
    /// direction of the character on the map
    pub dir: u16,
    /// When a character is moving, it follow a path. It consist of a list of
    /// position to move at, at a given time, depending on its current speed.
    pub movements: Vec<Movement>,
    /// When a character is attacking, it has a target. It can repeat its
    /// attack, so we need also to keep track of the last attack, to know when
    /// next attack can occur.
    pub attack: Option<Attack>,
    /// When a character started using skill, it has probably target, cast time,
    /// cooldown, after cast walk delay... So we need to keep track of the skill
    /// lifecycle.
    pub skill_in_use: Option<SkillInUse>,
    /// When a character wants to use a skill but is out of range, store the
    /// skill info here and walk toward target first.
    pub pending_skill: Option<PendingSkill>,
    /// Character inventory is a list of item. Their index in the Vec below is
    /// sent to client, client side inventory items identifier is the index in
    /// this Vec. When action are made in inventory in client side, client
    /// only send to the server the index of the item in the inventory. When
    /// an item is removed client side, index of all items do not change, then
    /// when another item is added to inventory, client expect we use the first
    /// free index. That is why we use a Vec of Option.
    pub inventory: Vec<Option<InventoryItemModel>>,
    /// Contains item being viewed by character, this set is updated at each
    /// tick of the game loop.
    pub map_view: HashSet<MapItem>,
    pub fov_stamp: Option<FovStamp>,
    /// Some script can store global variable for the character
    pub script_variable_store: Mutex<ScriptGlobalVariableStore>,

    pub last_moved_at: u128,
    pub last_regen_hp_at: u128,
    pub last_regen_sp_at: u128,

    pub hotkeys: Vec<Hotkey>,
    pub camera_view: Option<CameraView>,
    // 1 male, 0 female
    pub sex: u8,
    pub timing: CharacterTiming,
    pub action: CharacterAction,
    pub chat_flood: ChatFloodGuard,
}

type InventoryIter<'a> = Box<dyn Iterator<Item = (usize, &'a InventoryItemModel)> + 'a>;

impl Movable for Character {
    fn movements_mut(&mut self) -> &mut Vec<Movement> {
        &mut self.movements
    }

    fn movements(&self) -> &Vec<Movement> {
        &self.movements
    }

    fn set_movement(&mut self, movements: Vec<Movement>) {
        self.movements = movements;
    }
}

#[derive(Debug, Clone)]
pub struct FovStamp {
    map_name: String,
    instance: u8,
    x: u16,
    y: u16,
    generation: u64,
}

impl FovStamp {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn matches(&self, map_name: &str, instance: u8, x: u16, y: u16) -> bool {
        self.instance == instance && self.x == x && self.y == y && self.map_name == map_name
    }
}

impl Character {
    pub fn stamp_fov(&mut self, generation: u64) {
        let (x, y, instance) = (self.x(), self.y(), self.current_map_instance());
        let stamp = self.fov_stamp.get_or_insert_with(|| FovStamp {
            map_name: String::new(),
            instance,
            x,
            y,
            generation,
        });
        stamp.map_name.clear();
        stamp.map_name.push_str(self.map_instance_key.map_name());
        stamp.instance = instance;
        stamp.x = x;
        stamp.y = y;
        stamp.generation = generation;
    }
}

impl Character {
    pub fn new(
        name: String,
        char_id: u32,
        account_id: u32,
        status: Status,
        x: u16,
        y: u16,
        dir: u16,
        last_map: String,
        sex: u8,
        hotkeys: Vec<Hotkey>,
    ) -> Self {
        Self {
            name,
            char_id,
            account_id,
            status,
            map_instance_key: MapInstanceKey::new(last_map, 0),
            loaded_from_client_side: false,
            x,
            y,
            dir,
            movements: vec![],
            attack: None,
            skill_in_use: None,
            pending_skill: None,
            inventory: vec![],
            map_view: Default::default(),
            fov_stamp: None,
            script_variable_store: Default::default(),
            last_moved_at: 0,
            last_regen_hp_at: 0,
            last_regen_sp_at: 0,
            hotkeys,
            camera_view: None,
            sex,
            timing: CharacterTiming::new(),
            action: CharacterAction::Idle,
            chat_flood: Default::default(),
        }
    }

    pub fn x(&self) -> u16 {
        self.x
    }

    pub fn y(&self) -> u16 {
        self.y
    }

    #[allow(dead_code)]
    pub fn dir(&self) -> u16 {
        self.dir
    }

    pub fn is_attacking(&self) -> bool {
        matches!(self.action, CharacterAction::Attacking { .. })
    }

    pub fn is_using_skill(&self) -> bool {
        matches!(self.action, CharacterAction::UsingSkill { .. })
    }

    /// Can attack from: Idle, Attacking (not from Dead, Sitting, UsingSkill)
    pub fn set_attack(&mut self, target_id: u32, repeat: bool, tick: u128) {
        if !matches!(self.action, CharacterAction::Idle | CharacterAction::Attacking { .. }) {
            return;
        }
        self.attack = Some(Attack {
            target: target_id,
            repeat,
            last_attack_tick: tick,
            last_attack_motion: 0,
            requested_at: 0,
            chase_goal: None,
        });
        self.action = CharacterAction::Attacking { target_id, repeat };
    }

    /// A new click while attacking retargets without resetting attack timing, so ASPD still limits the next hit.
    pub fn request_attack(&mut self, target_id: u32, repeat: bool, requested_at: u128) {
        if !self.is_attacking() {
            // last_attack_tick = 0 allows first attack to happen immediately
            // canmove_tick is set in basic_attack() when attack animation starts
            self.set_attack(target_id, repeat, 0);
            if let Some(attack) = self.attack.as_mut() {
                attack.requested_at = requested_at;
            }
            return;
        }
        if let Some(attack) = self.attack.as_mut() {
            attack.target = target_id;
            attack.repeat = repeat;
            attack.requested_at = requested_at;
            attack.chase_goal = None;
        }
        self.action = CharacterAction::Attacking { target_id, repeat };
    }

    /// Can use skill from: Idle (not from Dead, Sitting, Attacking)
    pub fn set_skill_in_use(&mut self, target_id: Option<u32>, start_skill_tick: u128, skill: Box<dyn Skill>) {
        let skill_id = skill.id();
        self.skill_in_use = Some(SkillInUse {
            target: target_id,
            ground: None,
            start_skill_tick,
            skill,
            used_at_tick: None,
        });
        // Sync state machine - only if in valid state
        match self.action {
            CharacterAction::Idle => {
                self.action = CharacterAction::UsingSkill { target_id, skill_id };
            }
            _ => {}
        }
    }

    pub fn set_ground_skill_in_use(&mut self, x: u16, y: u16, start_skill_tick: u128, skill: Box<dyn Skill>) {
        let skill_id = skill.id();
        self.skill_in_use = Some(SkillInUse {
            target: None,
            ground: Some((x, y)),
            start_skill_tick,
            skill,
            used_at_tick: None,
        });
        if matches!(self.action, CharacterAction::Idle) {
            self.action = CharacterAction::UsingSkill { target_id: None, skill_id };
        }
    }

    pub fn attack(&self) -> Attack {
        self.attack.unwrap()
    }

    pub fn update_last_attack_tick(&mut self, tick: u128) {
        self.attack.as_mut().unwrap().last_attack_tick = tick;
    }

    pub fn update_last_attack_motion(&mut self, attack_motion: u32) {
        self.attack.as_mut().unwrap().last_attack_motion = attack_motion;
    }

    pub fn cancel_lockon(&mut self) {
        if self.is_attacking() {
            self.clear_attack();
        }
    }

    pub fn clear_attack(&mut self) {
        self.attack = None;
        // Sync state machine - only if was attacking
        if matches!(self.action, CharacterAction::Attacking { .. }) {
            self.action = CharacterAction::Idle;
        }
    }

    pub fn set_pending_skill(&mut self, target_id: u32, skill_id: u32, skill_level: u8, requested_at: u128) {
        self.pending_skill = Some(PendingSkill {
            target_id,
            ground: None,
            skill_id,
            skill_level,
            requested_at,
        });
    }

    pub fn set_pending_ground_skill(&mut self, x: u16, y: u16, skill_id: u32, skill_level: u8, requested_at: u128) {
        self.pending_skill = Some(PendingSkill {
            target_id: 0,
            ground: Some((x, y)),
            skill_id,
            skill_level,
            requested_at,
        });
    }

    pub fn clear_pending_skill(&mut self) {
        self.pending_skill = None;
    }

    pub fn has_pending_skill(&self) -> bool {
        self.pending_skill.is_some()
    }

    pub fn pending_skill(&self) -> &PendingSkill {
        self.pending_skill.as_ref().unwrap()
    }

    /// Check if character can move at the given tick (atomic check for movement thread)
    pub fn can_move(&self, tick: u128) -> bool {
        tick >= self.timing.get_canmove_tick()
    }

    /// Check if character can act (attack/skill) at the given tick
    pub fn can_act(&self, tick: u128) -> bool {
        tick >= self.timing.get_canact_tick()
    }

    /// Get the tick when character can move again
    pub fn get_canmove_tick(&self) -> u128 {
        self.timing.get_canmove_tick()
    }

    // --- State machine queries ---

    pub fn is_idle(&self) -> bool {
        matches!(self.action, CharacterAction::Idle)
    }

    pub fn is_sitting(&self) -> bool {
        matches!(self.action, CharacterAction::Sitting)
    }

    pub fn is_dead(&self) -> bool {
        matches!(self.action, CharacterAction::Dead)
    }

    pub fn accepts_move_request(&self) -> bool {
        !matches!(self.action, CharacterAction::Sitting | CharacterAction::Dead)
    }

    pub fn current_action(&self) -> &CharacterAction {
        &self.action
    }

    // --- State machine transitions ---

    /// Can transition to Sitting from: Idle only, and only once the character stands still
    pub fn transition_to_sitting(&mut self) -> bool {
        if matches!(self.action, CharacterAction::Idle) && !self.is_moving() {
            self.action = CharacterAction::Sitting;
            true
        } else {
            false
        }
    }

    /// Can transition to Idle from: Sitting only
    pub fn transition_to_standing(&mut self) -> bool {
        if matches!(self.action, CharacterAction::Sitting) {
            self.action = CharacterAction::Idle;
            true
        } else {
            false
        }
    }

    /// Dead overrides any state - always succeeds
    pub fn transition_to_dead(&mut self) -> bool {
        self.action = CharacterAction::Dead;
        self.clear_attack();
        self.movements.clear();
        true
    }

    pub fn update_skill_used_at_tick(&mut self, tick: u128) {
        self.skill_in_use.as_mut().unwrap().used_at_tick = Some(tick);
    }

    pub fn skill_in_use(&self) -> &SkillInUse {
        self.skill_in_use.as_ref().unwrap()
    }

    pub fn skill_has_been_used(&self) -> bool {
        self.skill_in_use.as_ref().unwrap().used_at_tick.is_some()
    }

    pub fn clear_skill_in_use(&mut self) {
        self.skill_in_use = None;
        // Sync state machine - only if was using skill
        if matches!(self.action, CharacterAction::UsingSkill { .. }) {
            self.action = CharacterAction::Idle;
        }
    }

    pub fn update_position(&mut self, x: u16, y: u16) {
        self.x = x;
        self.y = y;
    }

    pub fn set_last_moved_at(&mut self, tick: u128) {
        self.last_moved_at = tick;
    }

    pub fn set_current_map(&mut self, map_name: String, id: u8) {
        self.map_instance_key = MapInstanceKey::new(map_name, id);
    }

    pub fn set_current_map_with_key(&mut self, key: MapInstanceKey) {
        self.map_instance_key = key;
    }

    pub fn current_map_name(&self) -> &String {
        self.map_instance_key.map_name()
    }

    pub fn current_map_instance(&self) -> u8 {
        self.map_instance_key.map_instance()
    }

    pub fn clear_map_view(&mut self) {
        self.map_view = Default::default();
        self.fov_stamp = None;
    }

    pub fn is_map_item_in_fov(&self, id: u32) -> bool {
        self.map_view.iter().any(|item| item.id() == id)
    }

    pub fn get_look(&self, look_type: LookType) -> u32 {
        if self.status.look.is_none() {
            error!("Character has no look");
            return 0;
        }
        let look = self.status.look.as_ref().unwrap();
        match look_type {
            LookType::Hair => look.hair as u32,
            LookType::HairColor => look.hair_color,
            LookType::ClothesColor => look.clothes_color,
            LookType::Body => look.body,
            LookType::Weapon => look.weapon,
            LookType::Shield => look.shield,
            LookType::HeadBottom => look.head_bottom,
            LookType::HeadTop => look.head_top,
            LookType::HeadMid => look.head_middle,
            LookType::Robe => look.robe,
            _ => look.robe, // TODO
        }
    }

    pub fn change_look(&mut self, look: LookType, value: u16) -> Option<String> {
        if self.status.look.is_none() {
            error!("Character has no look");
            return None;
        }
        let db_column = match look {
            LookType::Hair => {
                self.status.look.as_mut().unwrap().hair = value;
                "hair"
            }
            LookType::HairColor => {
                self.status.look.as_mut().unwrap().hair_color = value as u32;
                "hair_color"
            }
            LookType::ClothesColor => {
                self.status.look.as_mut().unwrap().clothes_color = value as u32;
                "clothes_color"
            }
            LookType::Body => {
                self.status.look.as_mut().unwrap().body = value as u32;
                "body"
            }
            LookType::Weapon => {
                self.status.look.as_mut().unwrap().weapon = value as u32;
                "weapon"
            }
            LookType::Shield => {
                self.status.look.as_mut().unwrap().shield = value as u32;
                "shield"
            }
            LookType::HeadBottom => {
                self.status.look.as_mut().unwrap().head_bottom = value as u32;
                "head_bottom"
            }
            LookType::HeadTop => {
                self.status.look.as_mut().unwrap().head_top = value as u32;
                "head_top"
            }
            LookType::HeadMid => {
                self.status.look.as_mut().unwrap().head_middle = value as u32;
                "head_mid"
            }
            LookType::Robe => {
                self.status.look.as_mut().unwrap().robe = value as u32;
                "robe"
            }
            LookType::Job | LookType::Shoes => {
                warn!("change_look {look:?} has no persisted column, char_id {}", self.char_id);
                return None;
            }
        };
        Some(db_column.to_string())
    }

    pub fn get_zeny(&self) -> u32 {
        self.status.zeny
    }

    pub fn get_job(&self) -> u32 {
        self.status.job
    }

    pub fn get_base_level(&self) -> u32 {
        self.status.base_level
    }

    pub fn get_base_class(&self) -> u32 {
        self.status.job
    }

    pub fn get_job_level(&self) -> u32 {
        self.status.job_level
    }

    pub fn get_skill_point(&self) -> u32 {
        self.status.skill_point
    }

    pub fn change_zeny(&mut self, value: u32) {
        self.status.zeny = value;
    }

    pub fn add_items(&mut self, items: Vec<InventoryItemModel>) -> Vec<(usize, InventoryItemModel)> {
        let mut added_items = vec![];
        for item in items {
            if item.item_type().is_stackable() {
                if let Some((index, item_in_inventory)) = self
                    .inventory
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, i)| i.is_some())
                    .map(|(index, i)| (index, i.as_mut().unwrap()))
                    .find(|(_index, i)| i.item_id == item.item_id)
                {
                    let Some(new_amount) = item_in_inventory.amount.checked_add(item.amount) else {
                        error!(
                            "Stack overflow adding {} of item {} to character {}",
                            item.amount, item.item_id, self.char_id
                        );
                        continue;
                    };
                    item_in_inventory.amount = new_amount;
                    added_items.push((index, item.clone()));
                    continue;
                }
            }
            added_items.push((self.add_in_inventory(item.clone()), item));
        }
        added_items
    }

    pub fn find_stackable_item(&self, item_id: i32) -> Option<&InventoryItemModel> {
        self.inventory
            .iter()
            .flatten()
            .find(|item| item.item_id == item_id && item.item_type().is_stackable())
    }

    pub fn add_in_inventory(&mut self, item: InventoryItemModel) -> usize {
        if let Some(position) = self.inventory.iter().position(|e| e.is_none()) {
            let _ = std::mem::replace(&mut self.inventory[position], Some(item));
            position
        } else {
            self.inventory.push(Some(item));
            self.inventory.len() - 1
        }
    }

    pub fn get_item_from_inventory(&self, index: usize) -> Option<&InventoryItemModel> {
        if let Some(inventory_slot) = self.inventory.get(index) {
            if inventory_slot.is_some() {
                return Some(inventory_slot.as_ref().unwrap());
            }
        }
        None
    }

    fn get_item_from_inventory_mut(&mut self, index: usize) -> Option<&mut InventoryItemModel> {
        if let Some(inventory_slot) = self.inventory.get_mut(index) {
            if inventory_slot.is_some() {
                return Some(inventory_slot.as_mut().unwrap());
            }
        }
        None
    }

    pub fn takeoff_equip_item(&mut self, index: usize) -> Option<EquippedItem> {
        let res = if let Some(item) = self.get_item_from_inventory_mut(index) {
            let old_equip = item.equip;
            item.equip = 0;
            Some(EquippedItem {
                item_id: item.item_id,
                location: old_equip as u64,
                index,
            })
        } else {
            None
        };
        let item = self.get_item_from_inventory(index);
        if let Some(item) = item {
            if matches!(item.item_type(), ItemType::Weapon) {
                self.status.takeoff_weapon(index);
            } else if matches!(item.item_type(), ItemType::Ammo) {
                self.status.takeoff_ammo();
            } else {
                self.status.takeoff_equipment(index);
            }
        }
        res
    }

    pub fn wear_equip_item(&mut self, index: usize, location: u64, item_to_equip_model: &ItemModel) -> Option<EquippedItem> {
        if location == 0 {
            return None;
        }
        let res = if let Some(item) = self.get_item_from_inventory_mut(index) {
            item.equip = location as i32;
            Some(EquippedItem {
                item_id: item.item_id,
                location,
                index,
            })
        } else {
            None
        };
        let item = self.get_item_from_inventory(index);
        if let Some(item) = item {
            if matches!(item.item_type(), ItemType::Weapon) {
                self.status.wear_weapon(item_to_equip_model.to_wear_weapon(index, location, item));
            } else if matches!(item.item_type(), ItemType::Ammo) {
                self.status.wear_ammo(item_to_equip_model.to_wear_ammo(index));
            } else {
                self.status.wear_equipment(item_to_equip_model.to_wear_gear(index, location, item));
            }
        }
        res
    }

    pub fn del_item_from_inventory(&mut self, index: usize, amount: i16) -> u16 {
        if amount <= 0 {
            return self.get_item_from_inventory(index).map_or(0, |item| item.amount as u16);
        }
        if let Some(inventory_slot) = self.inventory.get_mut(index) {
            if inventory_slot.is_some() {
                let item = inventory_slot.as_mut().unwrap();
                if item.amount - amount > 0 {
                    item.amount -= amount;
                    return item.amount as u16;
                } else {
                    let _ = self.inventory[index].take();
                    return 0;
                }
            }
        }
        0
    }

    pub fn weight(&self) -> u32 {
        self.inventory
            .iter()
            .filter(|item| item.is_some())
            .map(|item| {
                let item = item.as_ref().unwrap();
                item.weight as u32 * item.amount as u32
            })
            .sum()
    }

    pub fn inventory_equip(&self) -> Vec<(usize, &InventoryItemModel)> {
        self.inventory_iter().filter(|(_, item)| item.item_type().is_equipment()).collect()
    }

    pub fn inventory_wearable(&self) -> Vec<(usize, &InventoryItemModel)> {
        self.inventory_iter().filter(|(_, item)| item.item_type().is_wearable()).collect()
    }

    pub fn inventory_normal(&self) -> Vec<(usize, &InventoryItemModel)> {
        self.inventory_iter().filter(|(_, item)| !item.item_type().is_equipment()).collect()
    }

    pub(crate) fn inventory_iter(&self) -> InventoryIter {
        Box::new(
            self.inventory
                .iter()
                .enumerate()
                .filter(|(_, item)| item.is_some())
                .map(|(index, item)| (index, item.as_ref().unwrap())),
        )
    }
}

impl ToMapItem for Character {
    fn to_map_item(&self) -> MapItem {
        let client_item_class = self.status.job as i16;
        MapItem::new(self.char_id, client_item_class, MapItemType::Character)
    }
}

impl ToMapItemSnapshot for Character {
    fn to_map_item_snapshot(&self) -> MapItemSnapshot {
        MapItemSnapshot::new(
            self.to_map_item(),
            Position {
                x: self.x,
                y: self.y,
                dir: self.dir,
            },
        )
    }
}

#[cfg(test)]
mod chat_flood_guard_tests {
    use super::ChatFloodGuard;

    #[test]
    fn chat_flood_guard_allows_five_per_window() {
        let mut guard = ChatFloodGuard::default();
        let start = 1_000_000;
        for offset in [0, 1, 2, 3, 4999] {
            assert!(guard.allow(start + offset), "message at +{offset} must pass");
        }
        assert!(!guard.allow(start + 4999), "sixth message in the window must be dropped");
        assert!(guard.allow(start + 5000), "a new window starts 5000 ms after the first message");
    }

    #[test]
    fn chat_flood_guard_survives_clock_going_back() {
        let mut guard = ChatFloodGuard::default();
        assert!(guard.allow(10_000));
        for _ in 0..4 {
            assert!(guard.allow(1_000));
        }
        assert!(!guard.allow(1_000), "backwards time still counts in the current window");
    }
}
