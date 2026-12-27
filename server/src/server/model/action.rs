use models::enums::skill::SkillType;
use models::enums::status::StatusEffect;
use models::status::StatusSnapshot;
use models::status_bonus::TemporaryStatusBonuses;
use skills::Skill;

#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub target: u32,
    pub repeat: bool,
    pub last_attack_tick: u128,
    pub last_attack_motion: u32,
    pub requested_at: u128,
    pub chase_goal: Option<(u16, u16)>,
}

#[derive(Clone, Copy, Debug)]
pub struct PendingSkill {
    pub target_id: u32,
    pub ground: Option<(u16, u16)>,
    pub skill_id: u32,
    pub skill_level: u8,
    pub requested_at: u128,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Damage {
    pub target_id: u32,
    pub attacker_id: u32,
    pub damage: u32,
    pub attacked_at: u128,
    /// Duration in ms the target cannot move after being hit (flinch/hit stun)
    pub damage_motion: u32,
}

#[derive(Debug, PartialEq, Clone)]
pub struct AddBonuses {
    pub target_id: u32,
    pub effects: Vec<StatusEffect>,
    pub bonuses: TemporaryStatusBonuses,
}

pub struct SkillInUse {
    pub target: Option<u32>,
    pub ground: Option<(u16, u16)>,
    pub start_skill_tick: u128,
    pub skill: Box<dyn Skill>,
    pub used_at_tick: Option<u128>, // when the skill was actually used
}

pub struct GroundSkillTarget {
    pub mob_id: u32,
    pub mob_class: i32,
    pub status: StatusSnapshot,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillCost {
    pub items: Vec<(usize, i16)>,
    pub zeny: u32,
}

impl SkillCost {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.zeny == 0
    }
}

pub struct GroundSkillUsed {
    pub sp_cost: u32,
    pub hp_cost: u32,
    pub cost: SkillCost,
    pub damages: Vec<Damage>,
}

pub struct SkillCasted {
    requirements_valid: bool,
    no_delay: bool,
}

impl SkillCasted {
    pub fn invalid() -> Self {
        Self {
            requirements_valid: false,
            no_delay: false,
        }
    }

    pub fn valid() -> Self {
        Self {
            requirements_valid: true,
            no_delay: false,
        }
    }

    pub fn no_delay() -> Self {
        Self {
            requirements_valid: true,
            no_delay: true,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.requirements_valid
    }

    pub fn has_no_delay(&self) -> bool {
        self.no_delay
    }
}

pub struct SkillUsed {
    pub skill_type: SkillType,
    pub source_id: u32,
    pub target_id: u32,
    // When negative it heals target
    pub damage_to_target: i32,
    // When negative it heals self
    pub damage_to_self: i32,
    pub effects: Vec<StatusEffect>,
    pub bonuses_to_target: TemporaryStatusBonuses,
    pub bonuses_to_self: TemporaryStatusBonuses,
    // For offensive skills
    pub attacked_at: u128,
    /// Duration in ms the target cannot move after being hit
    pub damage_motion: u32,
    pub sp_cost: u32,
    pub hp_cost: u32,
    pub cost: SkillCost,
    pub heal_to_target: u32,
}

impl SkillUsed {
    pub fn to_damage(&self) -> Damage {
        Damage {
            target_id: self.target_id,
            attacker_id: self.source_id,
            damage: self.damage_to_target as u32,
            attacked_at: self.attacked_at,
            damage_motion: self.damage_motion,
        }
    }
}
