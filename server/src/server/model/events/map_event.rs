use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::action::Damage;
use crate::server::model::events::game_event::CharacterRemoveItem;
use crate::server::model::map_item::{MapItem, MapItemSnapshot};
use crate::server::model::status_effect::StatusEffectApplication;

#[derive(Debug, PartialEq, Clone)]
pub enum MapEvent {
    UpdateMobsFov(Vec<MapItemSnapshot>),
    RemoveCharFromMap(u32),
    InsertCharToMap(MapItem),
    RemoveDroppedItemFromMap(u32),
    MobDamage(Damage),
    MobApplyStatusEffect(MobApplyStatusEffect),
    MobDeathClientNotification(MobLocation),
    MobDropItems(MobDropItems),
    MobAttackCharacter(MobAttackCharacter),
    AdminKillAllMobs(u32),
    AdminTogglePauseMobMovement,
    CharDropItems(CharacterDropItems),
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct MobApplyStatusEffect {
    pub mob_id: u32,
    pub application: StatusEffectApplication,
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
}
