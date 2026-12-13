use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::{env, fs};

use accessor::{GettersAll, Setters, SettersAll};
use models::enums::class::JobName;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::element::Element;
use models::enums::skill::{
    SkillCastTimeDelayType, SkillCopyType, SkillDamageFlags, SkillDamageType, SkillFlags, SkillState, SkillTargetType, SkillType,
    SkillUnitType,
};
use models::enums::status::StatusEffect;
use models::enums::unit::UnitTargetType;
use models::enums::weapon::{AmmoType, WeaponType};
use models::enums::{EnumWithMaskValueU64, EnumWithNumberValue, EnumWithStringValue};
use models::status_bonus::StatusBonusFlag;
use serde::{Deserialize, Deserializer, Serialize};

use crate::bonus_type_wrapper::BonusTypeWrapper;
use crate::serde_helper::*;

pub const STATUS_EFFECT_CONFIG_PATH: &str = "./config/status_effect.json";
pub const MOVE_MODE_CONFIG_PATH: &str = "./config/move_mode.json";
pub const MENTORSHIP_CONFIG_PATH: &str = "./config/mentorship.json";
const DEFAULT_LOG_LEVEL: &str = "info";
const LOG_LEVELS: [&str; 4] = ["debug", "info", "warn", "error"];

#[derive(Deserialize, Debug, Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub game: GameConfig,
    pub database: DatabaseConfig,
    pub proxy: ProxyConfig,
    pub maps: MapConfig,
    #[serde(default)]
    pub login: LoginConfig,
}

#[derive(Deserialize, Debug, Setters, Clone)]
pub struct ServerConfig {
    #[set]
    pub log_level: Option<String>,
    #[set]
    pub trace_packet: bool,
    #[set]
    pub log_level_module_override: Vec<String>,
    pub accounts: Vec<u32>,
    pub port: u16,
    pub enable_visual_debugger: bool,
    pub packetver: u32,
    #[serde(default = "default_gm_min_group_id")]
    pub gm_min_group_id: i16,
    #[serde(default = "default_public_ip")]
    pub public_ip: String,
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    #[serde(default = "default_max_connections_per_ip")]
    pub max_connections_per_ip: usize,
    #[serde(default = "default_idle_timeout_secs")]
    pub idle_timeout_secs: u64,
    #[serde(default = "default_write_timeout_ms")]
    pub write_timeout_ms: u64,
    #[serde(default = "default_max_recv_buffer")]
    pub max_recv_buffer: usize,
    #[serde(default = "default_outbound_queue_capacity")]
    pub outbound_queue_capacity: usize,
    #[serde(default = "default_handoff_timeout_secs")]
    pub handoff_timeout_secs: u64,
}

#[derive(Deserialize, Debug, SettersAll, Clone)]
pub struct GameConfig {
    pub default_char_speed: u16,
    pub max_inventory: u16,
    #[serde(default = "default_max_character_slots")]
    pub max_character_slots: u8,
    pub max_base_level: u32,
    pub mob_density: f32,
    pub mob_move_frequency_when_player_around: f32,
    pub mob_move_frequency_when_no_player_around: f32,
    pub mob_spawn_refresh_frequency: f32,
    pub mob_action_refresh_frequency: f32,
    pub drop_rate: f32,
    pub drop_rate_mvp: f32,
    pub drop_rate_card: f32,
    pub base_exp_rate: f32,
    pub job_exp_rate: f32,
    pub max_stat_level: u16,
    pub mob_dropped_item_locked_to_owner_duration_in_secs: u16,
    pub player_dropped_item_locked_to_owner_duration_in_secs: u16,
    #[serde(default = "default_autosave_interval_secs")]
    pub autosave_interval_secs: u64,
    #[serde(skip)]
    pub status_point_rewards: Vec<StatusPointReward>,
    #[serde(skip)]
    pub status_point_raising_cost: Vec<StatusPointRaisingCost>,
    #[serde(skip)]
    pub exp_requirements: ExpRequirement,
    #[serde(skip)]
    pub status_effect: StatusEffectConfig,
    #[serde(skip)]
    pub move_mode: MoveModeConfig,
    #[serde(skip)]
    pub mentorship: MentorshipConfig,
}

fn default_max_character_slots() -> u8 {
    20
}

fn default_gm_min_group_id() -> i16 {
    10
}

fn default_public_ip() -> String {
    "127.0.0.1".to_string()
}

fn default_max_connections() -> usize {
    2000
}

fn default_max_connections_per_ip() -> usize {
    16
}

fn default_idle_timeout_secs() -> u64 {
    120
}

fn default_write_timeout_ms() -> u64 {
    500
}

fn default_outbound_queue_capacity() -> usize {
    1024
}

fn default_handoff_timeout_secs() -> u64 {
    60
}

fn default_max_recv_buffer() -> usize {
    65536
}

fn default_proxy_enabled() -> bool {
    false
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct LoginConfig {
    pub max_failed_attempts: u32,
    pub window_secs: u64,
    pub lockout_secs: u64,
    pub bcrypt_cost: u32,
}

impl Default for LoginConfig {
    fn default() -> Self {
        LoginConfig {
            max_failed_attempts: 5,
            window_secs: 60,
            lockout_secs: 300,
            bcrypt_cost: 10,
        }
    }
}

pub fn ipv4_to_wire(ip: &str) -> Option<u32> {
    ip.parse::<std::net::Ipv4Addr>().ok().map(|ip| u32::from_le_bytes(ip.octets()))
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StatusEffectConfig {
    pub p_max: f32,
    pub p_guaranteed: f32,
    pub level_factor_per_level: f32,
    pub level_factor_min: f32,
    pub level_factor_max: f32,
    pub element_counter_bonus: f32,
    pub element_countered_malus: f32,
    pub pvp_duration_factor: f32,
    pub boss_duration_factor: f32,
    pub dot_tick_ms: u32,
    pub dot_on_hit_damage_percent: f32,
    pub debuff_stack_cap_percent: f32,
    pub effects: HashMap<String, StatusEffectEntry>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct StatusEffectEntry {
    pub element: Option<String>,
    pub rate: f32,
    pub duration: u32,
    pub min: u32,
    pub max: u32,
    pub immune: u32,
    pub boss_immune: bool,
    pub speed_percent: Option<i32>,
    pub aspd_percent: Option<i32>,
    pub break_on_element: Option<String>,
    pub can_kill: bool,
    pub damage_percent: Option<i32>,
    pub max_cells: Option<u8>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MoveModeConfig {
    pub max_stamina: u16,
    pub drain_per_cell: u16,
    pub drain_per_cell_mounted: u16,
    pub regen_per_interval: u16,
    pub regen_interval_ms: u32,
    pub meditate_regen_percent: u16,
    pub recover_percent: u16,
    pub walk_speed_percent: i32,
    pub mount_speed_percent: i32,
    pub mount_required_item_ids: Vec<i32>,
    pub mount_forbidden_maps: Vec<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MentorshipConfig {
    pub mentor_min_level: u32,
    pub min_level_gap: u32,
    pub max_disciples: u32,
    pub invite_range_cells: u16,
    pub invite_timeout_ms: u32,
    pub invite_cooldown_ms: u32,
    pub transfer_range_cells: u16,
    pub transfer_interval_ms: u32,
    pub disciple_exp_permyriad: u32,
    pub mentor_exp_permyriad: u32,
    pub disciple_daily_ticks: u32,
    pub mentor_daily_ticks: u32,
    pub day_utc_offset_minutes: i32,
}

impl StatusEffectConfig {
    pub fn entry(&self, name: &str) -> Option<&StatusEffectEntry> {
        self.effects.get(name)
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatusOnHit {
    /// 0 for every level.
    #[serde(default)]
    pub level: u32,
    #[serde(deserialize_with = "deserialize_status_effect")]
    pub effect: StatusEffect,
    #[serde(default)]
    pub rate: f32,
    #[serde(default)]
    pub duration: Option<u32>,
    #[serde(default)]
    pub magnitude: i32,
    #[serde(default)]
    pub magnitude2: i32,
    #[serde(default)]
    pub guaranteed: bool,
    #[serde(default)]
    pub element: Option<String>,
    #[serde(default)]
    pub stat: Option<String>,
}

/// `deserialize_string_enum` panics on an unknown name.
fn deserialize_status_effect<'de, D>(deserializer: D) -> Result<StatusEffect, D::Error>
where
    D: Deserializer<'de>,
{
    let name: String = Deserialize::deserialize(deserializer)?;
    StatusEffect::try_from_string(&name).map_err(serde::de::Error::custom)
}

#[derive(Deserialize, Default, Debug, SettersAll, Clone)]
pub struct ExpRequirement {
    pub base_next_level_requirement: BaseLevelRequirement,
    pub job_next_level_requirement: JobLevelRequirement,
}

#[derive(Deserialize, Default, Debug, SettersAll, Clone)]
pub struct BaseLevelRequirement {
    #[serde(rename = "Normal")]
    pub normal: Vec<u32>,
    #[serde(rename = "Transcendent")]
    pub transcendent: Vec<u32>,
}

#[derive(Deserialize, Default, Debug, SettersAll, Clone)]
pub struct JobLevelRequirement {
    #[serde(rename = "Novice")]
    pub novice: Vec<u32>,
    #[serde(rename = "FirstClass")]
    pub first_class: Vec<u32>,
    #[serde(rename = "SecondClass")]
    pub second_class: Vec<u32>,
    #[serde(rename = "TranscendedNovice")]
    pub transcended_novice: Vec<u32>,
    #[serde(rename = "TranscendedFirstClass")]
    pub transcended_first_class: Vec<u32>,
    #[serde(rename = "TranscendedSecondClass")]
    pub transcended_second_class: Vec<u32>,
    #[serde(rename = "TaekwonClass")]
    pub taekwon_class: Vec<u32>,
    #[serde(rename = "NinjaGunslingerClass")]
    pub gunslinger_class: Vec<u32>,
}

#[derive(Deserialize, Debug, SettersAll, Clone)]
pub struct StatusPointReward {
    pub level_min: u16,
    pub level_max: u16,
    pub reward: u16,
}

#[derive(Deserialize, Debug, SettersAll, Clone)]
pub struct StatusPointRaisingCost {
    pub level_min: u16,
    pub level_max: u16,
    pub raising_cost: u16,
}

#[derive(Deserialize, Debug, Setters, Clone)]
pub struct DatabaseConfig {
    pub db: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    #[set]
    pub password: Option<String>,
    #[serde(default = "default_db_max_connections")]
    pub max_connections: u32,
    #[serde(default = "default_db_min_connections")]
    pub min_connections: u32,
    #[serde(default = "default_db_acquire_timeout_ms")]
    pub acquire_timeout_ms: u64,
}

fn default_db_max_connections() -> u32 {
    20
}

fn default_db_min_connections() -> u32 {
    5
}

fn default_db_acquire_timeout_ms() -> u64 {
    5000
}

fn default_autosave_interval_secs() -> u64 {
    300
}

#[derive(Deserialize, Debug, Clone)]
pub struct MapConfig {
    pub cities: Vec<CityConfig>,
    /// Maps offered to the player when creating a character, in display order.
    /// The first entry is the default starting point.
    #[serde(default)]
    pub starting_maps: Vec<CityConfig>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct CityConfig {
    pub name: String,
    pub x: u16,
    pub y: u16,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ProxyConfig {
    #[serde(default = "default_proxy_enabled")]
    pub enabled: bool,
    pub remote_login_server_ip: String,
    pub remote_login_server_port: u16,
    pub remote_char_server_ip: String,
    pub remote_char_server_port: u16,
    pub local_char_server_port: u16,
    pub remote_map_server_ip: String,
    pub remote_map_server_port: u16,
    pub local_map_server_port: u16,
}

#[derive(Deserialize, Serialize, Debug, Clone, GettersAll)]
pub struct InternalJobsConfig {
    level: HashMap<String, JobLevel>,
    pub jobs: BTreeMap<String, InternalJobConfig>,
}

#[derive(Deserialize, Serialize, Debug, Clone, GettersAll)]
pub struct JobLevel {
    #[serde(rename = "maxJobLevel")]
    max_job_level: u8,
    #[serde(rename = "minJobLevelToChangeJob")]
    min_job_level_to_change_job: u8,
}

#[derive(Deserialize, Serialize, Debug, Clone, SettersAll, GettersAll)]
pub struct InternalJobConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    base_weight: Option<u32>,
    id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inherit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inherit_sp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inherit_hp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_hp: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_sp: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bonus_stats: Option<Vec<BTreeMap<String, i16>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_aspd: Option<BTreeMap<String, u32>>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
pub struct JobConfig {
    name: String,
    id: u32,
    base_weight: u32,
    base_hp: Vec<u32>,
    base_sp: Vec<u32>,
    base_aspd: BTreeMap<String, u32>,
    bonus_stats: Vec<BTreeMap<String, i16>>,
    job_level: JobLevel,
}

#[derive(Deserialize, Debug, Clone)]
pub struct SkillsConfig {
    #[serde(rename = "skills", deserialize_with = "deserialize_skills")]
    pub skills: HashMap<u32, SkillConfig>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct SkillConfig {
    pub id: u32,
    pub name: String,
    pub description: String,
    #[serde(rename = "maxLevel")]
    max_level: u32,
    #[serde(rename = "type", deserialize_with = "deserialize_optional_string_enum", default)]
    skill_type: Option<SkillType>,
    #[serde(
        rename = "targetType",
        deserialize_with = "deserialize_string_enum",
        default = "SkillTargetType::default"
    )]
    target_type: SkillTargetType,
    #[serde(rename = "damageflags", deserialize_with = "deserialize_damage_flags", default)]
    damage_flags: Option<u64>,
    #[serde(rename = "bonusflags", deserialize_with = "deserialize_bonus_flags", default)]
    bonus_flags: Option<u64>,
    #[serde(rename = "flags", deserialize_with = "deserialize_skill_flags", default)]
    pub flags: Option<u64>,
    #[serde(default)]
    range: Option<i32>,
    #[serde(rename = "rangePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    range_per_level: Option<Vec<i32>>,
    #[serde(deserialize_with = "deserialize_optional_string_enum", default)]
    damage_type: Option<SkillDamageType>,
    #[serde(rename = "hitCount", default)]
    hit_count: Option<i32>,
    #[serde(rename = "hitCountPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    hit_count_per_level: Option<Vec<i32>>,
    #[serde(deserialize_with = "deserialize_optional_string_enum", default)]
    element: Option<Element>,
    element_per_level: Option<Vec<InternalSkillElement>>,
    #[serde(rename = "splashArea", default)]
    splash_area: Option<i32>,
    #[serde(rename = "splashAreaPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    splash_area_per_level: Option<Vec<i32>>,
    #[serde(rename = "activeInstance", default)]
    active_instance: Option<u32>,
    #[serde(rename = "activeInstancePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    active_instance_per_level: Option<Vec<i32>>,
    #[serde(rename = "copyflags", deserialize_with = "deserialize_copy_flags", default)]
    copy_flags: Option<u64>,
    #[serde(rename = "castCancel", default)]
    cast_cancel: bool,
    #[serde(rename = "castDefenseReduction", default)]
    cast_defense_reduction: u32,
    #[serde(rename = "castTime", default)]
    cast_time: Option<u32>,
    #[serde(rename = "castTimePerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    cast_time_per_level: Option<Vec<u32>>,
    #[serde(rename = "afterCastActDelay", default)]
    after_cast_act_delay: Option<u32>,
    #[serde(rename = "afterCastActDelayPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    after_cast_act_delay_per_level: Option<Vec<u32>>,
    #[serde(rename = "afterCastActDelay", skip_deserializing)]
    after_cast_walk_delay: Option<u32>,
    #[serde(rename = "afterCastActDelayPerLevel", skip_deserializing)]
    after_cast_walk_delay_per_level: Option<Vec<u32>>,
    #[serde(rename = "duration1", default)]
    duration1: Option<u32>,
    #[serde(rename = "duration1PerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    duration1_per_level: Option<Vec<u32>>,
    #[serde(rename = "duration2", default)]
    duration2: Option<u32>,
    #[serde(rename = "duration2PerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    duration2_per_level: Option<Vec<u32>>,
    #[serde(rename = "cooldown", default)]
    cooldown: Option<u32>,
    #[serde(rename = "cooldownPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    cooldown_per_level: Option<Vec<u32>>,
    #[serde(rename = "fixedCastTime", default)]
    fixed_cast_time: Option<u32>,
    #[serde(rename = "fixedCastTimePerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    fixed_cast_time_per_level: Option<Vec<u32>>,
    #[serde(rename = "casttimeflags", deserialize_with = "deserialize_skill_cast_time_delay_flags", default)]
    cast_time_flags: Option<u64>,
    #[serde(rename = "castdelayflags", deserialize_with = "deserialize_skill_cast_time_delay_flags", default)]
    cast_delay_flags: Option<u64>,
    requires: Option<SkillRequirements>,
    #[serde(rename = "skiprequires")]
    skip_requires: Option<SkillSkipRequirements>,
    unit: Option<SkillUnit>,
    #[serde(rename = "dmgWaves", default)]
    dmg_waves: Option<u32>,

    #[serde(rename = "aoesize", default)]
    aoesize: Option<String>,
    #[serde(rename = "dmgAtkPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_atk_per_level: Option<Vec<f32>>,
    #[serde(rename = "dmgAtk", default)]
    dmg_atk: Option<f32>,
    #[serde(rename = "dmgMatkPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_matk_per_level: Option<Vec<f32>>,
    #[serde(rename = "spLossPerSecondPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    sp_loss_per_second_per_level: Option<Vec<f32>>,
    #[serde(rename = "aoesplash", default)]
    aoesplash: Option<u32>,
    #[serde(rename = "knockbackPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    knockback_per_level: Option<Vec<u32>>,
    #[serde(rename = "knockback", default)]
    knockback: Option<u32>,
    #[serde(rename = "knockbackRangePerLevel", deserialize_with = "deserialize_tuples_range_u32", default)]
    knockback_range_per_level: Option<Vec<(u32, u32)>>,
    #[serde(rename = "trapHpPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    trap_hp_per_level: Option<Vec<i32>>,
    #[serde(rename = "aoeactPerLevel", deserialize_with = "deserialize_tuples_string", default)]
    aoeact_per_level: Option<Vec<String>>,
    #[serde(rename = "dmgMatk", default)]
    dmg_matk: Option<f32>,
    #[serde(rename = "dmgWavesPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_waves_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgLvPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_lv_per_level: Option<Vec<i32>>,
    #[serde(rename = "aoesizePerLevel", deserialize_with = "deserialize_tuples_string", default)]
    aoesize_per_level: Option<Vec<String>>,
    #[serde(rename = "craftPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    craft_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_per_level: Option<Vec<f32>>,
    #[serde(rename = "spLoss", default)]
    sp_loss: Option<f32>,
    #[serde(rename = "expPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    exp_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "skillDelayInSecPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    skill_delay_in_sec_per_level: Option<Vec<f32>>,
    #[serde(rename = "healspPercentagePerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    healsp_percentage_per_level: Option<Vec<f32>>,
    #[serde(rename = "dmgOuterPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_outer_per_level: Option<Vec<f32>>,
    #[serde(rename = "healbasePerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    healbase_per_level: Option<Vec<f32>>,
    #[serde(rename = "buyPricePercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    buy_price_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "healhpPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    healhp_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "healhpPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    healhp_per_level: Option<Vec<f32>>,
    #[serde(rename = "dmgSPPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_s_p_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "maxLvPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    max_lv_per_level: Option<Vec<i32>>,
    #[serde(rename = "plantHpPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    plant_hp_per_level: Option<Vec<i32>>,
    #[serde(rename = "plantTypePerLevel", deserialize_with = "deserialize_tuples_string", default)]
    plant_type_per_level: Option<Vec<String>>,
    #[serde(rename = "healPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    heal_per_level: Option<Vec<i32>>,
    #[serde(rename = "healPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    heal_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "stunDurationPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    stun_duration_per_level: Option<Vec<i32>>,
    #[serde(rename = "refinePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    refine_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgDecayPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_decay_per_level: Option<Vec<f32>>,
    #[serde(rename = "memosPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    memos_per_level: Option<Vec<i32>>,
    #[serde(rename = "weightLimitPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    weight_limit_per_level: Option<Vec<i32>>,
    #[serde(rename = "salePricePercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    sale_price_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "itemsPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    items_per_level: Option<Vec<i32>>,
    #[serde(rename = "katarOffhandDmgPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    katar_offhand_dmg_percentage_per_level: Option<Vec<i32>>,

    #[serde(rename = "recursionPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    recursion_per_level: Option<Vec<i32>>,
    #[serde(rename = "wallHpPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    wall_hp_per_level: Option<Vec<i32>>,

    #[serde(rename = "blindDurationPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    blind_duration_per_level: Option<Vec<i32>>,
    #[serde(rename = "freezeDurationPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    freeze_duration_per_level: Option<Vec<i32>>,
    #[serde(rename = "falconAtkPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    falcon_atk_per_level: Option<Vec<i32>>,
    #[serde(rename = "mspdwallPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    mspdwall_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "autospellLimitPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    autospell_limit_per_level: Option<Vec<i32>>,
    #[serde(rename = "healhp", default)]
    healhp: Option<i32>,
    #[serde(rename = "hpmaxVitPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    hpmax_vit_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmg", default)]
    dmg: Option<i32>,
    #[serde(rename = "dmgBowPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_bow_per_level: Option<Vec<f32>>,
    #[serde(rename = "plantQuantityPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    plant_quantity_per_level: Option<Vec<i32>>,
    #[serde(rename = "plantMovePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    plant_move_per_level: Option<Vec<i32>>,
    #[serde(rename = "delaypartyInSecPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    delayparty_in_sec_per_level: Option<Vec<f32>>,
    #[serde(rename = "delaypartyInSecPerLevel", skip_deserializing)]
    delayuser_in_sec_per_level: Option<Vec<f32>>,
    #[serde(rename = "guardLvPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    guard_lv_per_level: Option<Vec<i32>>,
    #[serde(rename = "playersPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    players_per_level: Option<Vec<i32>>,
    #[serde(rename = "maxSpheresPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    max_spheres_per_level: Option<Vec<i32>>,
    #[serde(rename = "spheresPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    spheres_per_level: Option<Vec<i32>>,
    #[serde(rename = "disableDurationPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    disable_duration_per_level: Option<Vec<i32>>,
    #[serde(rename = "spLossPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    sp_loss_percentage_per_level: Option<Vec<i32>>,

    #[serde(rename = "intuserIntpartnerPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    intuser_intpartner_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgSPPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_s_p_per_level: Option<Vec<i32>>,
    #[serde(rename = "spRegenPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    sp_regen_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "hpLossPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    hp_loss_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "hpLossPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    hp_loss_per_level: Option<Vec<i32>>,
    #[serde(rename = "delayPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    delay_per_level: Option<Vec<f32>>,
    #[serde(rename = "dmgHPPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_h_p_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgSPChancePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_s_p_chance_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgIntPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    dmg_int_per_level: Option<Vec<i32>>,
    #[serde(rename = "smdefPercentagePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    smdef_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "skillFailureChance", default)]
    skill_failure_chance: Option<i32>,
    #[serde(rename = "snareDuration", default)]
    snare_duration: Option<i32>,
    #[serde(rename = "spRegenBonusRatio", default)]
    sp_regen_bonus_ratio: Option<f32>,
    #[serde(rename = "spRegenBonusPercentage", default)]
    sp_regen_bonus_percentage: Option<f32>,
    #[serde(rename = "distancePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    distance_per_level: Option<Vec<i32>>,
    #[serde(rename = "mapPerLevel", deserialize_with = "deserialize_tuples_string", default)]
    map_per_level: Option<Vec<String>>,
    #[serde(
        rename = "weightPercentageLimitPercentagePerLevel",
        deserialize_with = "deserialize_tuples_i32",
        default
    )]
    weight_percentage_limit_percentage_per_level: Option<Vec<i32>>,
    #[serde(rename = "spLossPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    sp_loss_per_level: Option<Vec<i32>>,
    #[serde(rename = "maxRefinePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    max_refine_per_level: Option<Vec<i32>>,
    #[serde(rename = "dmgPistolPerLevel", deserialize_with = "deserialize_tuples_f32", default)]
    dmg_pistol_per_level: Option<Vec<f32>>,
    #[serde(rename = "dmgRangePerLevel", deserialize_with = "deserialize_tuples_range_f32", default)]
    dmg_range_per_level: Option<Vec<(f32, f32)>>,
    #[serde(rename = "bonusToSelf", default)]
    bonus_to_self: Vec<BonusPerLevel>,
    #[serde(rename = "bonusToTarget", default)]
    bonus_to_target: Vec<BonusPerLevel>,
    #[serde(rename = "bonusToParty", default)]
    bonus_to_party: Vec<BonusPerLevel>,
    #[serde(rename = "bonusToSelfBeforeHit", default)]
    bonus_to_self_before_hit: Vec<BonusPerLevel>,
    #[serde(rename = "bonusToTargetBeforeHit", default)]
    bonus_to_target_before_hit: Vec<BonusPerLevel>,
    #[serde(rename = "effectClientIcon", deserialize_with = "deserialize_optional_string_enum", default)]
    effect_client_icon: Option<ClientEffectIcon>,
    #[serde(rename = "statusOnHit", default)]
    pub status_on_hit: Vec<SkillStatusOnHit>,
}

impl SkillConfig {
    pub fn status_on_hit_for_level(&self, level: u32) -> Vec<&SkillStatusOnHit> {
        self.status_on_hit
            .iter()
            .filter(|entry| entry.level == 0 || entry.level == level)
            .collect()
    }
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
pub struct BonusPerLevel {
    pub value: BonusTypeWrapper,
    pub level: Option<u8>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct SkillRequirements {
    #[serde(rename = "hpcost", default)]
    hp_cost: Option<u32>,
    #[serde(rename = "hpcostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    hp_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "spcost", default)]
    sp_cost: Option<u32>,
    #[serde(rename = "spcostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    sp_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "hpratecost", default)]
    hp_rate_cost: Option<u32>,
    #[serde(rename = "hpratecostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    hp_rate_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "spratecost", default)]
    sp_rate_cost: Option<u32>,
    #[serde(rename = "spratecostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    sp_rate_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "zenycost", default)]
    zeny_cost: Option<u32>,
    #[serde(rename = "zenycostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    zeny_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "weaponFlags", deserialize_with = "deserialize_weapon_flags", default)]
    weapon_flags: Option<u64>,
    #[serde(rename = "ammoFlags", deserialize_with = "deserialize_ammo_flags", default)]
    ammo_flags: Option<u64>,
    #[serde(rename = "ammoAmount", default)]
    ammo_amount: Option<u32>,
    #[serde(deserialize_with = "deserialize_optional_string_enum", default)]
    state: Option<SkillState>,
    #[serde(rename = "spiritSphereCost", default)]
    sphere_cost: Option<u32>,
    #[serde(rename = "spiritSphereCostPerLevel", deserialize_with = "deserialize_tuples_u32", default)]
    sphere_cost_per_level: Option<Vec<u32>>,
    #[serde(rename = "itemcost", default)]
    item_cost: Vec<InternalSkillItemCost>,
    #[serde(rename = "joblevel", default)]
    job_level: Option<u32>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct SkillSkipRequirements {
    #[serde(rename = "itemcost", default)]
    item_cost: Option<InternalSkillSkipItemCost>,
}

#[derive(Deserialize, Debug, Clone)]
#[allow(dead_code)]
pub struct SkillUnit {
    id: String,
    #[serde(rename = "alternateId", default)]
    alternate_id: Option<String>,
    #[serde(default)]
    layout: Option<i32>,
    #[serde(rename = "layoutPerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    layout_per_level: Option<Vec<i32>>,
    #[serde(default)]
    range: Option<i32>,
    #[serde(rename = "rangePerLevel", deserialize_with = "deserialize_tuples_i32", default)]
    range_per_level: Option<Vec<i32>>,
    interval: i32,
    #[serde(deserialize_with = "deserialize_optional_string_enum", default)]
    target: Option<UnitTargetType>,
    #[serde(deserialize_with = "deserialize_skill_unit_flags", default)]
    flag: Option<u64>,
}

macro_rules! deserialize_tuples {
    ($function:ident, $type:ty, $max:expr) => {
        fn $function<'de, D>(deserializer: D) -> Result<Option<Vec<$type>>, D::Error>
        where
            D: Deserializer<'de>,
        {
            let s: Vec<HashMap<String, $type>> = Deserialize::deserialize(deserializer)?;
            let mut res: Vec<$type> = vec![$max; s.len() + 1];
            for x in s.iter() {
                let (_, value) = x.iter().find(|(k, _)| k.as_str() != "level").unwrap();
                if *x.get("level").unwrap() as usize >= res.len() {
                    return Err(serde::de::Error::custom("Level is out of bounds"));
                }
                let _ = std::mem::replace(&mut res[*x.get("level").unwrap() as usize], *value);
            }
            Ok(Some(res))
        }
    };
}

#[derive(Deserialize, Debug, Clone)]
struct RangeTuple<T> {
    level: usize,
    value: Vec<T>,
}

fn deserialize_tuples_range_u32<'de, D>(deserializer: D) -> Result<Option<Vec<(u32, u32)>>, D::Error>
where
    D: Deserializer<'de>,
{
    let s: Vec<RangeTuple<u32>> = Deserialize::deserialize(deserializer)?;
    let mut res: Vec<(u32, u32)> = vec![(0, 0); s.len() + 1];
    for x in s.iter() {
        let _ = std::mem::replace(&mut res[x.level], (x.value[0], x.value[1]));
    }
    Ok(Some(res))
}

fn deserialize_tuples_range_f32<'de, D>(deserializer: D) -> Result<Option<Vec<(f32, f32)>>, D::Error>
where
    D: Deserializer<'de>,
{
    let s: Vec<RangeTuple<f32>> = Deserialize::deserialize(deserializer)?;
    let mut res: Vec<(f32, f32)> = vec![(0.0, 0.0); s.len() + 1];
    for x in s.iter() {
        let _ = std::mem::replace(&mut res[x.level], (x.value[0], x.value[1]));
    }
    Ok(Some(res))
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
struct StringTuple {
    level: usize,
    value: String,
}

fn deserialize_tuples_string<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    let s: Vec<StringTuple> = Deserialize::deserialize(deserializer)?;
    let mut res: Vec<String> = vec![String::new(); s.len() + 1];
    for x in s.iter() {
        let _ = std::mem::replace(&mut res[x.level], x.value.clone());
    }
    Ok(Some(res))
}

deserialize_tuples!(deserialize_tuples_i32, i32, i32::MAX);
deserialize_tuples!(deserialize_tuples_u32, u32, u32::MAX);
deserialize_tuples!(deserialize_tuples_f32, f32, f32::MAX);

fn deserialize_skills<'de, D>(deserializer: D) -> Result<HashMap<u32, SkillConfig>, D::Error>
where
    D: Deserializer<'de>,
{
    let skills: Vec<SkillConfig> = Deserialize::deserialize(deserializer)?;
    let mut skills_map: HashMap<u32, SkillConfig> = Default::default();
    skills.iter().for_each(|skill| {
        skills_map.insert(skill.id, skill.clone());
    });

    Ok(skills_map)
}

fn deserialize_damage_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, SkillDamageFlags>(deserializer)
}

fn deserialize_copy_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, SkillCopyType>(deserializer)
}

fn deserialize_skill_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, SkillFlags>(deserializer)
}

fn deserialize_bonus_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, StatusBonusFlag>(deserializer)
}

fn deserialize_weapon_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, WeaponType>(deserializer)
}

fn deserialize_ammo_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, AmmoType>(deserializer)
}

fn deserialize_skill_cast_time_delay_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, SkillCastTimeDelayType>(deserializer)
}

fn deserialize_skill_unit_flags<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_flags::<_, SkillUnitType>(deserializer)
}

fn deserialize_flags<'de, D, MaskEnum>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
    MaskEnum: EnumWithMaskValueU64 + EnumWithStringValue,
{
    let s: HashMap<String, bool> = Deserialize::deserialize(deserializer)?;
    let flags: u64 = s.iter().fold(0, |acc, (k, v)| {
        if *v {
            let mask_enum = MaskEnum::from_string_ignore_case(k);
            acc | mask_enum.as_flag()
        } else {
            acc
        }
    });
    Ok(Some(flags))
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct InternalSkillElement {
    level: u32,
    #[serde(deserialize_with = "deserialize_optional_string_enum")]
    element: Option<Element>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct InternalSkillItemCost {
    item: String,
    amount: u32,
    level: Option<u32>,
}

#[derive(Deserialize, Debug, Clone, GettersAll)]
#[allow(dead_code)]
pub struct InternalSkillSkipItemCost {
    #[serde(deserialize_with = "deserialize_optional_string_enum", default)]
    state: Option<SkillState>,
}

#[derive(Deserialize, Default, Debug, SettersAll, Clone)]
struct InternalJobsSkillTreeConfig {
    jobs_tree: HashMap<String, InternalSkillsTreeConfig>,
}

#[derive(Deserialize, Default, Debug, SettersAll, Clone)]
struct InternalSkillsTreeConfig {
    tree: Option<Vec<SkillInTree>>,
    inherit: Option<Vec<String>>,
}

#[derive(Deserialize, Default, Debug, SettersAll, GettersAll, Clone)]
pub struct SkillInTree {
    name: String,
    #[serde(default, rename = "jobLevel")]
    job_level: u8,
    requires: Option<Vec<SkillTreeRequirement>>,
}

#[derive(Deserialize, Default, Debug, SettersAll, GettersAll, Clone)]
pub struct SkillTreeRequirement {
    name: String,
    level: u8,
}

#[derive(Deserialize, Default, Debug, SettersAll, GettersAll, Clone)]
pub struct JobSkillTree {
    name: String,
    tree: Vec<SkillInTree>,
    parent_skills: HashMap<String, Vec<SkillInTree>>,
}

impl Config {
    pub fn load(root: &str) -> Result<Config, String> {
        let path = Path::new(root).join(Path::new("config.json"));
        if !path.exists() {
            return Err(format!(
                "config.json file does not exists at {}",
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        let mut config: Config = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        match env::var("DATABASE_PASSWORD") {
            Ok(password) => config.database.set_password(Some(password)),
            Err(_) => {
                return Err("DATABASE_PASSWORD env is missing. please provide this env".to_string());
            }
        }

        if ipv4_to_wire(&config.server.public_ip).is_none() {
            return Err(format!(
                "server.public_ip \"{}\" is not a valid IPv4 address",
                config.server.public_ip
            ));
        }

        if config.server.log_level.is_some() {
            let log_level = config.server.log_level.as_ref().unwrap();
            if !LOG_LEVELS.contains(&log_level.as_str()) {
                println!(
                    "Provided log level \"{}\" is not allowed. Valid values are {}, default to \"{}\"",
                    log_level,
                    LOG_LEVELS.join(", "),
                    DEFAULT_LOG_LEVEL
                );
                config.server.set_log_level(Some(DEFAULT_LOG_LEVEL.to_string()));
            }
        } else {
            config.server.set_log_level(Some(DEFAULT_LOG_LEVEL.to_string()));
        }
        config
            .server
            .log_level_module_override
            .insert(0, config.server.log_level.clone().unwrap());
        let file_path = "./config/status_point_reward.json";
        Self::set_config_status_point_rewards(&mut config, file_path).unwrap();
        let file_path = "./config/status_point_raising_cost.json";
        Self::set_config_status_point_raising_cost(&mut config, file_path).unwrap();
        let file_path = "./config/exp.json";
        Self::set_exp_requirements(&mut config, file_path).unwrap();
        config.game.status_effect = Self::load_status_effect_config(STATUS_EFFECT_CONFIG_PATH)?;
        config.game.move_mode = Self::load_move_mode_config(MOVE_MODE_CONFIG_PATH)?;
        config.game.mentorship = Self::load_mentorship_config(MENTORSHIP_CONFIG_PATH)?;

        Ok(config)
    }

    pub fn set_config_status_point_rewards(config: &mut Config, file_path: &str) -> Result<(), String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        config.game.status_point_rewards = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        Ok(())
    }

    pub fn set_config_status_point_raising_cost(config: &mut Config, file_path: &str) -> Result<(), String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        config.game.status_point_raising_cost = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        Ok(())
    }

    pub fn set_exp_requirements(config: &mut Config, file_path: &str) -> Result<(), String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        config.game.exp_requirements = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        Ok(())
    }

    pub fn load_status_effect_config(file_path: &str) -> Result<StatusEffectConfig, String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).display()
            ));
        }
        let content = fs::read_to_string(path).map_err(|error| format!("Can't read {file_path}: {error}"))?;
        serde_json::from_str(&content).map_err(|error| format!("Invalid JSON in {file_path}: {error}"))
    }

    pub fn load_move_mode_config(file_path: &str) -> Result<MoveModeConfig, String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).display()
            ));
        }
        let content = fs::read_to_string(path).map_err(|error| format!("Can't read {file_path}: {error}"))?;
        let config: MoveModeConfig = serde_json::from_str(&content).map_err(|error| format!("Invalid JSON in {file_path}: {error}"))?;
        let invalid = |field: &str| Err(format!("Invalid {field} in {file_path}"));
        if config.max_stamina == 0 {
            return invalid("maxStamina");
        }
        if config.regen_interval_ms == 0 {
            return invalid("regenIntervalMs");
        }
        if !(1..=100).contains(&config.recover_percent) {
            return invalid("recoverPercent");
        }
        if config.meditate_regen_percent < 100 {
            return invalid("meditateRegenPercent");
        }
        Ok(config)
    }

    pub fn load_mentorship_config(file_path: &str) -> Result<MentorshipConfig, String> {
        let path = Path::new(file_path);
        if !path.exists() {
            return Err(format!(
                "{} file does not exists at {}",
                file_path,
                env::current_dir().unwrap().join(path).display()
            ));
        }
        let content = fs::read_to_string(path).map_err(|error| format!("Can't read {file_path}: {error}"))?;
        let config: MentorshipConfig = serde_json::from_str(&content).map_err(|error| format!("Invalid JSON in {file_path}: {error}"))?;
        let invalid = |field: &str| Err(format!("Invalid {field} in {file_path}"));
        if config.max_disciples == 0 {
            return invalid("maxDisciples");
        }
        if config.invite_range_cells == 0 {
            return invalid("inviteRangeCells");
        }
        if config.invite_timeout_ms < 1000 {
            return invalid("inviteTimeoutMs");
        }
        if config.transfer_range_cells == 0 {
            return invalid("transferRangeCells");
        }
        if config.transfer_interval_ms < 1000 {
            return invalid("transferIntervalMs");
        }
        if config.disciple_exp_permyriad > 10_000 {
            return invalid("discipleExpPermyriad");
        }
        if config.mentor_exp_permyriad > 10_000 {
            return invalid("mentorExpPermyriad");
        }
        if config.disciple_daily_ticks == 0 {
            return invalid("discipleDailyTicks");
        }
        if config.mentor_daily_ticks == 0 {
            return invalid("mentorDailyTicks");
        }
        if !(-720..=840).contains(&config.day_utc_offset_minutes) {
            return invalid("dayUtcOffsetMinutes");
        }
        Ok(config)
    }

    pub fn load_jobs_config(root: &str) -> Result<Vec<JobConfig>, String> {
        let path = Path::new(root).join("config/job.json");
        if !path.exists() {
            return Err(format!(
                "config/job.json file does not exists at {}",
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        let internal_configs: InternalJobsConfig = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();

        let mut job_configs: Vec<JobConfig> = vec![];
        let default_values = internal_configs.jobs.get("default").expect("Expect jobs.default config");
        for (name, config) in internal_configs.jobs.iter() {
            if name == "default" {
                continue;
            }
            let mut base_aspd = Self::resolve_inherited_config(
                name,
                config,
                &internal_configs,
                "base_aspd",
                |_conf| None,
                |conf| conf.base_aspd.clone(),
            )
            .unwrap_or_default();
            default_values
                .base_aspd
                .as_ref()
                .expect("Expect jobs.default to have base_aspd")
                .iter()
                .for_each(|(weapon, value)| {
                    base_aspd.entry(weapon.to_string()).or_insert(*value);
                });
            let job = JobName::from_value(config.id.unwrap_or_else(|| panic!("Expect job {name} to have id but found none")) as usize);
            let job_level = if job.is_novice() {
                internal_configs.level.get("novice").expect("Expect level.novice config").clone()
            } else if job.is_first_class() && job.is_rebirth() {
                internal_configs
                    .level
                    .get("firstClassHigh")
                    .expect("Expect level.novice config")
                    .clone()
            } else if job.is_second_class() && job.is_rebirth() {
                internal_configs
                    .level
                    .get("secondClassHigh")
                    .expect("Expect level.novice config")
                    .clone()
            } else if job.is_first_class() && !job.is_rebirth() {
                internal_configs
                    .level
                    .get("firstClass")
                    .expect("Expect level.novice config")
                    .clone()
            } else if job.is_second_class() && !job.is_rebirth() {
                internal_configs
                    .level
                    .get("secondClass")
                    .expect("Expect level.novice config")
                    .clone()
            } else if job.is_taekwon() {
                internal_configs.level.get("taekwon").expect("Expect level.novice config").clone()
            } else if job.is_gunslinger_ninja() {
                internal_configs
                    .level
                    .get("gunslingerNinja")
                    .expect("Expect level.novice config")
                    .clone()
            } else if job.is_supernovice() {
                internal_configs
                    .level
                    .get("superNovice")
                    .expect("Expect level.novice config")
                    .clone()
            } else {
                panic!("Can't find job level configuration for job {}::{}", name, job.value());
            };
            job_configs.push(JobConfig {
                id: job.value() as u32,
                name: name.clone(),
                job_level,
                base_weight: Self::resolve_inherited_config(
                    name,
                    config,
                    &internal_configs,
                    "base_weight",
                    |_conf| None,
                    |conf| conf.base_weight,
                )
                .or_else(|| Some(default_values.base_weight.expect("Expect jobs.default to have base_weight")))
                .unwrap(),
                base_hp: Self::resolve_inherited_config(
                    name,
                    config,
                    &internal_configs,
                    "inherit_hp",
                    |conf| conf.inherit_hp.as_ref(),
                    |conf| conf.base_hp.clone(),
                )
                .unwrap_or_else(|| panic!("job config for class {name}: expected to find property base_hp")),
                base_sp: Self::resolve_inherited_config(
                    name,
                    config,
                    &internal_configs,
                    "inherit_sp",
                    |conf| conf.inherit_sp.as_ref(),
                    |conf| conf.base_sp.clone(),
                )
                .unwrap_or_else(|| panic!("job config for class {name}: expected to find property base_sp")),
                bonus_stats: Self::resolve_inherited_config(
                    name,
                    config,
                    &internal_configs,
                    "bonus_stats",
                    |_conf| None,
                    |conf| conf.bonus_stats.clone(),
                )
                .unwrap_or_else(|| panic!("job config for class {name}: expected to find property bonus_stats")),
                base_aspd,
            });
        }
        Ok(job_configs)
    }

    pub fn load_jobs_skill_tree(root: &str) -> Result<Vec<JobSkillTree>, String> {
        let path = Path::new(root).join("config/skill_tree.json");
        if !path.exists() {
            return Err(format!(
                "config/job.json file does not exists at {}",
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        let internal_jobs_skill_tree_config: InternalJobsSkillTreeConfig =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        let mut jobs_skill_tree: Vec<JobSkillTree> = vec![];
        for (name, config) in internal_jobs_skill_tree_config.jobs_tree.iter() {
            jobs_skill_tree.push(JobSkillTree {
                name: name.to_string(),
                tree: config.tree.as_ref().unwrap_or(&vec![]).clone(),
                parent_skills: Default::default(),
            });
        }
        for (name, config) in internal_jobs_skill_tree_config.jobs_tree.iter() {
            if let Some(inherit) = &config.inherit {
                let parent_trees = jobs_skill_tree
                    .iter()
                    .filter(|job_tree| inherit.contains(&job_tree.name))
                    .cloned()
                    .collect::<Vec<JobSkillTree>>();
                let job_tree = jobs_skill_tree.iter_mut().find(|job_tree| job_tree.name.eq(name)).unwrap();
                for parent_tree in parent_trees {
                    job_tree.parent_skills.insert(parent_tree.name, parent_tree.tree);
                }
            }
        }
        Ok(jobs_skill_tree)
    }

    pub fn load_skills_config(root: &str) -> Result<HashMap<u32, SkillConfig>, String> {
        let path = Path::new(root).join("config/skill.json");
        if !path.exists() {
            return Err(format!(
                "config/skill.json file does not exists at {}",
                env::current_dir().unwrap().join(path).to_str().unwrap()
            ));
        }
        let json = fs::read_to_string(&path).map_err(|error| format!("Can't read {}: {error}", path.display()))?;
        let internal_configs: SkillsConfig = serde_json::from_str(&json).map_err(|error| format!("Invalid {}: {error}", path.display()))?;
        Ok(internal_configs.skills)
    }

    fn resolve_inherited_config<T, F1, F2>(
        name: &String,
        current_config: &InternalJobConfig,
        configs: &InternalJobsConfig,
        inherit_name: &str,
        inherited_property_fn: F1,
        defined_property_fn: F2,
    ) -> Option<T>
    where
        F1: Fn(&InternalJobConfig) -> Option<&String>,
        F2: Fn(&InternalJobConfig) -> Option<T>,
    {
        if defined_property_fn(current_config).is_some() {
            return defined_property_fn(current_config);
        }
        if let Some(inherit) = current_config.inherit.as_ref() {
            let inherited_config = configs
                .jobs
                .get(inherit)
                .unwrap_or_else(|| panic!("job config for class {name}: inherit \"{inherit}\" was not found"));
            Self::resolve_inherited_config(
                name,
                inherited_config,
                configs,
                inherit_name,
                inherited_property_fn,
                defined_property_fn,
            )
        } else if let Some(inherit) = inherited_property_fn(current_config) {
            let inherited_config = configs
                .jobs
                .get(inherit)
                .unwrap_or_else(|| panic!("job config for class {name}: {inherit_name} \"{inherit}\" was not found"));
            Self::resolve_inherited_config(
                name,
                inherited_config,
                configs,
                inherit_name,
                inherited_property_fn,
                defined_property_fn,
            )
        } else {
            defined_property_fn(current_config)
        }
    }

    pub fn packetver(&self) -> u32 {
        self.server.packetver
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use models::enums::status::StatusEffect;

    use crate::configuration::{
        Config, MENTORSHIP_CONFIG_PATH, MOVE_MODE_CONFIG_PATH, STATUS_EFFECT_CONFIG_PATH, SkillConfig, SkillStatusOnHit, SkillsConfig,
    };

    #[test]
    fn test_config_boot_paths_load() {
        let from_crate = |path: &str| format!("../../{}", path.trim_start_matches("./"));
        let status_effects = Config::load_status_effect_config(&from_crate(STATUS_EFFECT_CONFIG_PATH)).unwrap();
        assert!(!status_effects.effects.is_empty());
        Config::load_move_mode_config(&from_crate(MOVE_MODE_CONFIG_PATH)).unwrap();
    }

    #[test]
    fn test_mentorship_config_loads() {
        let config = Config::load_mentorship_config(&format!("../../{}", MENTORSHIP_CONFIG_PATH.trim_start_matches("./"))).unwrap();
        assert_eq!(
            (config.mentor_min_level, config.min_level_gap, config.max_disciples),
            (50, 10, 3)
        );
        assert_eq!(
            (config.invite_range_cells, config.invite_timeout_ms, config.invite_cooldown_ms),
            (9, 30000, 3000)
        );
        assert_eq!((config.transfer_range_cells, config.transfer_interval_ms), (3, 10000));
        assert_eq!((config.disciple_exp_permyriad, config.mentor_exp_permyriad), (20, 5));
        assert_eq!((config.disciple_daily_ticks, config.mentor_daily_ticks), (180, 360));
        assert_eq!(config.day_utc_offset_minutes, 420);
    }

    #[test]
    fn test_mentorship_config_missing_file_is_err() {
        let path = "../../config/no_such_mentorship.json";
        let error = Config::load_mentorship_config(path).unwrap_err();
        assert!(error.contains(path), "{error}");
    }

    #[test]
    fn test_mentorship_config_invalid_values_are_err() {
        fs::create_dir_all("../../target").unwrap();
        let content = fs::read_to_string("../../config/mentorship.json").unwrap();
        let load_with = |field: &str, value: i64| {
            let mut json: serde_json::Value = serde_json::from_str(&content).unwrap();
            assert!(json.get(field).is_some(), "unknown field {field}");
            json[field] = value.into();
            let path = format!("../../target/mentorship_{field}_{value}.json");
            fs::write(&path, json.to_string()).unwrap();
            (Config::load_mentorship_config(&path), path)
        };
        let invalid = [
            ("maxDisciples", 0),
            ("inviteRangeCells", 0),
            ("transferRangeCells", 0),
            ("discipleDailyTicks", 0),
            ("mentorDailyTicks", 0),
            ("inviteTimeoutMs", 999),
            ("transferIntervalMs", 999),
            ("discipleExpPermyriad", 10001),
            ("mentorExpPermyriad", 10001),
            ("dayUtcOffsetMinutes", -721),
            ("dayUtcOffsetMinutes", 841),
        ];
        for (field, value) in invalid {
            let (result, path) = load_with(field, value);
            assert_eq!(result.unwrap_err(), format!("Invalid {field} in {path}"));
        }
        let boundaries = [
            ("maxDisciples", 1),
            ("inviteRangeCells", 1),
            ("transferRangeCells", 1),
            ("discipleDailyTicks", 1),
            ("mentorDailyTicks", 1),
            ("inviteTimeoutMs", 1000),
            ("transferIntervalMs", 1000),
            ("discipleExpPermyriad", 10000),
            ("mentorExpPermyriad", 10000),
            ("dayUtcOffsetMinutes", -720),
            ("dayUtcOffsetMinutes", 840),
        ];
        for (field, value) in boundaries {
            let (result, _) = load_with(field, value);
            assert!(result.is_ok(), "{field}={value}: {result:?}");
        }
    }

    #[test]
    fn test_status_effect_config_loads() {
        let config = Config::load_status_effect_config("../../config/status_effect.json").unwrap();
        let mut names: Vec<&str> = config.effects.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Burning",
                "Confuse",
                "Freeze",
                "Knockback",
                "Poisoned",
                "ResistDown",
                "Root",
                "Silence",
                "Slow",
                "StatDown",
                "Stun",
                "Weaken"
            ]
        );
        assert_eq!(config.entry("Freeze").unwrap().break_on_element.as_deref(), Some("Fire"));
        assert_eq!(config.entry("Knockback").unwrap().max_cells, Some(5));
        assert!(config.entry("Poisoned").unwrap().can_kill);
        assert_eq!(config.entry("Slow").unwrap().speed_percent, Some(-30));
        assert!(config.entry("Curse").is_none());
        assert_eq!(config.dot_tick_ms, 1000);
        assert_eq!((config.p_max, config.p_guaranteed), (75.0, 100.0));
    }

    #[test]
    fn test_rathena_status_effect_db_kept() {
        let content = fs::read_to_string("../../config/status_effect.json").unwrap();
        let value: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert!(value["rathenaDb"].as_array().is_some_and(|db| !db.is_empty()));
    }

    #[test]
    fn test_status_effect_config_missing_file_is_err() {
        let path = "../../config/no_such_status_effect.json";
        let error = Config::load_status_effect_config(path).unwrap_err();
        assert!(error.contains(path), "{error}");
    }

    #[test]
    fn test_status_effect_config_invalid_json_is_err() {
        fs::create_dir_all("../../target").unwrap();
        let path = "../../target/status_effect_invalid.json";
        fs::write(path, "{ \"pMax\": ").unwrap();
        let error = Config::load_status_effect_config(path).unwrap_err();
        assert!(error.contains(path), "{error}");
    }

    #[test]
    fn test_move_mode_config_loads() {
        let config = Config::load_move_mode_config("../../config/move_mode.json").unwrap();
        assert_eq!(config.max_stamina, 100);
        assert_eq!((config.drain_per_cell, config.drain_per_cell_mounted), (1, 1));
        assert_eq!((config.regen_per_interval, config.regen_interval_ms), (5, 1000));
        assert_eq!(config.recover_percent, 10);
        assert_eq!(config.meditate_regen_percent, 300);
        assert_eq!((config.walk_speed_percent, config.mount_speed_percent), (-50, 30));
        assert!(config.mount_required_item_ids.is_empty());
        assert!(config.mount_forbidden_maps.is_empty());
    }

    #[test]
    fn test_move_mode_config_missing_file_is_err() {
        let path = "../../config/no_such_move_mode.json";
        let error = Config::load_move_mode_config(path).unwrap_err();
        assert!(error.contains(path), "{error}");
    }

    #[test]
    fn test_move_mode_config_invalid_values_are_err() {
        fs::create_dir_all("../../target").unwrap();
        let load_with = |name: &str, max_stamina: u16, regen_interval_ms: u32, recover_percent: u16, meditate_regen_percent: u16| {
            let path = format!("../../target/move_mode_{name}.json");
            let json = format!(
                r#"{{"maxStamina":{max_stamina},"drainPerCell":1,"drainPerCellMounted":1,"regenPerInterval":5,
                "regenIntervalMs":{regen_interval_ms},"recoverPercent":{recover_percent},"walkSpeedPercent":-50,
                "mountSpeedPercent":30,"mountRequiredItemIds":[],"mountForbiddenMaps":[],"meditateRegenPercent":{meditate_regen_percent}}}"#
            );
            fs::write(&path, json).unwrap();
            Config::load_move_mode_config(&path)
        };
        let load = |name: &str, max_stamina, regen_interval_ms, recover_percent| {
            load_with(name, max_stamina, regen_interval_ms, recover_percent, 300)
        };
        assert!(load_with("meditate_floor", 100, 1000, 10, 100).is_ok());
        let error = load_with("low_meditate", 100, 1000, 10, 99).unwrap_err();
        assert!(error.contains("meditateRegenPercent"), "{error}");
        assert!(load("valid_low", 1, 1, 1).is_ok());
        assert!(load("valid_high", 100, 1000, 100).is_ok());
        for (name, max_stamina, interval, percent, field) in [
            ("zero_max", 0, 1000, 10, "maxStamina"),
            ("zero_interval", 100, 0, 10, "regenIntervalMs"),
            ("zero_percent", 100, 1000, 0, "recoverPercent"),
            ("high_percent", 100, 1000, 101, "recoverPercent"),
        ] {
            let error = load(name, max_stamina, interval, percent).unwrap_err();
            assert!(error.contains(field), "{name}: {error}");
        }
    }

    #[test]
    fn test_deserialize_skill_config() {
        let json = fs::read_to_string("../../config/skill.json").unwrap();
        let mut config_deserializer = serde_json::Deserializer::from_str(&json);
        let result: Result<SkillsConfig, _> = serde_path_to_error::deserialize(&mut config_deserializer);
        match result {
            Err(err) => {
                let path = err.path().to_string();
                println!("Path in error {}", path);
                panic!("{}", err);
            }
            Ok(internal_configs) => {
                let skill = internal_configs.skills.get(&29).unwrap();
                assert!(!skill.bonus_to_target.is_empty());
            }
        }
    }

    #[test]
    fn test_status_effect_skill_status_on_hit_loads() {
        let skills = Config::load_skills_config("../..").unwrap();
        let skill = |name: &str| skills.values().find(|skill| skill.name == name).unwrap();
        let on_hit = |level, effect, rate, magnitude| SkillStatusOnHit {
            level,
            effect,
            rate,
            duration: None,
            magnitude,
            magnitude2: 0,
            guaranteed: false,
            element: None,
            stat: None,
        };
        let frost_diver = skill("MG_FROSTDIVER");
        assert_eq!(frost_diver.status_on_hit.len(), 10);
        assert_eq!(
            frost_diver.status_on_hit_for_level(3),
            vec![&on_hit(3, StatusEffect::Freeze, 44.0, 0)]
        );
        let envenom = skill("TF_POISON");
        assert_eq!(
            envenom.status_on_hit_for_level(10),
            vec![&on_hit(10, StatusEffect::Poisoned, 50.0, 50)]
        );
        for level in 1..=10 {
            let rate = |base, step| (base + step * level) as f32;
            assert_eq!(frost_diver.status_on_hit_for_level(level)[0].rate, rate(35, 3));
            assert_eq!(envenom.status_on_hit_for_level(level)[0].rate, rate(10, 4));
            assert_eq!(envenom.status_on_hit_for_level(level)[0].magnitude, 5 * level as i32);
        }
        assert!(skill("MG_FIREBOLT").status_on_hit_for_level(1).is_empty());

        let json = r#"{"id": 1, "name": "X", "description": "x", "maxLevel": 2, "statusOnHit": [
            {"effect": "Stun"},
            {"level": 2, "effect": "Slow", "rate": 14.5, "duration": 6000, "magnitude": -5, "magnitude2": -7, "guaranteed": true}
        ]}"#;
        let custom: SkillConfig = serde_json::from_str(json).unwrap();
        let every_level = on_hit(0, StatusEffect::Stun, 0.0, 0);
        let second = SkillStatusOnHit {
            level: 2,
            effect: StatusEffect::Slow,
            rate: 14.5,
            duration: Some(6000),
            magnitude: -5,
            magnitude2: -7,
            guaranteed: true,
            element: None,
            stat: None,
        };
        assert_eq!(custom.status_on_hit_for_level(1), vec![&every_level]);
        assert_eq!(custom.status_on_hit_for_level(2), vec![&every_level, &second]);
    }

    #[test]
    fn skill_config_debuff_entries_load() {
        let skills = Config::load_skills_config("../..").unwrap();
        let entries = |name: &str| {
            let skill = skills.values().find(|skill| skill.name == name).unwrap();
            skill.status_on_hit_for_level(10).into_iter().cloned().collect::<Vec<_>>()
        };
        let debuff = |effect, rate, magnitude, magnitude2, element: Option<&str>, stat: Option<&str>| SkillStatusOnHit {
            level: 0,
            effect,
            rate,
            duration: None,
            magnitude,
            magnitude2,
            guaranteed: false,
            element: element.map(str::to_string),
            stat: stat.map(str::to_string),
        };
        assert_eq!(
            entries("MG_COLDBOLT"),
            vec![debuff(StatusEffect::ResistDown, 20.0, 10, 5, Some("Water"), None)]
        );
        assert_eq!(
            entries("SM_BASH"),
            vec![debuff(StatusEffect::StatDown, 15.0, 10, 0, None, Some("Def"))]
        );
    }

    #[test]
    fn test_status_effect_skill_unknown_effect_is_err() {
        let root = "../../target/status_on_hit_unknown";
        fs::create_dir_all(format!("{root}/config")).unwrap();
        let json = r#"{"skills": [{"id": 1, "name": "X", "description": "x", "maxLevel": 1,
            "statusOnHit": [{"effect": "Banana"}]}]}"#;
        fs::write(format!("{root}/config/skill.json"), json).unwrap();
        let error = Config::load_skills_config(root).unwrap_err();
        assert!(error.contains("Banana"), "{error}");
    }
}
