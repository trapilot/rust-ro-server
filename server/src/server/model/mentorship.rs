use std::collections::HashMap;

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
