use std::fmt::Debug;

use enum_macro::{WithEq, WithStackable};

use crate::enums::element::Element;
use crate::enums::mob::{MobClass, MobGroup, MobRace};
use crate::enums::size::Size;
use crate::enums::status::StatusEffect;
use crate::enums::weapon::WeaponType;
use crate::enums::{EnumStackable, EnumWithNumberValue};
use crate::status::StatusSnapshot;

#[derive(Debug, Clone, Copy, WithEq, WithStackable)]
pub enum BonusType {
    Str(i8),
    Agi(i8),
    Vit(i8),
    Int(i8),
    Dex(i8),
    Luk(i8),
    AllStats(i8),
    Hit(i16),
    HitPercentage(i8),
    AccuracyPercentage(i8),
    Flee(i16),
    Crit(f32),
    PerfectDodge(i8),
    Aspd(i8),
    AspdPercentage(f32),
    Maxhp(i32),
    Maxsp(i32),
    MaxhpPercentage(i8),
    MaxspPercentage(i8),
    Atk(i16),
    AtkBaneAgainstRace(MobRace, i16),
    Def(i16),
    VitDefPercentage(i16),
    DefPercentage(i8),
    Mdef(i16),
    Matk(i16),
    MatkBasedOnStaffPercentage(i8),
    MatkPercentage(i8),
    AtkPercentage(i16),
    PerfectHitPercentage(i8),
    ElementWeapon(Element),
    ElementDefense(Element),
    CriticalDamagePercentage(i8),
    CastTimePercentage(i8),
    CastTimeWhenUsingSkillIdPercentage(u32, i8),
    AfterCastDelayPercentage(i8),
    NaturalHpRecoveryPercentage(i8),
    NaturalSpRecoveryPercentage(i8),
    HpRecoveryMaxSpPercentage(f32),
    SpRecoveryMaxSpPercentage(f32),
    HpRegenFromItemPercentage(i16),
    SpRegenFromItemPercentage(i16),
    HpRegenFromItemIdPercentage(u32, i8),
    HpRegenFromHerbPercentage(i8),
    HpRegenFromFruitPercentage(i8),
    HpRegenFromMeatPercentage(i8),
    HpRegenFromCandyPercentage(i8),
    HpRegenFromJuicePercentage(i8),
    HpRegenFromFishPercentage(i8),
    HpRegenFromFoodPercentage(i8),
    HpRegenFromPotionPercentage(i8),
    GainHpWhenKillingEnemy(i8),
    GainHpWhenKillingEnemyWithMagicAttack(i8),
    GainSpWhenKillingEnemyWithMagicAttack(i8),
    HpRegenFromSkillPercentage(i8),
    DisableHpRegen,
    DisableSpRegen,
    GainSpWhenHittingEnemy(i8),
    GainSpWhenKillingEnemy(i8),
    SpConsumption(i8),
    NormalAttackPercentage(i8),
    NullifyAttackChancePercentage(u8),

    PhysicalDamageAgainstSizePercentage(Size, i8),
    MagicalDamageAgainstSizePercentage(Size, i8),
    PhysicalDamageAgainstRacePercentage(MobRace, i8),
    MagicalDamageAgainstRacePercentage(MobRace, i8),
    PhysicalDamageAgainstElementPercentage(Element, i8),
    DamageAgainstMobGroupPercentage(MobGroup, i8),
    CriticalAgainstRacePercentage(MobRace, i8),
    ChanceToInflictStatusComaOnAttackOnClassPercentage(MobClass, f32),
    ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace, f32),
    PhysicalDamageAgainstClassPercentage(MobClass, i8),
    ResistanceDamageFromClassPercentage(MobClass, i8),
    ResistanceDamageFromElementPercentage(Element, i8),
    ResistanceDamageFromRacePercentage(MobRace, i8),
    ResistanceDamageFromSizePercentage(Size, i8),
    IgnoreDefClass(MobClass),
    IgnoreDefRace(MobRace),
    IgnoreDefRacePercentage(MobRace, i8),
    IgnoreMDefRacePercentage(MobRace, i8),
    IgnoreMDefClassPercentage(MobClass, i8),
    PhysicalDamageAgainstMobIdPercentage(u32, i8),
    DamageUsingElementPercentage(Element, i8),
    MasteryDamageUsingWeaponType(WeaponType, i16),

    // Only when attacking with ranged weapon
    IncreaseDamageAgainstClassBaseOnDef(MobClass),

    ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect, f32),
    ChanceToInflictStatusToPartyOnAttackPercentage(StatusEffect, f32),
    ChanceToInflictStatusOnAttackPercentage(StatusEffect, f32),
    ResistanceToStatusPercentage(StatusEffect, f32),

    GainExpWhenKillingRacePercentage(MobRace, i8),
    SpDrainWhenAttackingRace(MobRace, u16),
    SpDrainWhenKillingRace(MobRace, u16),

    BreakArmorPercentage(f32),
    BreakWeaponPercentage(i8),
    BreakSelfWeaponPercentage(f32),
    ClassChangePercentageOnHit(i8),
    LongRangeCriticalChance(i8),

    SkillDelayIncDecPercentage(i8),
    DoubleAttackChancePercentage(i8),
    HealSkillPercentage(i8),
    HealSkillIdPercentage(u32, i8),
    ResistanceRangeAttackPercentage(i8),
    DamageRangedAtkPercentage(i8),
    ResistanceMagicAttackPercentage(i8),
    MagicAttackReflectChancePercentage(i8),
    PhysicalAttackReflectChancePercentage(i8),
    PhysicalAttackBlockChancePercentage(i8),
    SplashRadius(i8),
    SpeedPercentage(i16),
    VisionDistance(i8),
    EnableFullHpSpRecoverOnResurrect,
    EnableSeeHidden,
    EnableNoCancelCast,
    EnableNoGemstoneRequired,
    EnableIgnoreSizeModifier,
    EnableNoKnockback,
    EnableNoWalkDelay,
    UnbreakableArmor,
    UnbreakableShoulder,
    UnbreakableHelm,
    UnbreakableShield,
    UnbreakableShoes,
    UnbreakableWeapon,
    ResistancePhysicalAttackFromMobIdPercentage(u32, i8),
    DropChanceItemIdPercentage(u32, i8),
    DropChanceJewelPercentage(i8),
    DropChanceOrePercentage(i8),
    DropChanceRecoveryPercentage(i8),
    DropChanceFoodPercentage(i8),
    KnockbackWhenUsingSkillId(u32, i8),
    // zeny, chance
    GainZenyWhenKillingMonster(u16, i8),
    // hp percentage, chance
    HpDrainWhenAttackingPercentage(i8, i8),
    // sp percentage, chance
    SpDrainWhenAttackingPercentage(i8, i8),
    SpDrainPerHit(i8),
    // percentage, chance
    SpBurnOnTargetWhenAttackingPercentage(i8, u16),
    //amount, every ms
    HpLossEveryMs(u16, u16),
    //amount, every ms
    HpRegenEveryMs(u16, u16),
    //amount, every ms
    SpLossEveryMs(u16, u16),
    //amount, every ms
    SpRegenEveryMs(u16, u16),
    SkillIdDamagePercentage(u32, i8),
    EnableSkillId(u32, u8),
    // Difference between SkillIdSuccessPercentage and AutospellSkillIdChancePercentage:
    // SkillIdSuccessPercentage apply for offensive(or Self) skill, determining the success of skill itself
    // AutospellSkillIdChancePercentage apply for passive skills which can trigger skill
    SkillIdSuccessPercentage(u32, f32),
    AutospellSkillIdChancePercentage(u32, f32),
    DoubleCastSkillIdChancePercentage(u32, i8),
}

impl Eq for BonusType {}
impl BonusType {
    pub fn add_bonus_to_status(&self, status_snapshot: &mut StatusSnapshot) {
        match self {
            BonusType::Str(str) => status_snapshot.set_bonus_str(status_snapshot.bonus_str() + *str as i16),
            BonusType::Agi(agi) => status_snapshot.set_bonus_agi(status_snapshot.bonus_agi() + *agi as i16),
            BonusType::Vit(vit) => status_snapshot.set_bonus_vit(status_snapshot.bonus_vit() + *vit as i16),
            BonusType::Int(int) => status_snapshot.set_bonus_int(status_snapshot.bonus_int() + *int as i16),
            BonusType::Dex(dex) => status_snapshot.set_bonus_dex(status_snapshot.bonus_dex() + *dex as i16),
            BonusType::Luk(luk) => status_snapshot.set_bonus_luk(status_snapshot.bonus_luk() + *luk as i16),
            BonusType::AllStats(all) => {
                status_snapshot.set_bonus_str(status_snapshot.bonus_str() + *all as i16);
                status_snapshot.set_bonus_agi(status_snapshot.bonus_agi() + *all as i16);
                status_snapshot.set_bonus_vit(status_snapshot.bonus_vit() + *all as i16);
                status_snapshot.set_bonus_int(status_snapshot.bonus_int() + *all as i16);
                status_snapshot.set_bonus_dex(status_snapshot.bonus_dex() + *all as i16);
                status_snapshot.set_bonus_luk(status_snapshot.bonus_luk() + *all as i16);
            }
            BonusType::Hit(hit) => status_snapshot.set_hit(status_snapshot.hit() + { *hit }),
            BonusType::Flee(flee) => status_snapshot.set_flee(status_snapshot.flee() + { *flee }),
            BonusType::Crit(crit) => status_snapshot.set_crit(status_snapshot.crit() + { *crit }),
            BonusType::Aspd(aspd) => status_snapshot.set_aspd(status_snapshot.aspd() + *aspd as f32),
            // applied in StatusService::to_snapshot, once max hp/sp are known
            BonusType::Maxhp(_) | BonusType::Maxsp(_) => {}
            BonusType::MatkPercentage(matk_percentage) => {
                status_snapshot.set_matk_item_modifier(status_snapshot.matk_item_modifier() + (*matk_percentage as f32 / 100.0))
            }
            BonusType::Atk(atk) => status_snapshot.set_bonus_atk(status_snapshot.bonus_atk() + *atk as u16),
            BonusType::Def(def) => status_snapshot.set_def(status_snapshot.def() + { *def }),
            BonusType::Mdef(mdef) => status_snapshot.set_mdef(status_snapshot.mdef() + { *mdef }),
            BonusType::Matk(matk) => {
                status_snapshot.set_matk_min(status_snapshot.matk_min() + *matk as u16);
                status_snapshot.set_matk_max(status_snapshot.matk_max() + *matk as u16);
            }
            BonusType::ElementDefense(element) => status_snapshot.set_element(*element),
            BonusType::SpeedPercentage(speed_percentage) => {
                let speed = (status_snapshot.base_speed() as f32 * (*speed_percentage as f32 / 100.0)).ceil() as u16;
                if status_snapshot.speed() > speed {
                    status_snapshot.set_speed(status_snapshot.speed() - speed)
                }
            }
            _ => { /* TODO */ }
        }
    }

    pub fn add_percentage_bonus_to_status(&self, status_snapshot: &mut StatusSnapshot) {
        match self {
            BonusType::HitPercentage(value) => {
                status_snapshot.set_hit((status_snapshot.hit() as f32 * (1.0 + *value as f32 / 100.0)).floor() as i16);
            }
            BonusType::AspdPercentage(value) => {
                status_snapshot.set_aspd(status_snapshot.aspd() + ((200.0 - status_snapshot.aspd()) * ({ *value } / 100.0)));
            }
            BonusType::MaxhpPercentage(value) => {
                status_snapshot.set_max_hp((status_snapshot.max_hp() as f32 * (1.0 + *value as f32 / 100.0)).floor() as u32);
            }
            BonusType::MaxspPercentage(value) => {
                status_snapshot.set_max_sp((status_snapshot.max_sp() as f32 * (1.0 + *value as f32 / 100.0)).floor() as u32);
            }
            BonusType::VitDefPercentage(_) => {}
            BonusType::DefPercentage(value) => {
                status_snapshot.set_def((status_snapshot.def() as f32 * (1.0 + *value as f32 / 100.0)).floor() as i16);
            }
            BonusType::MatkBasedOnStaffPercentage(_) => {}
            BonusType::AtkPercentage(value) => {
                status_snapshot.set_bonus_atk((status_snapshot.bonus_atk() as f32 * (1.0 + *value as f32 / 100.0)).floor() as u16);
            }
            BonusType::PerfectHitPercentage(_) => {}
            BonusType::CriticalDamagePercentage(value) => {
                status_snapshot.set_bonus_atk((status_snapshot.bonus_atk() as f32 * (1.0 + *value as f32 / 100.0)).floor() as u16);
            }
            BonusType::CastTimePercentage(value) => status_snapshot.set_cast_time(status_snapshot.cast_time() + *value as f32 / 100.0),
            BonusType::CastTimeWhenUsingSkillIdPercentage(..) => {}
            BonusType::AfterCastDelayPercentage(_) => {}
            BonusType::NaturalHpRecoveryPercentage(_) => {}
            BonusType::NaturalSpRecoveryPercentage(_) => {}
            BonusType::SpRecoveryMaxSpPercentage(_) => {}
            BonusType::HpRecoveryMaxSpPercentage(_) => {}
            _ => {}
        };
    }

    fn id(&self) -> usize {
        match self {
            BonusType::Str(_) => 1usize,
            BonusType::Agi(_) => 2usize,
            BonusType::Vit(_) => 3usize,
            BonusType::Int(_) => 4usize,
            BonusType::Dex(_) => 5usize,
            BonusType::Luk(_) => 6usize,
            BonusType::AllStats(_) => 7usize,
            BonusType::Hit(_) => 8usize,
            BonusType::HitPercentage(_) => 9usize,
            BonusType::AccuracyPercentage(_) => 10usize,
            BonusType::Flee(_) => 11usize,
            BonusType::Crit(_) => 12usize,
            BonusType::PerfectDodge(_) => 13usize,
            BonusType::Aspd(_) => 14usize,
            BonusType::AspdPercentage(_) => 15usize,
            BonusType::Maxhp(_) => 16usize,
            BonusType::Maxsp(_) => 17usize,
            BonusType::MaxhpPercentage(_) => 18usize,
            BonusType::MaxspPercentage(_) => 19usize,
            BonusType::Atk(_) => 20usize,
            BonusType::AtkBaneAgainstRace(..) => 21usize,
            BonusType::Def(_) => 22usize,
            BonusType::VitDefPercentage(_) => 23usize,
            BonusType::DefPercentage(_) => 24usize,
            BonusType::Mdef(_) => 25usize,
            BonusType::Matk(_) => 26usize,
            BonusType::MatkBasedOnStaffPercentage(_) => 27usize,
            BonusType::MatkPercentage(_) => 28usize,
            BonusType::AtkPercentage(_) => 29usize,
            BonusType::PerfectHitPercentage(_) => 30usize,
            BonusType::ElementWeapon(_) => 31usize,
            BonusType::ElementDefense(_) => 32usize,
            BonusType::CriticalDamagePercentage(_) => 33usize,
            BonusType::CastTimePercentage(_) => 34usize,
            BonusType::CastTimeWhenUsingSkillIdPercentage(..) => 35usize,
            BonusType::AfterCastDelayPercentage(_) => 36usize,
            BonusType::NaturalHpRecoveryPercentage(_) => 37usize,
            BonusType::NaturalSpRecoveryPercentage(_) => 38usize,
            BonusType::HpRecoveryMaxSpPercentage(_) => 39usize,
            BonusType::SpRecoveryMaxSpPercentage(_) => 40usize,
            BonusType::HpRegenFromItemPercentage(_) => 41usize,
            BonusType::SpRegenFromItemPercentage(_) => 42usize,
            BonusType::HpRegenFromItemIdPercentage(..) => 43usize,
            BonusType::HpRegenFromHerbPercentage(_) => 44usize,
            BonusType::HpRegenFromFruitPercentage(_) => 45usize,
            BonusType::HpRegenFromMeatPercentage(_) => 46usize,
            BonusType::HpRegenFromCandyPercentage(_) => 47usize,
            BonusType::HpRegenFromJuicePercentage(_) => 48usize,
            BonusType::HpRegenFromFishPercentage(_) => 49usize,
            BonusType::HpRegenFromFoodPercentage(_) => 50usize,
            BonusType::HpRegenFromPotionPercentage(_) => 51usize,
            BonusType::GainHpWhenKillingEnemy(_) => 52usize,
            BonusType::GainHpWhenKillingEnemyWithMagicAttack(_) => 53usize,
            BonusType::GainSpWhenKillingEnemyWithMagicAttack(_) => 54usize,
            BonusType::HpRegenFromSkillPercentage(_) => 55usize,
            BonusType::DisableHpRegen => 56usize,
            BonusType::DisableSpRegen => 57usize,
            BonusType::GainSpWhenHittingEnemy(_) => 58usize,
            BonusType::GainSpWhenKillingEnemy(_) => 59usize,
            BonusType::SpConsumption(_) => 60usize,
            BonusType::NormalAttackPercentage(_) => 61usize,
            BonusType::NullifyAttackChancePercentage(_) => 62usize,
            BonusType::PhysicalDamageAgainstSizePercentage(..) => 63usize,
            BonusType::MagicalDamageAgainstSizePercentage(..) => 64usize,
            BonusType::PhysicalDamageAgainstRacePercentage(..) => 65usize,
            BonusType::MagicalDamageAgainstRacePercentage(..) => 66usize,
            BonusType::PhysicalDamageAgainstElementPercentage(..) => 67usize,
            BonusType::DamageAgainstMobGroupPercentage(..) => 68usize,
            BonusType::CriticalAgainstRacePercentage(..) => 69usize,
            BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(..) => 70usize,
            BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(..) => 71usize,
            BonusType::PhysicalDamageAgainstClassPercentage(..) => 72usize,
            BonusType::ResistanceDamageFromClassPercentage(..) => 73usize,
            BonusType::ResistanceDamageFromElementPercentage(..) => 74usize,
            BonusType::ResistanceDamageFromRacePercentage(..) => 75usize,
            BonusType::ResistanceDamageFromSizePercentage(..) => 76usize,
            BonusType::IgnoreDefClass(_) => 77usize,
            BonusType::IgnoreDefRace(_) => 78usize,
            BonusType::IgnoreDefRacePercentage(..) => 79usize,
            BonusType::IgnoreMDefRacePercentage(..) => 80usize,
            BonusType::IgnoreMDefClassPercentage(..) => 81usize,
            BonusType::PhysicalDamageAgainstMobIdPercentage(..) => 82usize,
            BonusType::DamageUsingElementPercentage(..) => 83usize,
            BonusType::MasteryDamageUsingWeaponType(..) => 84usize,
            BonusType::IncreaseDamageAgainstClassBaseOnDef(_) => 85usize,
            BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(..) => 86usize,
            BonusType::ChanceToInflictStatusToPartyOnAttackPercentage(..) => 87usize,
            BonusType::ChanceToInflictStatusOnAttackPercentage(..) => 88usize,
            BonusType::ResistanceToStatusPercentage(..) => 89usize,
            BonusType::GainExpWhenKillingRacePercentage(..) => 90usize,
            BonusType::SpDrainWhenAttackingRace(..) => 91usize,
            BonusType::SpDrainWhenKillingRace(..) => 92usize,
            BonusType::BreakArmorPercentage(_) => 93usize,
            BonusType::BreakWeaponPercentage(_) => 94usize,
            BonusType::BreakSelfWeaponPercentage(_) => 95usize,
            BonusType::ClassChangePercentageOnHit(_) => 96usize,
            BonusType::LongRangeCriticalChance(_) => 97usize,
            BonusType::SkillDelayIncDecPercentage(_) => 98usize,
            BonusType::DoubleAttackChancePercentage(_) => 99usize,
            BonusType::HealSkillPercentage(_) => 100usize,
            BonusType::HealSkillIdPercentage(..) => 101usize,
            BonusType::ResistanceRangeAttackPercentage(_) => 102usize,
            BonusType::DamageRangedAtkPercentage(_) => 103usize,
            BonusType::ResistanceMagicAttackPercentage(_) => 104usize,
            BonusType::MagicAttackReflectChancePercentage(_) => 105usize,
            BonusType::PhysicalAttackReflectChancePercentage(_) => 106usize,
            BonusType::PhysicalAttackBlockChancePercentage(_) => 107usize,
            BonusType::SplashRadius(_) => 108usize,
            BonusType::SpeedPercentage(_) => 109usize,
            BonusType::VisionDistance(_) => 110usize,
            BonusType::EnableFullHpSpRecoverOnResurrect => 111usize,
            BonusType::EnableSeeHidden => 112usize,
            BonusType::EnableNoCancelCast => 113usize,
            BonusType::EnableNoGemstoneRequired => 114usize,
            BonusType::EnableIgnoreSizeModifier => 115usize,
            BonusType::EnableNoKnockback => 116usize,
            BonusType::EnableNoWalkDelay => 117usize,
            BonusType::UnbreakableArmor => 118usize,
            BonusType::UnbreakableShoulder => 119usize,
            BonusType::UnbreakableHelm => 120usize,
            BonusType::UnbreakableShield => 121usize,
            BonusType::UnbreakableShoes => 122usize,
            BonusType::UnbreakableWeapon => 123usize,
            BonusType::ResistancePhysicalAttackFromMobIdPercentage(..) => 124usize,
            BonusType::DropChanceItemIdPercentage(..) => 125usize,
            BonusType::DropChanceJewelPercentage(_) => 126usize,
            BonusType::DropChanceOrePercentage(_) => 127usize,
            BonusType::DropChanceRecoveryPercentage(_) => 128usize,
            BonusType::DropChanceFoodPercentage(_) => 129usize,
            BonusType::KnockbackWhenUsingSkillId(..) => 130usize,
            BonusType::GainZenyWhenKillingMonster(..) => 131usize,
            BonusType::HpDrainWhenAttackingPercentage(..) => 132usize,
            BonusType::SpDrainWhenAttackingPercentage(..) => 133usize,
            BonusType::SpDrainPerHit(_) => 134usize,
            BonusType::SpBurnOnTargetWhenAttackingPercentage(..) => 135usize,
            BonusType::HpLossEveryMs(..) => 136usize,
            BonusType::HpRegenEveryMs(..) => 137usize,
            BonusType::SpLossEveryMs(..) => 138usize,
            BonusType::SpRegenEveryMs(..) => 139usize,
            BonusType::SkillIdDamagePercentage(..) => 140usize,
            BonusType::EnableSkillId(..) => 141usize,
            BonusType::SkillIdSuccessPercentage(..) => 142usize,
            BonusType::AutospellSkillIdChancePercentage(..) => 143usize,
            BonusType::DoubleCastSkillIdChancePercentage(..) => 144usize,
            _ => {
                panic!("Value can\'t be found for enum {:?}", self);
            }
        }
    }

    pub fn serialize_to_sc_data(&self) -> (i32, i32, i32) {
        match self {
            BonusType::Str(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Agi(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Vit(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Int(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Dex(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Luk(val) => (self.id() as i32, *val as i32, 0),
            BonusType::AllStats(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Hit(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HitPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::AccuracyPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Flee(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Crit(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::PerfectDodge(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Aspd(val) => (self.id() as i32, *val as i32, 0),
            BonusType::AspdPercentage(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::Maxhp(val) => (self.id() as i32, *val, 0),
            BonusType::Maxsp(val) => (self.id() as i32, *val, 0),
            BonusType::MaxhpPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::MaxspPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Atk(val) => (self.id() as i32, *val as i32, 0),
            BonusType::AtkBaneAgainstRace(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::Def(val) => (self.id() as i32, *val as i32, 0),
            BonusType::VitDefPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DefPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Mdef(val) => (self.id() as i32, *val as i32, 0),
            BonusType::Matk(val) => (self.id() as i32, *val as i32, 0),
            BonusType::MatkBasedOnStaffPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::MatkPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::AtkPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::PerfectHitPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::ElementWeapon(element) => (self.id() as i32, element.value() as i32, 0),
            BonusType::ElementDefense(element) => (self.id() as i32, element.value() as i32, 0),
            BonusType::CriticalDamagePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::CastTimePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::CastTimeWhenUsingSkillIdPercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, *val as i32),
            BonusType::AfterCastDelayPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::NaturalHpRecoveryPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::NaturalSpRecoveryPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRecoveryMaxSpPercentage(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::SpRecoveryMaxSpPercentage(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::HpRegenFromItemPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SpRegenFromItemPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromItemIdPercentage(item_id, val) => (self.id() as i32, *item_id as i32, *val as i32),
            BonusType::HpRegenFromHerbPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromFruitPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromMeatPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromCandyPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromJuicePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromFishPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromFoodPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromPotionPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::GainHpWhenKillingEnemy(val) => (self.id() as i32, *val as i32, 0),
            BonusType::GainHpWhenKillingEnemyWithMagicAttack(val) => (self.id() as i32, *val as i32, 0),
            BonusType::GainSpWhenKillingEnemyWithMagicAttack(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HpRegenFromSkillPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DisableHpRegen => (self.id() as i32, 0, 0),
            BonusType::DisableSpRegen => (self.id() as i32, 0, 0),
            BonusType::GainSpWhenHittingEnemy(val) => (self.id() as i32, *val as i32, 0),
            BonusType::GainSpWhenKillingEnemy(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SpConsumption(val) => (self.id() as i32, *val as i32, 0),
            BonusType::NormalAttackPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::NullifyAttackChancePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::PhysicalDamageAgainstSizePercentage(size, val) => (self.id() as i32, size.value() as i32, *val as i32),
            BonusType::MagicalDamageAgainstSizePercentage(size, val) => (self.id() as i32, size.value() as i32, *val as i32),
            BonusType::PhysicalDamageAgainstRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::MagicalDamageAgainstRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::PhysicalDamageAgainstElementPercentage(element, val) => (self.id() as i32, element.value() as i32, *val as i32),
            BonusType::DamageAgainstMobGroupPercentage(group, val) => (self.id() as i32, group.value() as i32, *val as i32),
            BonusType::CriticalAgainstRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(class, val) => {
                (self.id() as i32, class.value() as i32, (*val * 100.0) as i32)
            }
            BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(race, val) => {
                (self.id() as i32, race.value() as i32, (*val * 100.0) as i32)
            }
            BonusType::PhysicalDamageAgainstClassPercentage(class, val) => (self.id() as i32, class.value() as i32, *val as i32),
            BonusType::ResistanceDamageFromClassPercentage(class, val) => (self.id() as i32, class.value() as i32, *val as i32),
            BonusType::ResistanceDamageFromElementPercentage(element, val) => (self.id() as i32, element.value() as i32, *val as i32),
            BonusType::ResistanceDamageFromRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::ResistanceDamageFromSizePercentage(size, val) => (self.id() as i32, size.value() as i32, *val as i32),
            BonusType::IgnoreDefClass(class) => (self.id() as i32, class.value() as i32, 0),
            BonusType::IgnoreDefRace(race) => (self.id() as i32, race.value() as i32, 0),
            BonusType::IgnoreDefRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::IgnoreMDefRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::IgnoreMDefClassPercentage(class, val) => (self.id() as i32, class.value() as i32, *val as i32),
            BonusType::PhysicalDamageAgainstMobIdPercentage(mob_id, val) => (self.id() as i32, *mob_id as i32, *val as i32),
            BonusType::DamageUsingElementPercentage(element, val) => (self.id() as i32, element.value() as i32, *val as i32),
            BonusType::MasteryDamageUsingWeaponType(weapon_type, val) => (self.id() as i32, weapon_type.value() as i32, *val as i32),
            BonusType::IncreaseDamageAgainstClassBaseOnDef(class) => (self.id() as i32, class.value() as i32, 0),
            BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(status, val) => {
                (self.id() as i32, status.value() as i32, (*val * 100.0) as i32)
            }
            BonusType::ChanceToInflictStatusToPartyOnAttackPercentage(status, val) => {
                (self.id() as i32, status.value() as i32, (*val * 100.0) as i32)
            }
            BonusType::ChanceToInflictStatusOnAttackPercentage(status, val) => {
                (self.id() as i32, status.value() as i32, (*val * 100.0) as i32)
            }
            BonusType::ResistanceToStatusPercentage(status, val) => (self.id() as i32, status.value() as i32, (*val * 100.0) as i32),
            BonusType::GainExpWhenKillingRacePercentage(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::SpDrainWhenAttackingRace(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::SpDrainWhenKillingRace(race, val) => (self.id() as i32, race.value() as i32, *val as i32),
            BonusType::BreakArmorPercentage(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::BreakWeaponPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::BreakSelfWeaponPercentage(val) => (self.id() as i32, (*val * 100.0) as i32, 0),
            BonusType::ClassChangePercentageOnHit(val) => (self.id() as i32, *val as i32, 0),
            BonusType::LongRangeCriticalChance(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SkillDelayIncDecPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DoubleAttackChancePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HealSkillPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::HealSkillIdPercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, *val as i32),
            BonusType::ResistanceRangeAttackPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DamageRangedAtkPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::ResistanceMagicAttackPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::MagicAttackReflectChancePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::PhysicalAttackReflectChancePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::PhysicalAttackBlockChancePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SplashRadius(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SpeedPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::VisionDistance(val) => (self.id() as i32, *val as i32, 0),
            BonusType::EnableFullHpSpRecoverOnResurrect => (self.id() as i32, 0, 0),
            BonusType::EnableSeeHidden => (self.id() as i32, 0, 0),
            BonusType::EnableNoCancelCast => (self.id() as i32, 0, 0),
            BonusType::EnableNoGemstoneRequired => (self.id() as i32, 0, 0),
            BonusType::EnableIgnoreSizeModifier => (self.id() as i32, 0, 0),
            BonusType::EnableNoKnockback => (self.id() as i32, 0, 0),
            BonusType::EnableNoWalkDelay => (self.id() as i32, 0, 0),
            BonusType::UnbreakableArmor => (self.id() as i32, 0, 0),
            BonusType::UnbreakableShoulder => (self.id() as i32, 0, 0),
            BonusType::UnbreakableHelm => (self.id() as i32, 0, 0),
            BonusType::UnbreakableShield => (self.id() as i32, 0, 0),
            BonusType::UnbreakableShoes => (self.id() as i32, 0, 0),
            BonusType::UnbreakableWeapon => (self.id() as i32, 0, 0),
            BonusType::ResistancePhysicalAttackFromMobIdPercentage(mob_id, val) => (self.id() as i32, *mob_id as i32, *val as i32),
            BonusType::DropChanceItemIdPercentage(item_id, val) => (self.id() as i32, *item_id as i32, *val as i32),
            BonusType::DropChanceJewelPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DropChanceOrePercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DropChanceRecoveryPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::DropChanceFoodPercentage(val) => (self.id() as i32, *val as i32, 0),
            BonusType::KnockbackWhenUsingSkillId(skill_id, val) => (self.id() as i32, *skill_id as i32, *val as i32),
            BonusType::GainZenyWhenKillingMonster(zeny, chance) => (self.id() as i32, *zeny as i32, *chance as i32),
            BonusType::HpDrainWhenAttackingPercentage(hp_percent, chance) => (self.id() as i32, *hp_percent as i32, *chance as i32),
            BonusType::SpDrainWhenAttackingPercentage(sp_percent, chance) => (self.id() as i32, *sp_percent as i32, *chance as i32),
            BonusType::SpDrainPerHit(val) => (self.id() as i32, *val as i32, 0),
            BonusType::SpBurnOnTargetWhenAttackingPercentage(percent, chance) => (self.id() as i32, *percent as i32, *chance as i32),
            BonusType::HpLossEveryMs(amount, ms) => (self.id() as i32, *amount as i32, *ms as i32),
            BonusType::HpRegenEveryMs(amount, ms) => (self.id() as i32, *amount as i32, *ms as i32),
            BonusType::SpLossEveryMs(amount, ms) => (self.id() as i32, *amount as i32, *ms as i32),
            BonusType::SpRegenEveryMs(amount, ms) => (self.id() as i32, *amount as i32, *ms as i32),
            BonusType::SkillIdDamagePercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, *val as i32),
            BonusType::EnableSkillId(skill_id, level) => (self.id() as i32, *skill_id as i32, *level as i32),
            BonusType::SkillIdSuccessPercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, (*val * 100.0) as i32),
            BonusType::AutospellSkillIdChancePercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, (*val * 100.0) as i32),
            BonusType::DoubleCastSkillIdChancePercentage(skill_id, val) => (self.id() as i32, *skill_id as i32, *val as i32),
        }
    }

    pub fn deserialize_from_sc_data(bonus_type: i32, val1: i32, val2: i32) -> Option<BonusType> {
        match bonus_type {
            1 => Some(BonusType::Str(i8::try_from(val1).ok()?)),
            2 => Some(BonusType::Agi(i8::try_from(val1).ok()?)),
            3 => Some(BonusType::Vit(i8::try_from(val1).ok()?)),
            4 => Some(BonusType::Int(i8::try_from(val1).ok()?)),
            5 => Some(BonusType::Dex(i8::try_from(val1).ok()?)),
            6 => Some(BonusType::Luk(i8::try_from(val1).ok()?)),
            7 => Some(BonusType::AllStats(i8::try_from(val1).ok()?)),
            8 => Some(BonusType::Hit(i16::try_from(val1).ok()?)),
            9 => Some(BonusType::HitPercentage(i8::try_from(val1).ok()?)),
            10 => Some(BonusType::AccuracyPercentage(i8::try_from(val1).ok()?)),
            11 => Some(BonusType::Flee(i16::try_from(val1).ok()?)),
            12 => Some(BonusType::Crit(val1 as f32 / 100.0)),
            13 => Some(BonusType::PerfectDodge(i8::try_from(val1).ok()?)),
            14 => Some(BonusType::Aspd(i8::try_from(val1).ok()?)),
            15 => Some(BonusType::AspdPercentage(val1 as f32 / 100.0)),
            16 => Some(BonusType::Maxhp(val1)),
            17 => Some(BonusType::Maxsp(val1)),
            18 => Some(BonusType::MaxhpPercentage(i8::try_from(val1).ok()?)),
            19 => Some(BonusType::MaxspPercentage(i8::try_from(val1).ok()?)),
            20 => Some(BonusType::Atk(i16::try_from(val1).ok()?)),
            21 => Some(BonusType::AtkBaneAgainstRace(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i16::try_from(val2).ok()?,
            )),
            22 => Some(BonusType::Def(i16::try_from(val1).ok()?)),
            23 => Some(BonusType::VitDefPercentage(i16::try_from(val1).ok()?)),
            24 => Some(BonusType::DefPercentage(i8::try_from(val1).ok()?)),
            25 => Some(BonusType::Mdef(i16::try_from(val1).ok()?)),
            26 => Some(BonusType::Matk(i16::try_from(val1).ok()?)),
            27 => Some(BonusType::MatkBasedOnStaffPercentage(i8::try_from(val1).ok()?)),
            28 => Some(BonusType::MatkPercentage(i8::try_from(val1).ok()?)),
            29 => Some(BonusType::AtkPercentage(i16::try_from(val1).ok()?)),
            30 => Some(BonusType::PerfectHitPercentage(i8::try_from(val1).ok()?)),
            31 => Some(BonusType::ElementWeapon(
                Element::try_from_value(usize::try_from(val1).ok()?).ok()?,
            )),
            32 => Some(BonusType::ElementDefense(
                Element::try_from_value(usize::try_from(val1).ok()?).ok()?,
            )),
            33 => Some(BonusType::CriticalDamagePercentage(i8::try_from(val1).ok()?)),
            34 => Some(BonusType::CastTimePercentage(i8::try_from(val1).ok()?)),
            35 => Some(BonusType::CastTimeWhenUsingSkillIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            36 => Some(BonusType::AfterCastDelayPercentage(i8::try_from(val1).ok()?)),
            37 => Some(BonusType::NaturalHpRecoveryPercentage(i8::try_from(val1).ok()?)),
            38 => Some(BonusType::NaturalSpRecoveryPercentage(i8::try_from(val1).ok()?)),
            39 => Some(BonusType::HpRecoveryMaxSpPercentage(val1 as f32 / 100.0)),
            40 => Some(BonusType::SpRecoveryMaxSpPercentage(val1 as f32 / 100.0)),
            41 => Some(BonusType::HpRegenFromItemPercentage(i16::try_from(val1).ok()?)),
            42 => Some(BonusType::SpRegenFromItemPercentage(i16::try_from(val1).ok()?)),
            43 => Some(BonusType::HpRegenFromItemIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            44 => Some(BonusType::HpRegenFromHerbPercentage(i8::try_from(val1).ok()?)),
            45 => Some(BonusType::HpRegenFromFruitPercentage(i8::try_from(val1).ok()?)),
            46 => Some(BonusType::HpRegenFromMeatPercentage(i8::try_from(val1).ok()?)),
            47 => Some(BonusType::HpRegenFromCandyPercentage(i8::try_from(val1).ok()?)),
            48 => Some(BonusType::HpRegenFromJuicePercentage(i8::try_from(val1).ok()?)),
            49 => Some(BonusType::HpRegenFromFishPercentage(i8::try_from(val1).ok()?)),
            50 => Some(BonusType::HpRegenFromFoodPercentage(i8::try_from(val1).ok()?)),
            51 => Some(BonusType::HpRegenFromPotionPercentage(i8::try_from(val1).ok()?)),
            52 => Some(BonusType::GainHpWhenKillingEnemy(i8::try_from(val1).ok()?)),
            53 => Some(BonusType::GainHpWhenKillingEnemyWithMagicAttack(i8::try_from(val1).ok()?)),
            54 => Some(BonusType::GainSpWhenKillingEnemyWithMagicAttack(i8::try_from(val1).ok()?)),
            55 => Some(BonusType::HpRegenFromSkillPercentage(i8::try_from(val1).ok()?)),
            56 => Some(BonusType::DisableHpRegen),
            57 => Some(BonusType::DisableSpRegen),
            58 => Some(BonusType::GainSpWhenHittingEnemy(i8::try_from(val1).ok()?)),
            59 => Some(BonusType::GainSpWhenKillingEnemy(i8::try_from(val1).ok()?)),
            60 => Some(BonusType::SpConsumption(i8::try_from(val1).ok()?)),
            61 => Some(BonusType::NormalAttackPercentage(i8::try_from(val1).ok()?)),
            62 => Some(BonusType::NullifyAttackChancePercentage(u8::try_from(val1).ok()?)),
            63 => Some(BonusType::PhysicalDamageAgainstSizePercentage(
                Size::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            64 => Some(BonusType::MagicalDamageAgainstSizePercentage(
                Size::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            65 => Some(BonusType::PhysicalDamageAgainstRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            66 => Some(BonusType::MagicalDamageAgainstRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            67 => Some(BonusType::PhysicalDamageAgainstElementPercentage(
                Element::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            68 => Some(BonusType::DamageAgainstMobGroupPercentage(
                MobGroup::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            69 => Some(BonusType::CriticalAgainstRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            70 => Some(BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(
                MobClass::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            71 => Some(BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            72 => Some(BonusType::PhysicalDamageAgainstClassPercentage(
                MobClass::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            73 => Some(BonusType::ResistanceDamageFromClassPercentage(
                MobClass::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            74 => Some(BonusType::ResistanceDamageFromElementPercentage(
                Element::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            75 => Some(BonusType::ResistanceDamageFromRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            76 => Some(BonusType::ResistanceDamageFromSizePercentage(
                Size::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            77 => Some(BonusType::IgnoreDefClass(
                MobClass::try_from_value(usize::try_from(val1).ok()?).ok()?,
            )),
            78 => Some(BonusType::IgnoreDefRace(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
            )),
            79 => Some(BonusType::IgnoreDefRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            80 => Some(BonusType::IgnoreMDefRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            81 => Some(BonusType::IgnoreMDefClassPercentage(
                MobClass::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            82 => Some(BonusType::PhysicalDamageAgainstMobIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            83 => Some(BonusType::DamageUsingElementPercentage(
                Element::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            84 => Some(BonusType::MasteryDamageUsingWeaponType(
                WeaponType::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i16::try_from(val2).ok()?,
            )),
            85 => Some(BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::from_value(
                usize::try_from(val1).ok()?,
            ))),
            86 => Some(BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                StatusEffect::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            87 => Some(BonusType::ChanceToInflictStatusToPartyOnAttackPercentage(
                StatusEffect::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            88 => Some(BonusType::ChanceToInflictStatusOnAttackPercentage(
                StatusEffect::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            89 => Some(BonusType::ResistanceToStatusPercentage(
                StatusEffect::try_from_value(usize::try_from(val1).ok()?).ok()?,
                val2 as f32 / 100.0,
            )),
            90 => Some(BonusType::GainExpWhenKillingRacePercentage(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                i8::try_from(val2).ok()?,
            )),
            91 => Some(BonusType::SpDrainWhenAttackingRace(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                u16::try_from(val2).ok()?,
            )),
            92 => Some(BonusType::SpDrainWhenKillingRace(
                MobRace::try_from_value(usize::try_from(val1).ok()?).ok()?,
                u16::try_from(val2).ok()?,
            )),
            93 => Some(BonusType::BreakArmorPercentage(val1 as f32 / 100.0)),
            94 => Some(BonusType::BreakWeaponPercentage(i8::try_from(val1).ok()?)),
            95 => Some(BonusType::BreakSelfWeaponPercentage(val1 as f32 / 100.0)),
            96 => Some(BonusType::ClassChangePercentageOnHit(i8::try_from(val1).ok()?)),
            97 => Some(BonusType::LongRangeCriticalChance(i8::try_from(val1).ok()?)),
            98 => Some(BonusType::SkillDelayIncDecPercentage(i8::try_from(val1).ok()?)),
            99 => Some(BonusType::DoubleAttackChancePercentage(i8::try_from(val1).ok()?)),
            100 => Some(BonusType::HealSkillPercentage(i8::try_from(val1).ok()?)),
            101 => Some(BonusType::HealSkillIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            102 => Some(BonusType::ResistanceRangeAttackPercentage(i8::try_from(val1).ok()?)),
            103 => Some(BonusType::DamageRangedAtkPercentage(i8::try_from(val1).ok()?)),
            104 => Some(BonusType::ResistanceMagicAttackPercentage(i8::try_from(val1).ok()?)),
            105 => Some(BonusType::MagicAttackReflectChancePercentage(i8::try_from(val1).ok()?)),
            106 => Some(BonusType::PhysicalAttackReflectChancePercentage(i8::try_from(val1).ok()?)),
            107 => Some(BonusType::PhysicalAttackBlockChancePercentage(i8::try_from(val1).ok()?)),
            108 => Some(BonusType::SplashRadius(i8::try_from(val1).ok()?)),
            109 => Some(BonusType::SpeedPercentage(i16::try_from(val1).ok()?)),
            110 => Some(BonusType::VisionDistance(i8::try_from(val1).ok()?)),
            111 => Some(BonusType::EnableFullHpSpRecoverOnResurrect),
            112 => Some(BonusType::EnableSeeHidden),
            113 => Some(BonusType::EnableNoCancelCast),
            114 => Some(BonusType::EnableNoGemstoneRequired),
            115 => Some(BonusType::EnableIgnoreSizeModifier),
            116 => Some(BonusType::EnableNoKnockback),
            117 => Some(BonusType::EnableNoWalkDelay),
            118 => Some(BonusType::UnbreakableArmor),
            119 => Some(BonusType::UnbreakableShoulder),
            120 => Some(BonusType::UnbreakableHelm),
            121 => Some(BonusType::UnbreakableShield),
            122 => Some(BonusType::UnbreakableShoes),
            123 => Some(BonusType::UnbreakableWeapon),
            124 => Some(BonusType::ResistancePhysicalAttackFromMobIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            125 => Some(BonusType::DropChanceItemIdPercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            126 => Some(BonusType::DropChanceJewelPercentage(i8::try_from(val1).ok()?)),
            127 => Some(BonusType::DropChanceOrePercentage(i8::try_from(val1).ok()?)),
            128 => Some(BonusType::DropChanceRecoveryPercentage(i8::try_from(val1).ok()?)),
            129 => Some(BonusType::DropChanceFoodPercentage(i8::try_from(val1).ok()?)),
            130 => Some(BonusType::KnockbackWhenUsingSkillId(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            131 => Some(BonusType::GainZenyWhenKillingMonster(
                u16::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            132 => Some(BonusType::HpDrainWhenAttackingPercentage(
                i8::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            133 => Some(BonusType::SpDrainWhenAttackingPercentage(
                i8::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            134 => Some(BonusType::SpDrainPerHit(i8::try_from(val1).ok()?)),
            135 => Some(BonusType::SpBurnOnTargetWhenAttackingPercentage(
                i8::try_from(val1).ok()?,
                u16::try_from(val2).ok()?,
            )),
            136 => Some(BonusType::HpLossEveryMs(u16::try_from(val1).ok()?, u16::try_from(val2).ok()?)),
            137 => Some(BonusType::HpRegenEveryMs(u16::try_from(val1).ok()?, u16::try_from(val2).ok()?)),
            138 => Some(BonusType::SpLossEveryMs(u16::try_from(val1).ok()?, u16::try_from(val2).ok()?)),
            139 => Some(BonusType::SpRegenEveryMs(u16::try_from(val1).ok()?, u16::try_from(val2).ok()?)),
            140 => Some(BonusType::SkillIdDamagePercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            141 => Some(BonusType::EnableSkillId(u32::try_from(val1).ok()?, u8::try_from(val2).ok()?)),
            142 => Some(BonusType::SkillIdSuccessPercentage(
                u32::try_from(val1).ok()?,
                val2 as f32 / 100.0,
            )),
            143 => Some(BonusType::AutospellSkillIdChancePercentage(
                u32::try_from(val1).ok()?,
                val2 as f32 / 100.0,
            )),
            144 => Some(BonusType::DoubleCastSkillIdChancePercentage(
                u32::try_from(val1).ok()?,
                i8::try_from(val2).ok()?,
            )),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::enums::EnumStackable;
    use crate::enums::bonus::BonusType;
    use crate::enums::element::Element;

    #[test]
    fn test_merge_bonus() {
        let str1 = BonusType::Str(10);
        let str2 = BonusType::Str(3);
        let damage_water1 = BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 10);
        let damage_water2 = BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 5);
        let damage_fire = BonusType::PhysicalDamageAgainstElementPercentage(Element::Fire, 5);
        let bonuses = vec![str1, str2, damage_water1, damage_water2, damage_fire];

        let merged_bonus = BonusType::merge_enums(&bonuses);
        println!("{:?}", merged_bonus);
        assert_eq!(merged_bonus.len(), 3);
        assert_eq!(merged_bonus[0], BonusType::Str(13));
        assert_eq!(
            merged_bonus[1],
            BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 15)
        );
        assert_eq!(
            merged_bonus[2],
            BonusType::PhysicalDamageAgainstElementPercentage(Element::Fire, 5)
        );
    }
    #[test]
    fn test_get_bonus() {
        let str1 = BonusType::Str(10);
        let str2 = BonusType::Str(3);
        let damage_water1 = BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 10);
        let damage_water2 = BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 5);
        let damage_fire = BonusType::PhysicalDamageAgainstElementPercentage(Element::Fire, 5);
        let bonuses = vec![str1, str2, damage_water1, damage_water2, damage_fire];

        let merged_bonus = BonusType::merge_enums(&bonuses);
        let bonuses_ref: Vec<&BonusType> = bonuses.iter().map(|b| b).collect();
        assert_eq!(
            *BonusType::get_enum(&BonusType::Str(0), &bonuses_ref).unwrap(),
            BonusType::Str(13)
        );
        assert_eq!(
            *BonusType::get_enum(
                &BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 0),
                &bonuses_ref
            )
            .unwrap(),
            BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, 15)
        );
        assert_eq!(
            BonusType::get_enum(
                &BonusType::PhysicalDamageAgainstElementPercentage(Element::Earth, 0),
                &bonuses_ref
            ),
            None
        );
    }

    #[test]
    fn sc_data_round_trip_widened_bonus() {
        let restored = BonusType::deserialize_from_sc_data(29, 300, 0).unwrap();

        assert_eq!(restored.serialize_to_sc_data(), (29, 300, 0));
    }

    #[test]
    fn sc_data_out_of_range_or_unknown_enum_is_none() {
        assert!(BonusType::deserialize_from_sc_data(1, 1000, 0).is_none());
        assert!(BonusType::deserialize_from_sc_data(31, 99, 0).is_none());
    }

    #[test]
    fn atk_percentage_stack_above_i8() {
        let bonuses = vec![BonusType::AtkPercentage(100), BonusType::AtkPercentage(100)];

        let merged = BonusType::merge_enums(&bonuses);

        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].serialize_to_sc_data(), (29, 200, 0));
    }
}
