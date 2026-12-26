use models::enums::class::JobName;
use models::enums::look::LookType;
use models::status_bonus::TemporaryStatusBonuses;
use movement::position::Position;

use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::action::Damage;
use crate::server::model::camera_view::CameraView;
use crate::server::model::db_job::DbJobDone;
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map_instance::MapInstanceKey;

#[derive(Debug, PartialEq, Clone)]
pub enum GameEvent {
    CharacterLeaveGame((u32, u8)),
    CharacterLoadedFromClientSide(u32),
    CharacterRemoveFromMap(CharacterRemoveFromMap),
    CharacterClearFov(u32),
    CharacterJoinGame(u32),
    CharacterMove(CharacterMovement),
    CharacterCancelMove(u32),
    CharacterChangeMap(CharacterChangeMap),
    CharacterUpdateLook(CharacterLook),
    CharacterUpdateZeny(CharacterZeny),
    CharacterUpdateWeight(u32),
    CharacterAddItems(CharacterAddItems),
    CharacterSellItems(CharacterRemoveItems),
    CharacterInitInventory(u32),
    CharacterResendInventory(u32),
    CharacterUseItem(CharacterUseItem),
    CharacterEquipItem(CharacterEquipItem),
    CharacterTakeoffEquipItem(CharacterTakeoffEquipItem),
    CharacterAttack(CharacterAttack),
    CharacterSit(u32),
    CharacterCancelAttack(u32),
    CharacterStand(u32),
    CharacterUseSkill(CharacterUseSkill),
    CharacterUseSkillToGround(CharacterUseSkillToGround),
    CharacterDamage(Damage),
    CharacterUpdateClientSideStats(u32),
    CharacterApplyTemporaryBonuses(CharacterApplyTemporaryBonuses),
    CharacterChangeLevel(CharacterChangeLevel),
    CharacterChangeJobLevel(CharacterChangeJobLevel),
    CharacterChangeJob(CharacterChangeJob),
    CharacterKillMonster(CharacterKillMonster),
    CharacterPickUpItem(CharacterPickUpItem),
    CharacterUpdateStat(CharacterUpdateStat),
    CharacterSkillUpgrade(CharacterSkillUpgrade),
    CharacterHotkeyAdd(u32, Hotkey),
    CharacterHotkeyRemove(u32, usize),
    CharacterCameraViewUpdate(u32, CameraView),
    MapNotifyItemRemoved(u32),
    CharacterDropItem(CharacterRemoveItem),
    CharacterResetSkills(u32),
    CharacterResetStats(u32),
    CharacterUpdateSpeed(u32, u16),
    CharacterRestoreAllHpAndSP(u32),
    CharacterHeal(CharacterHeal),
    CharacterRequestCardCompositionList(CharacterEquipItem),
    CharacterSlotCard(CharacterSlotCard),
    CharacterDbJobDone(DbJobDone),
}

impl GameEvent {
    pub fn is_client_request(&self) -> bool {
        matches!(
            self,
            GameEvent::CharacterUseItem(_)
                | GameEvent::CharacterEquipItem(_)
                | GameEvent::CharacterTakeoffEquipItem(_)
                | GameEvent::CharacterPickUpItem(_)
                | GameEvent::CharacterDropItem(_)
                | GameEvent::CharacterRequestCardCompositionList(_)
                | GameEvent::CharacterSlotCard(_)
        )
    }

    pub fn gated_char_id(&self) -> Option<u32> {
        match self {
            GameEvent::CharacterLeaveGame((char_id, _)) => Some(*char_id),
            GameEvent::CharacterUpdateZeny(event) => Some(event.char_id),
            GameEvent::CharacterAddItems(event) => Some(event.char_id),
            GameEvent::CharacterSellItems(event) => Some(event.char_id),
            GameEvent::CharacterInitInventory(char_id) => Some(*char_id),
            GameEvent::CharacterResendInventory(char_id) => Some(*char_id),
            GameEvent::CharacterUseItem(event) => Some(event.char_id),
            GameEvent::CharacterEquipItem(event) => Some(event.char_id),
            GameEvent::CharacterTakeoffEquipItem(event) => Some(event.char_id),
            GameEvent::CharacterPickUpItem(event) => Some(event.char_id),
            GameEvent::CharacterDropItem(event) => Some(event.char_id),
            GameEvent::CharacterRequestCardCompositionList(event) => Some(event.char_id),
            GameEvent::CharacterSlotCard(event) => Some(event.char_id),
            GameEvent::CharacterLoadedFromClientSide(_)
            | GameEvent::CharacterRemoveFromMap(_)
            | GameEvent::CharacterClearFov(_)
            | GameEvent::CharacterJoinGame(_)
            | GameEvent::CharacterMove(_)
            | GameEvent::CharacterCancelMove(_)
            | GameEvent::CharacterChangeMap(_)
            | GameEvent::CharacterUpdateLook(_)
            | GameEvent::CharacterUpdateWeight(_)
            | GameEvent::CharacterAttack(_)
            | GameEvent::CharacterSit(_)
            | GameEvent::CharacterCancelAttack(_)
            | GameEvent::CharacterStand(_)
            | GameEvent::CharacterUseSkill(_)
            | GameEvent::CharacterUseSkillToGround(_)
            | GameEvent::CharacterDamage(_)
            | GameEvent::CharacterUpdateClientSideStats(_)
            | GameEvent::CharacterApplyTemporaryBonuses(_)
            | GameEvent::CharacterChangeLevel(_)
            | GameEvent::CharacterChangeJobLevel(_)
            | GameEvent::CharacterChangeJob(_)
            | GameEvent::CharacterKillMonster(_)
            | GameEvent::CharacterUpdateStat(_)
            | GameEvent::CharacterSkillUpgrade(_)
            | GameEvent::CharacterHotkeyAdd(..)
            | GameEvent::CharacterHotkeyRemove(..)
            | GameEvent::CharacterCameraViewUpdate(..)
            | GameEvent::MapNotifyItemRemoved(_)
            | GameEvent::CharacterResetSkills(_)
            | GameEvent::CharacterResetStats(_)
            | GameEvent::CharacterUpdateSpeed(..)
            | GameEvent::CharacterRestoreAllHpAndSP(_)
            | GameEvent::CharacterHeal(_)
            | GameEvent::CharacterDbJobDone(_) => None,
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterApplyTemporaryBonuses {
    pub char_id: u32,
    pub bonuses: TemporaryStatusBonuses,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterChangeMap {
    pub char_id: u32,
    pub new_map_name: String,
    pub new_instance_id: u8,
    pub new_position: Option<Position>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterRemoveFromMap {
    pub char_id: u32,
    pub map_name: String,
    pub instance_id: u8,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterMovement {
    pub char_id: u32,
    pub requested_at: u128,
    pub kind: MovementKind,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ChasePurpose {
    Attack,
    Skill,
}

#[derive(Debug, PartialEq, Clone)]
pub enum MovementKind {
    Walk {
        destination: Position,
    },
    Chase {
        target_id: u32,
        target_x: u16,
        target_y: u16,
        range: i32,
        purpose: ChasePurpose,
    },
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterLook {
    pub char_id: u32,
    pub look_type: LookType,
    pub look_value: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterZeny {
    pub char_id: u32,
    pub zeny: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterAddItems {
    pub char_id: u32,
    pub should_perform_check: bool, // indicate if we should perform checks before adding items to user
    pub buy_cost: Option<i32>,
    pub items: Vec<InventoryItemModel>,
}
#[derive(Debug, PartialEq, Clone)]
pub struct CharacterRemoveItems {
    pub char_id: u32,
    pub sell: bool, // indicate zeny should be given to character after item sell (zeny will be updated)
    pub items: Vec<CharacterRemoveItem>,
    pub notify_client: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterUseItem {
    pub char_id: u32,
    pub target_char_id: u32,
    pub index: usize,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterEquipItem {
    pub char_id: u32,
    pub index: usize,
}
#[derive(Debug, PartialEq, Clone)]
pub struct CharacterTakeoffEquipItem {
    pub char_id: u32,
    pub index: usize,
}
#[derive(Debug, PartialEq, Copy, Clone)]
pub struct CharacterRemoveItem {
    pub char_id: u32,
    pub index: usize,
    pub amount: i16,
    pub price: i32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterAttack {
    pub char_id: u32,
    pub target_id: u32,
    pub repeat: bool,
    pub requested_at: u128,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterHeal {
    pub char_id: u32,
    pub amount: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterUseSkill {
    pub char_id: u32,
    pub target_id: u32,
    pub skill_id: u32,
    pub skill_level: u8,
    pub requested_at: u128,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterUseSkillToGround {
    pub char_id: u32,
    pub skill_id: u32,
    pub skill_level: u8,
    pub x: u16,
    pub y: u16,
    pub requested_at: u128,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterChangeLevel {
    pub char_id: u32,
    pub set_level: Option<u32>,
    pub add_level: Option<i32>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterChangeJobLevel {
    pub char_id: u32,
    pub set_level: Option<u32>,
    pub add_level: Option<i32>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterChangeJob {
    pub char_id: u32,
    pub job: JobName,
    pub should_reset_skills: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterKillMonster {
    pub char_id: u32,
    pub mob_id: i16,
    pub mob_x: u16,
    pub mob_y: u16,
    pub map_instance_key: MapInstanceKey,
    pub mob_base_exp: u32,
    pub mob_job_exp: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterPickUpItem {
    pub char_id: u32,
    pub map_item_id: u32,
}
#[derive(Debug, PartialEq, Clone)]
pub struct CharacterUpdateStat {
    pub char_id: u32,
    pub stat_id: u16,
    pub change_amount: u16,
}
#[derive(Debug, PartialEq, Clone)]
pub struct CharacterSkillUpgrade {
    pub char_id: u32,
    pub skill_id: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterRequestCardCompositionList {
    pub char_id: u32,
    pub card_index: usize,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterSlotCard {
    pub char_id: u32,
    pub card_index: usize,
    pub equip_index: usize,
}
