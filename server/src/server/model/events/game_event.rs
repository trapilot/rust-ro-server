use std::fmt::{Debug, Formatter};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};

use models::enums::class::JobName;
use models::enums::look::LookType;
use models::status::Status;
use models::status_bonus::TemporaryStatusBonuses;
use movement::position::Position;

use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::action::Damage;
use crate::server::model::events::inventory_tx::InventoryTxDone;
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::mentorship::MentorshipAction;
use crate::server::model::move_mode::Posture;
use crate::server::model::movement::Movement;
use crate::server::model::status_effect::{StatusEffectApplication, StatusInflictRequest};
use crate::server::state::server::ServerState;

#[derive(Debug, PartialEq, Clone)]
pub enum GameEvent {
    CharacterLeaveGame((u32, u8)),
    CharacterLoadedFromClientSide(u32),
    CharacterRemoveFromMap(CharacterRemoveFromMap),
    CharacterClearFov(u32),
    CharacterJoinGame(u32),
    CharacterMove(CharacterMovement),
    CharacterChangeMap(CharacterChangeMap),
    CharacterUpdateLook(CharacterLook),
    CharacterUpdateZeny(CharacterZeny),
    InventoryTxDone(InventoryTxDone),
    CharacterUpdateWeight(u32),
    CharacterAddItems(CharacterAddItems),
    CharacterSellItems(CharacterRemoveItems),
    CharacterInitInventory(u32),
    CharacterUseItem(CharacterUseItem),
    CharacterEquipItem(CharacterEquipItem),
    CharacterTakeoffEquipItem(CharacterTakeoffEquipItem),
    CharacterAttack(CharacterAttack),
    CharacterSit(u32),
    CharacterStand(u32),
    CharacterSetPkMode(CharacterSetPkMode),
    CharacterSetMount(CharacterSetMount),
    CharacterSetPosture(CharacterSetPosture),
    CharacterMentorshipRequest(CharacterMentorshipRequest),
    CharacterMentorshipReply(CharacterMentorshipReply),
    CharacterUseSkill(CharacterUseSkill),
    CharacterDamage(Damage),
    CharacterApplyStatusEffect(CharacterApplyStatusEffect),
    CharacterInflictStatus(StatusInflictRequest),
    CharacterUpdateClientSideStats(u32),
    CharacterChangeLevel(CharacterChangeLevel),
    CharacterChangeJobLevel(CharacterChangeJobLevel),
    CharacterChangeJob(CharacterChangeJob),
    CharacterKillMonster(CharacterKillMonster),
    CharacterPickUpItem(CharacterPickUpItem),
    CharacterUpdateStat(CharacterUpdateStat),
    CharacterSkillUpgrade(CharacterSkillUpgrade),
    CharacterHotkeyAdd(u32, Hotkey),
    CharacterHotkeyRemove(u32, usize),
    MapNotifyItemRemoved(u32),
    CharacterDropItem(CharacterRemoveItem),
    CharacterResetSkills(u32),
    CharacterResetStats(u32),
    CharacterUpdateSpeed(u32, u16),
    CharacterRestoreAllHpAndSP(u32),
    CharacterRequestCardCompositionList(CharacterEquipItem),
    CharacterSlotCard(CharacterSlotCard),
    CharacterWarp(CharacterWarp),
    CharacterEnterServer(CharacterEnterServer),
    LoopBarrier(LoopBarrier),
    StateQuery(StateQuery),
    PrepareEnter { account_id: u32, barrier: LoopBarrier },
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct CharacterApplyStatusEffect {
    pub char_id: u32,
    pub application: StatusEffectApplication,
}

/// The arguments of `Character::new`. `Character` itself is not `Send`, so the
/// game loop builds it.
pub struct NewCharacter {
    pub name: String,
    pub char_id: u32,
    pub account_id: u32,
    pub status: Status,
    pub x: u16,
    pub y: u16,
    pub dir: u16,
    pub map_name: String,
    pub sex: u8,
    pub hotkeys: Vec<Hotkey>,
    pub inventory: Vec<InventoryItemModel>,
    pub temporary_bonuses: TemporaryStatusBonuses,
}

#[derive(Clone)]
pub struct CharacterEnterServer {
    pub char_id: u32,
    character: Arc<Mutex<Option<NewCharacter>>>,
    ack: SyncSender<()>,
}

impl CharacterEnterServer {
    pub fn new(new_character: NewCharacter) -> (Self, Receiver<()>) {
        let (ack, ack_receiver) = sync_channel(1);
        let event = Self {
            char_id: new_character.char_id,
            character: Arc::new(Mutex::new(Some(new_character))),
            ack,
        };
        (event, ack_receiver)
    }

    pub fn cancel_handle(&self) -> EnterServerCancel {
        EnterServerCancel {
            character: self.character.clone(),
        }
    }

    /// `None` once a clone of this event has taken it.
    pub(crate) fn take(&self) -> Option<NewCharacter> {
        self.character.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Never blocks the game loop, the handler may have stopped waiting.
    pub(crate) fn acknowledge(&self) {
        self.ack.try_send(()).ok();
    }
}

impl PartialEq for CharacterEnterServer {
    fn eq(&self, other: &Self) -> bool {
        self.char_id == other.char_id && Arc::ptr_eq(&self.character, &other.character)
    }
}

impl Debug for CharacterEnterServer {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharacterEnterServer").field("char_id", &self.char_id).finish()
    }
}

/// Withdraws a queued `CharacterEnterServer`. It holds no ack sender, so a
/// dropped event still disconnects the receiver.
pub struct EnterServerCancel {
    character: Arc<Mutex<Option<NewCharacter>>>,
}

impl EnterServerCancel {
    /// `false` when the game loop already took the character.
    pub(crate) fn cancel(&self) -> bool {
        self.character.lock().unwrap_or_else(PoisonError::into_inner).take().is_some()
    }
}

/// Acknowledged by the game loop once everything queued for earlier ticks has
/// run.
#[derive(Clone)]
pub struct LoopBarrier {
    ack: SyncSender<()>,
    token: Arc<()>,
}

impl LoopBarrier {
    pub fn new() -> (Self, Receiver<()>) {
        let (ack, ack_receiver) = sync_channel(1);
        let barrier = Self { ack, token: Arc::new(()) };
        (barrier, ack_receiver)
    }

    /// Never blocks the game loop, the handler may have stopped waiting.
    pub(crate) fn acknowledge(&self) {
        self.ack.try_send(()).ok();
    }
}

impl PartialEq for LoopBarrier {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.token, &other.token)
    }
}

impl Debug for LoopBarrier {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopBarrier").finish()
    }
}

/// `x`/`y` may be `RANDOM_CELL`.
#[derive(Debug, PartialEq, Clone)]
pub struct CharacterWarp {
    pub char_id: u32,
    pub map_name: String,
    pub x: u16,
    pub y: u16,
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
    pub start_at: u128,
    pub destination: Position,
    pub current_position: Position,
    pub path: Vec<Movement>,
    pub cancel_attack: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterLook {
    pub char_id: u32,
    pub look_type: LookType,
    pub look_value: u16,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterSetPkMode {
    pub char_id: u32,
    pub on: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterSetMount {
    pub char_id: u32,
    pub mount: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterSetPosture {
    pub char_id: u32,
    pub posture: Posture,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterMentorshipRequest {
    pub char_id: u32,
    pub action: MentorshipAction,
    pub target_id: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterMentorshipReply {
    pub char_id: u32,
    pub action: MentorshipAction,
    pub inviter_id: u32,
    pub accept: bool,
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
    pub buy: bool,                  // indicate zeny should be used to buy item (zeny will be updated)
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
}

#[derive(Debug, PartialEq, Clone)]
pub struct CharacterUseSkill {
    pub char_id: u32,
    pub target_id: u32,
    pub skill_id: u32,
    pub skill_level: u8,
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

impl GameEvent {
    pub fn inventory_gated_char_id(&self) -> Option<u32> {
        match self {
            GameEvent::CharacterAddItems(event) => Some(event.char_id),
            GameEvent::CharacterPickUpItem(event) => Some(event.char_id),
            GameEvent::CharacterDropItem(event) => Some(event.char_id),
            GameEvent::CharacterSellItems(event) => Some(event.char_id),
            GameEvent::CharacterSlotCard(event) => Some(event.char_id),
            GameEvent::CharacterUseItem(event) => Some(event.char_id),
            GameEvent::CharacterEquipItem(event) => Some(event.char_id),
            GameEvent::CharacterTakeoffEquipItem(event) => Some(event.char_id),
            GameEvent::CharacterInitInventory(char_id) => Some(*char_id),
            GameEvent::CharacterUpdateZeny(event) => Some(event.char_id),
            _ => None,
        }
    }
}

type StateQueryFn = Box<dyn FnOnce(&ServerState) + Send>;

/// Runs on the world loop against its own `ServerState`.
#[derive(Clone)]
pub struct StateQuery {
    query: Arc<Mutex<Option<StateQueryFn>>>,
}

impl StateQuery {
    pub(crate) fn new(query: impl FnOnce(&ServerState) + Send + 'static) -> Self {
        Self {
            query: Arc::new(Mutex::new(Some(Box::new(query)))),
        }
    }

    pub(crate) fn run(&self, state: &ServerState) {
        let query = self.query.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(query) = query {
            query(state);
        }
    }
}

impl PartialEq for StateQuery {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.query, &other.query)
    }
}

impl Debug for StateQuery {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StateQuery").finish()
    }
}
