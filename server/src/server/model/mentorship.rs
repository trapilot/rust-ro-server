use std::collections::HashMap;

use configuration::configuration::MentorshipConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentorshipAction {
    List = 0,
    TakeDisciple = 1,
    AskMentor = 2,
    Leave = 3,
    Transfer = 4,
}

impl MentorshipAction {
    pub fn from_u8(value: u8) -> Option<Self> {
        [Self::List, Self::TakeDisciple, Self::AskMentor, Self::Leave, Self::Transfer]
            .into_iter()
            .find(|action| action.value() == value)
    }

    pub fn needs_consent(self) -> bool {
        matches!(self, Self::TakeDisciple | Self::AskMentor | Self::Transfer)
    }

    pub fn value(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentorshipResult {
    Bonded = 0,
    Ended = 1,
    Refused = 2,
    NotNearby = 3,
    LevelMismatch = 4,
    MentorFull = 5,
    AlreadyBound = 6,
    NotRelated = 7,
    Busy = 8,
    DailyLimitReached = 9,
    TransferStarted = 10,
    TransferEnded = 11,
    InviteExpired = 12,
    InviteSent = 13,
    Closed = 14,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mentorship {
    pub mentor_id: u32,
    pub mentor_name: String,
    pub disciple_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyUsage {
    pub day: i32,
    pub ticks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invite {
    pub inviter_id: u32,
    pub action: MentorshipAction,
    pub expires_at: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    pub mentor_id: u32,
    pub disciple_id: u32,
    pub next_exp_at: u128,
}

#[derive(Debug, Default)]
pub struct Mentorships {
    pub enabled: bool,
    pub relations: HashMap<u32, Mentorship>,
    pub usages: HashMap<u32, DailyUsage>,
    pub invites: HashMap<u32, Invite>,
    pub last_invite_at: HashMap<u32, u128>,
    pub transfers: Vec<Transfer>,
}

impl Mentorships {
    pub fn load(&mut self, relations: Vec<(u32, Mentorship)>, usages: Vec<(u32, DailyUsage)>) {
        self.relations = relations.into_iter().collect();
        self.usages = usages.into_iter().collect();
        self.enabled = true;
    }

    pub fn is_mentor_of(&self, mentor_id: u32, disciple_id: u32) -> bool {
        self.relations
            .get(&disciple_id)
            .is_some_and(|relation| relation.mentor_id == mentor_id)
    }

    pub fn disciple_of_pair(&self, first: u32, second: u32) -> Option<u32> {
        if self.is_mentor_of(first, second) {
            return Some(second);
        }
        self.is_mentor_of(second, first).then_some(first)
    }

    pub fn disciples_of(&self, mentor_id: u32) -> Vec<(u32, &Mentorship)> {
        let mut disciples: Vec<(u32, &Mentorship)> = self
            .relations
            .iter()
            .filter(|(_, relation)| relation.mentor_id == mentor_id)
            .map(|(disciple_id, relation)| (*disciple_id, relation))
            .collect();
        disciples.sort_by_key(|(disciple_id, _)| *disciple_id);
        disciples
    }

    pub fn has_relation(&self, char_id: u32) -> bool {
        self.relations.contains_key(&char_id) || self.relations.values().any(|relation| relation.mentor_id == char_id)
    }

    pub fn used_ticks(&self, char_id: u32, day: i32) -> u32 {
        self.usages
            .get(&char_id)
            .filter(|usage| usage.day == day)
            .map_or(0, |usage| usage.ticks)
    }

    pub fn add_used_tick(&mut self, char_id: u32, day: i32) -> u32 {
        let ticks = self.used_ticks(char_id, day).saturating_add(1);
        self.usages.insert(char_id, DailyUsage { day, ticks });
        ticks
    }

    pub fn is_transferring(&self, char_id: u32) -> bool {
        self.transfers
            .iter()
            .any(|transfer| transfer.mentor_id == char_id || transfer.disciple_id == char_id)
    }

    pub fn bond_error(
        &self,
        cfg: &MentorshipConfig,
        (mentor_id, mentor_level): (u32, u32),
        (disciple_id, disciple_level): (u32, u32),
    ) -> Option<MentorshipResult> {
        if self.relations.contains_key(&disciple_id) || self.is_mentor_of(disciple_id, mentor_id) {
            return Some(MentorshipResult::AlreadyBound);
        }
        if !levels_match(cfg, mentor_level, disciple_level) {
            return Some(MentorshipResult::LevelMismatch);
        }
        let full = self.disciples_of(mentor_id).len() >= cfg.max_disciples as usize;
        full.then_some(MentorshipResult::MentorFull)
    }
}

pub fn day_of(tick_ms: u128, utc_offset_minutes: i32) -> i32 {
    ((tick_ms as i128 + utc_offset_minutes as i128 * 60_000) / 86_400_000) as i32
}

pub fn levels_match(cfg: &MentorshipConfig, mentor_level: u32, disciple_level: u32) -> bool {
    mentor_level >= cfg.mentor_min_level && mentor_level >= disciple_level.saturating_add(cfg.min_level_gap)
}
