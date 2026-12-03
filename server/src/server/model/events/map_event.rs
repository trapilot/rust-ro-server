use models::enums::element::Element;

use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::action::Damage;
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::map_item::{MapItem, MapItemSnapshot};
use crate::server::model::status_effect::{StatusEffectApplication, StatusInflictRequest};

#[derive(Debug, PartialEq, Clone)]
pub enum MapEvent {
    UpdateMobsFov(Vec<MapItemSnapshot>),
    RemoveCharFromMap(u32),
    InsertCharToMap(MapItem),
    RemoveDroppedItemFromMap(u32),
    MobDamage(Damage),
    MobApplyStatusEffect(MobApplyStatusEffect),
    MobInflictStatus(StatusInflictRequest),
    MobKnockback(MobKnockback),
    MobDeathClientNotification(MobLocation),
    MobDropItems(MobDropItems),
    MobAttackCharacter(MobAttackCharacter),
    AdminKillAllMobs(u32),
    AdminTogglePauseMobMovement,
    CharDropItems(CharacterDropItems),
    #[cfg(test)]
    Inspect(MapInspection),
}

/// The only way for a test to read the state of a running map instance.
#[cfg(test)]
#[derive(Clone)]
pub struct MapInspection(pub std::sync::Arc<dyn Fn(&crate::server::state::map_instance::MapInstanceState) + Send + Sync>);

#[cfg(test)]
impl std::fmt::Debug for MapInspection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MapInspection")
    }
}

#[cfg(test)]
impl PartialEq for MapInspection {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobApplyStatusEffect {
    pub mob_id: u32,
    pub application: StatusEffectApplication,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobKnockback {
    pub mob_id: u32,
    pub attacker_id: u32,
    pub dir: (i8, i8),
    pub cells: u8,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobLocation {
    pub mob_id: u32,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobDropItems {
    pub owner_id: u32,
    pub mob_id: i16,
    pub mob_x: u16,
    pub mob_y: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterDropItems {
    pub owner_id: u32,
    pub char_x: u16,
    pub char_y: u16,
    pub item_removal_info: Vec<(InventoryItemModel, CharacterRemoveItem)>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobAttackCharacter {
    pub mob_id: u32,
    pub target_char_id: u32,
    pub damage: u32,
    pub attack_motion: u32,
    pub mob_x: u16,
    pub mob_y: u16,
    pub element: Element,
    pub level: u32,
}
