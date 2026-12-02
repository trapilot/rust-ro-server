use std::fmt::{Debug, Formatter};

use models::enums::bonus::BonusType;
use models::enums::element::Element;
use models::enums::mob::{MobClass, MobGroup, MobRace};
use models::enums::size::Size;
use models::enums::status::StatusEffect;
use models::enums::weapon::WeaponType;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

#[derive(Clone)]
pub struct BonusTypeWrapper(pub BonusType);

impl Debug for BonusTypeWrapper {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "BonusType::{:?}", self.0)
    }
}

impl Default for BonusTypeWrapper {
    fn default() -> Self {
        BonusTypeWrapper(BonusType::DisableHpRegen)
    }
}

impl<'de> Deserialize<'de> for BonusTypeWrapper {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(BonusTypeWrapperVisitor)
    }
}

struct BonusTypeWrapperVisitor;
impl<'de> Visitor<'de> for BonusTypeWrapperVisitor {
    type Value = BonusTypeWrapper;

    fn expecting(&self, _formatter: &mut Formatter) -> std::fmt::Result {
        todo!()
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut bonus: Option<String> = None;
        let mut value: Option<i32> = None;
        let mut value2: Option<i32> = None;
        let mut value_f32: Option<f32> = None;
        let mut value2_f32: Option<f32> = None;
        let mut value_str: Option<String> = None;
        let mut _value2_str: Option<String> = None;
        while let Some(key) = map.next_key::<String>()? {
            if key.as_str() == "bonus" {
                bonus = Some(map.next_value::<String>()?);
            } else if key.as_str() == "value" {
                let res: Value = map.next_value()?;
                match res {
                    Value::Number(val) => {
                        if val.is_f64() {
                            value_f32 = Some(val.as_f64().unwrap() as f32);
                        } else if val.is_i64() {
                            value = Some(val.as_i64().unwrap() as i32);
                        }
                    }
                    Value::String(val) => value_str = Some(val),
                    _ => {}
                }
            } else if key.as_str() == "value2" {
                let res: Value = map.next_value()?;
                match res {
                    Value::Number(val) => {
                        if val.is_f64() {
                            value2_f32 = Some(val.as_f64().unwrap() as f32);
                        } else if val.is_i64() {
                            value2 = Some(val.as_i64().unwrap() as i32);
                        }
                    }
                    Value::String(val) => _value2_str = Some(val),
                    _ => {}
                }
            }
        }
        if let Some(bonus) = bonus {
            macro_rules! int {
                ($v:expr) => {
                    Self::int_value($v, &bonus).map_err(|e| serde::de::Error::custom(e.as_str()))?
                };
                ($v:expr, $t:ty) => {
                    Self::int_value::<$t>($v, &bonus).map_err(|e| serde::de::Error::custom(e.as_str()))?
                };
            }
            // To add entry, copy from BonusType enum, then perform following replacements
            // ([A-z]*)\(([A-z0-9]+)\),
            // "$1" => BonusType::$1(int!(value)),
            //
            // ([A-z]*)\(([A-z0-9]+), ([A-z0-9]+)\),
            // "$1" => BonusType::$1(int!(value), int!(value2)),
            //
            // ([A-z]+),
            // "$1" => BonusType::$1,
            let bonus = match bonus.as_str() {
                "Str" => BonusType::Str(int!(value)),
                "Agi" => BonusType::Agi(int!(value)),
                "Vit" => BonusType::Vit(int!(value)),
                "Int" => BonusType::Int(int!(value)),
                "Dex" => BonusType::Dex(int!(value)),
                "Luk" => BonusType::Luk(int!(value)),
                "AllStats" => BonusType::AllStats(int!(value)),
                "Hit" => BonusType::Hit(int!(value)),
                "HitPercentage" => BonusType::HitPercentage(int!(value)),
                "Flee" => BonusType::Flee(int!(value)),
                "Crit" => BonusType::Crit(Self::f32_value(value, value_f32, "Crit").map_err(|e| serde::de::Error::custom(e.as_str()))?),
                "PerfectDodge" => BonusType::PerfectDodge(int!(value)),
                "Aspd" => BonusType::Aspd(int!(value)),
                "AspdPercentage" => BonusType::AspdPercentage(
                    Self::f32_value(value, value_f32, "AspdPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "Maxhp" => BonusType::Maxhp(value.unwrap()),
                "Maxsp" => BonusType::Maxsp(value.unwrap()),
                "MaxhpPercentage" => BonusType::MaxhpPercentage(int!(value)),
                "MaxspPercentage" => BonusType::MaxspPercentage(int!(value)),
                "Atk" => BonusType::Atk(int!(value)),
                "Def" => BonusType::Def(int!(value)),
                "VitDefPercentage" => BonusType::VitDefPercentage(int!(value)),
                "DefPercentage" => BonusType::DefPercentage(int!(value)),
                "Mdef" => BonusType::Mdef(int!(value)),
                "Matk" => BonusType::Matk(int!(value)),
                "MatkBasedOnStaffPercentage" => BonusType::MatkBasedOnStaffPercentage(int!(value)),
                "MatkPercentage" => BonusType::MatkPercentage(int!(value)),
                "AtkPercentage" => BonusType::AtkPercentage(int!(value)),
                "AtkBaneAgainstRace" => {
                    BonusType::AtkBaneAgainstRace(MobRace::from_string(value_str.unwrap().as_str()), int!(value2, i8) as i16)
                }
                "PerfectHitPercentage" => BonusType::PerfectHitPercentage(int!(value)),
                "ElementWeapon" => BonusType::ElementWeapon(Element::from_value(value.unwrap() as usize)),
                "ElementDefense" => BonusType::ElementDefense(Element::from_value(value.unwrap() as usize)),
                "CriticalDamagePercentage" => BonusType::CriticalDamagePercentage(int!(value)),
                "CastTimePercentage" => BonusType::CastTimePercentage(int!(value)),
                "CastTimeWhenUsingSkillIdPercentage" => {
                    BonusType::CastTimeWhenUsingSkillIdPercentage(value.unwrap() as u32, int!(value2))
                }
                "AfterCastDelayPercentage" => BonusType::AfterCastDelayPercentage(int!(value)),
                "NaturalHpRecoveryPercentage" => BonusType::NaturalHpRecoveryPercentage(int!(value)),
                "NaturalSpRecoveryPercentage" => BonusType::NaturalSpRecoveryPercentage(int!(value)),
                "HpRegenFromItemPercentage" => BonusType::HpRegenFromItemPercentage(int!(value)),
                "SpRegenFromItemPercentage" => BonusType::SpRegenFromItemPercentage(int!(value)),
                "HpRegenFromItemIDPercentage" => BonusType::HpRegenFromItemIDPercentage(value.unwrap() as u32, int!(value2)),
                "HpRegenFromHerbPercentage" => BonusType::HpRegenFromHerbPercentage(int!(value)),
                "HpRegenFromFruitPercentage" => BonusType::HpRegenFromFruitPercentage(int!(value)),
                "HpRegenFromMeatPercentage" => BonusType::HpRegenFromMeatPercentage(int!(value)),
                "HpRegenFromCandyPercentage" => BonusType::HpRegenFromCandyPercentage(int!(value)),
                "HpRegenFromJuicePercentage" => BonusType::HpRegenFromJuicePercentage(int!(value)),
                "HpRegenFromFishPercentage" => BonusType::HpRegenFromFishPercentage(int!(value)),
                "HpRegenFromFoodPercentage" => BonusType::HpRegenFromFoodPercentage(int!(value)),
                "HpRegenFromPotionPercentage" => BonusType::HpRegenFromPotionPercentage(int!(value)),
                "GainHpWhenKillingEnemy" => BonusType::GainHpWhenKillingEnemy(int!(value)),
                "GainHpWhenKillingEnemyWithMagicAttack" => BonusType::GainHpWhenKillingEnemyWithMagicAttack(int!(value)),
                "GainSpWhenKillingEnemyWithMagicAttack" => BonusType::GainSpWhenKillingEnemyWithMagicAttack(int!(value)),
                "HpRegenFromSkillPercentage" => BonusType::HpRegenFromSkillPercentage(int!(value)),
                "DisableHpRegen" => BonusType::DisableHpRegen,
                "DisableSpRegen" => BonusType::DisableSpRegen,
                "GainSpWhenHittingEnemy" => BonusType::GainSpWhenHittingEnemy(int!(value)),
                "GainSpWhenKillingEnemy" => BonusType::GainSpWhenKillingEnemy(int!(value)),
                "SpConsumption" => BonusType::SpConsumption(int!(value)),
                "NormalAttackPercentage" => BonusType::NormalAttackPercentage(int!(value)),
                "PhysicalDamageAgainstSizeSmallPercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Small, int!(value))
                }
                "PhysicalDamageAgainstSizeMediumPercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Medium, int!(value))
                }
                "PhysicalDamageAgainstSizeLargePercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Large, int!(value))
                }
                "MagicalDamageAgainstSizeSmallPercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Small, int!(value))
                }
                "MagicalDamageAgainstSizeMediumPercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Medium, int!(value))
                }
                "MagicalDamageAgainstSizeLargePercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Large, int!(value))
                }
                "PhysicalDamageAgainstRacePercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::from_string(value_str.unwrap().as_str()), int!(value2))
                }
                "PhysicalDamageAgainstRaceFormlessPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Formless, int!(value))
                }
                "PhysicalDamageAgainstRaceUndeadPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::RUndead, int!(value))
                }
                "PhysicalDamageAgainstRaceBrutePercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Brute, int!(value))
                }
                "PhysicalDamageAgainstRacePlantPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Plant, int!(value))
                }
                "PhysicalDamageAgainstRaceInsectPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Insect, int!(value))
                }
                "PhysicalDamageAgainstRaceFishPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Fish, int!(value))
                }
                "PhysicalDamageAgainstRaceDemonPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Demon, int!(value))
                }
                "PhysicalDamageAgainstRaceDemiHumanPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::DemiHuman, int!(value))
                }
                "PhysicalDamageAgainstRaceAngelPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Angel, int!(value))
                }
                "PhysicalDamageAgainstRaceDragonPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Dragon, int!(value))
                }
                "MagicalDamageAgainstRacePercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::from_string(value_str.unwrap().as_str()), int!(value2))
                }
                "MagicalDamageAgainstRaceFormlessPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Formless, int!(value))
                }
                "MagicalDamageAgainstRaceUndeadPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::RUndead, int!(value))
                }
                "MagicalDamageAgainstRaceBrutePercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Brute, int!(value))
                }
                "MagicalDamageAgainstRacePlantPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Plant, int!(value))
                }
                "MagicalDamageAgainstRaceInsectPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Insect, int!(value))
                }
                "MagicalDamageAgainstRaceFishPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Fish, int!(value))
                }
                "MagicalDamageAgainstRaceDemonPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Demon, int!(value))
                }
                "MagicalDamageAgainstRaceDemiHumanPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::DemiHuman, int!(value))
                }
                "MagicalDamageAgainstRaceAngelPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Angel, int!(value))
                }
                "MagicalDamageAgainstRaceDragonPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Dragon, int!(value))
                }
                "PhysicalDamageAgainstElementNeutralPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Neutral, int!(value))
                }
                "PhysicalDamageAgainstElementWaterPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, int!(value))
                }
                "PhysicalDamageAgainstElementEarthPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Earth, int!(value))
                }
                "PhysicalDamageAgainstElementFirePercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Fire, int!(value))
                }
                "PhysicalDamageAgainstElementWindPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Wind, int!(value))
                }
                "PhysicalDamageAgainstElementPoisonPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Poison, int!(value))
                }
                "PhysicalDamageAgainstElementHolyPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Holy, int!(value))
                }
                "PhysicalDamageAgainstElementDarkPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Dark, int!(value))
                }
                "PhysicalDamageAgainstElementGhostPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Ghost, int!(value))
                }
                "PhysicalDamageAgainstElementUndeadPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Undead, int!(value))
                }
                "DamageAgainstMobGroupGoblinPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Goblin, int!(value))
                }
                "DamageAgainstMobGroupKoboldPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Kobold, int!(value))
                }
                "DamageAgainstMobGroupOrcPercentage" => BonusType::DamageAgainstMobGroupPercentage(MobGroup::Orc, int!(value)),
                "DamageAgainstMobGroupGolemPercentage" => BonusType::DamageAgainstMobGroupPercentage(MobGroup::Golem, int!(value)),
                "DamageAgainstMobGroupGuardianPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Guardian, int!(value))
                }
                "CriticalAgainstRaceFormlessPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Formless, int!(value))
                }
                "CriticalAgainstRaceUndeadPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::RUndead, int!(value)),
                "CriticalAgainstRaceBrutePercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Brute, int!(value)),
                "CriticalAgainstRacePlantPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Plant, int!(value)),
                "CriticalAgainstRaceInsectPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Insect, int!(value)),
                "CriticalAgainstRaceFishPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Fish, int!(value)),
                "CriticalAgainstRaceDemonPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Demon, int!(value)),
                "CriticalAgainstRaceDemiHumanPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::DemiHuman, int!(value))
                }
                "CriticalAgainstRaceAngelPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Angel, int!(value)),
                "CriticalAgainstRaceDragonPercentage" => BonusType::CriticalAgainstRacePercentage(MobRace::Dragon, int!(value)),
                "ChanceToInflictStatusOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::from_string(value_str.unwrap().as_str()),
                    value2.unwrap() as f32,
                ),
                "ChanceToInflictStatusPoisonOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Poisoned, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStunOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, value.unwrap() as f32)
                }
                "ChanceToInflictStatusFreezeOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Freeze, value.unwrap() as f32)
                }
                "ChanceToInflictStatusCurseOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Curse, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBlindOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Blind, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSleepOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Sleep, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSilenceOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Silence, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBurningOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Burning, value.unwrap() as f32)
                }
                "ChanceToInflictStatusChaosOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Chaos, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBleedingOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Bleeding, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStoneOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stone, value.unwrap() as f32)
                }
                "ChanceToInflictStatusWeaponBreakOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::WeaponBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusArmorBreakOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::ArmorBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Coma, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackOnBossClassPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(MobClass::Boss, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackOnNormalClassPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(MobClass::Normal, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackOnGuardianClassPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(MobClass::Guardian, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackOnRacePercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::from_string(value_str.unwrap().as_str()),
                    Self::f32_value(value2, value2_f32, "ChanceToInflictStatusComaOnAttackOnRacePercentage")
                        .map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "ChanceToInflictStatusComaOnAttackRaceFormlessPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Formless, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceUndeadPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::RUndead, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceBrutePercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Brute, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRacePlantPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Plant, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceInsectPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Insect, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceFishPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Fish, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceDemonPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Demon, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceDemiHumanPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::DemiHuman, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceAngelPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Angel, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaOnAttackRaceDragonPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(MobRace::Dragon, value.unwrap() as f32)
                }
                "ChanceToInflictStatusToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::from_string(value_str.unwrap().as_str()),
                    Self::f32_value(value2, value2_f32, "ChanceToInflictStatusToSelfOnAttackPercentage")
                        .map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "ChanceToInflictStatusPoisonToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Poisoned, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStunToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Stun, value.unwrap() as f32)
                }
                "ChanceToInflictStatusFreezeToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Freeze, value.unwrap() as f32)
                }
                "ChanceToInflictStatusCurseToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Curse, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBlindToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Blind, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSleepToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Sleep, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSilenceToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Silence, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBurningToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Burning, value.unwrap() as f32)
                }
                "ChanceToInflictStatusChaosToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Chaos, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBleedingToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Bleeding, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStoneToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Stone, value.unwrap() as f32)
                }
                "ChanceToInflictStatusWeaponBreakToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::WeaponBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusArmorBreakToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::ArmorBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusComaToSelfOnAttackPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Coma, value.unwrap() as f32)
                }
                "ChanceToInflictStatusPoisonWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Poisoned, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStunWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, value.unwrap() as f32)
                }
                "ChanceToInflictStatusFreezeWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Freeze, value.unwrap() as f32)
                }
                "ChanceToInflictStatusCurseWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Curse, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBlindWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Blind, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSleepWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Sleep, value.unwrap() as f32)
                }
                "ChanceToInflictStatusSilenceWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Silence, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBurningWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Burning, value.unwrap() as f32)
                }
                "ChanceToInflictStatusChaosWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Chaos, value.unwrap() as f32)
                }
                "ChanceToInflictStatusBleedingWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Bleeding, value.unwrap() as f32)
                }
                "ChanceToInflictStatusStoneWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stone, value.unwrap() as f32)
                }
                "ChanceToInflictStatusWeaponBreakWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::WeaponBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusArmorBreakWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::ArmorBreak, value.unwrap() as f32)
                }
                "ChanceToInflictStatusToPartyOnAttackPercentage" => BonusType::ChanceToInflictStatusToPartyOnAttackPercentage(
                    StatusEffect::from_string(value_str.unwrap().as_str()),
                    value2.unwrap() as f32,
                ),
                "ChanceToInflictStatusComaWhenHitPercentage" => {
                    BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Coma, value.unwrap() as f32)
                }
                "ResistanceToStatusPercentage" => BonusType::ResistanceToStatusPercentage(
                    StatusEffect::from_string(value_str.unwrap().as_str()),
                    int!(value2, i8) as f32,
                ),
                "ResistanceToStatusPoisonPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Poisoned, int!(value, i8) as f32)
                }
                "ResistanceToStatusStunPercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, value.unwrap() as f32),
                "ResistanceToStatusFreezePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Freeze, value.unwrap() as f32)
                }
                "ResistanceToStatusCursePercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Curse, value.unwrap() as f32),
                "ResistanceToStatusBurningPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Burning, value.unwrap() as f32)
                }
                "ResistanceToStatusBlindPercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Blind, value.unwrap() as f32),
                "ResistanceToStatusSleepPercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Sleep, value.unwrap() as f32),
                "ResistanceToStatusSilencePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Silence, value.unwrap() as f32)
                }
                "ResistanceToStatusChaosPercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Chaos, value.unwrap() as f32),
                "ResistanceToStatusBleedingPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Bleeding, value.unwrap() as f32)
                }
                "ResistanceToStatusStonePercentage" => BonusType::ResistanceToStatusPercentage(StatusEffect::Stone, value.unwrap() as f32),
                "ResistanceToStatusWeaponBreakPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::WeaponBreak, value.unwrap() as f32)
                }
                "ResistanceToStatusArmorBreakPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::ArmorBreak, value.unwrap() as f32)
                }
                "BreakArmorPercentage" => BonusType::BreakArmorPercentage(
                    Self::f32_value(value, value_f32, "BreakArmorPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "BreakWeaponPercentage" => BonusType::BreakWeaponPercentage(int!(value)),
                "ClassChangePercentageOnHit" => BonusType::ClassChangePercentageOnHit(int!(value)),
                "LongRangeCriticalChance" => BonusType::LongRangeCriticalChance(int!(value)),
                // Only when attacking with ranged weapon
                "IncreaseDamageAgainstClassBossBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Boss),
                "IncreaseDamageAgainstClassNormalBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Normal),
                "IncreaseDamageAgainstClassGuardianBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Guardian),
                "PhysicalDamageAgainstClassBossPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Boss, int!(value))
                }
                "PhysicalDamageAgainstClassNormalPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Normal, int!(value))
                }
                "PhysicalDamageAgainstClassGuardianPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Guardian, int!(value))
                }
                "PhysicalDamageAgainstMobIdPercentage" => {
                    BonusType::PhysicalDamageAgainstMobIdPercentage(value.unwrap() as u32, int!(value2))
                }
                "ResistanceDamageFromClassBossPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Boss, int!(value))
                }
                "ResistanceDamageFromClassNormalPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Normal, int!(value))
                }
                "ResistanceDamageFromClassGuardianPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Guardian, int!(value))
                }
                "ResistanceDamageFromElementPercentage" => BonusType::ResistanceDamageFromElementPercentage(
                    Element::from_string(value_str.unwrap().as_str()),
                    int!(value2),
                ),
                "ResistanceDamageFromElementNeutralPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Neutral, int!(value))
                }
                "ResistanceDamageFromElementWaterPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Water, int!(value))
                }
                "ResistanceDamageFromElementEarthPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Earth, int!(value))
                }
                "ResistanceDamageFromElementFirePercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Fire, int!(value))
                }
                "ResistanceDamageFromElementWindPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Wind, int!(value))
                }
                "ResistanceDamageFromElementPoisonPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Poison, int!(value))
                }
                "ResistanceDamageFromElementHolyPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Holy, int!(value))
                }
                "ResistanceDamageFromElementDarkPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Dark, int!(value))
                }
                "ResistanceDamageFromElementGhostPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Ghost, int!(value))
                }
                "ResistanceDamageFromElementUndeadPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Undead, int!(value))
                }
                "ResistanceDamageFromRacePercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::from_string(value_str.unwrap().as_str()), int!(value2))
                }
                "ResistanceDamageFromRaceFormlessPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Formless, int!(value))
                }
                "ResistanceDamageFromRaceUndeadPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::RUndead, int!(value))
                }
                "ResistanceDamageFromRaceBrutePercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Brute, int!(value))
                }
                "ResistanceDamageFromRacePlantPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Plant, int!(value))
                }
                "ResistanceDamageFromRaceInsectPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Insect, int!(value))
                }
                "ResistanceDamageFromRaceFishPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Fish, int!(value))
                }
                "ResistanceDamageFromRaceDemonPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Demon, int!(value))
                }
                "ResistanceDamageFromRaceDemiHumanPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::DemiHuman, int!(value))
                }
                "ResistanceDamageFromRaceAngelPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Angel, int!(value))
                }
                "ResistanceDamageFromRaceDragonPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Dragon, int!(value))
                }
                "ResistanceDamageFromSizeSmallPercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Small, int!(value))
                }
                "ResistanceDamageFromSizeMediumPercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Medium, int!(value))
                }
                "ResistanceDamageFromSizeLargePercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Large, int!(value))
                }

                "NullifyAttackChancePercentage" => BonusType::NullifyAttackChancePercentage(int!(value)),
                "PhysicalAttackBlockChancePercentage" => BonusType::PhysicalAttackBlockChancePercentage(int!(value)),

                "SkillDelayIncDecPercentage" => BonusType::SkillDelayIncDecPercentage(int!(value)),
                "DoubleAttackChancePercentage" => BonusType::DoubleAttackChancePercentage(int!(value)),
                "HealSkillPercentage" => BonusType::HealSkillPercentage(int!(value)),
                "HealSkillIdPercentage" => BonusType::HealSkillIdPercentage(value.unwrap() as u32, int!(value2)),
                "IgnoreDefClassNormal" => BonusType::IgnoreDefClass(MobClass::Normal),
                "IgnoreDefClassBoss" => BonusType::IgnoreDefClass(MobClass::Boss),
                "IgnoreDefClassGuardian" => BonusType::IgnoreDefClass(MobClass::Guardian),
                "IgnoreDefRaceAngel" => BonusType::IgnoreDefRace(MobRace::Angel),
                "IgnoreDefRaceBrute" => BonusType::IgnoreDefRace(MobRace::Brute),
                "IgnoreDefRaceDemiHuman" => BonusType::IgnoreDefRace(MobRace::DemiHuman),
                "IgnoreDefRaceDemon" => BonusType::IgnoreDefRace(MobRace::Demon),
                "IgnoreDefRaceDragon" => BonusType::IgnoreDefRace(MobRace::Dragon),
                "IgnoreDefRaceFish" => BonusType::IgnoreDefRace(MobRace::Fish),
                "IgnoreDefRaceFormless" => BonusType::IgnoreDefRace(MobRace::Formless),
                "IgnoreDefRaceInsect" => BonusType::IgnoreDefRace(MobRace::Insect),
                "IgnoreDefRacePlant" => BonusType::IgnoreDefRace(MobRace::Plant),
                "IgnoreDefRacePlayerHuman" => BonusType::IgnoreDefRace(MobRace::DemiHuman),
                "IgnoreDefRacePlayerDoram" => BonusType::IgnoreDefRace(MobRace::DemiHuman),
                "IgnoreDefRaceUndead" => BonusType::IgnoreDefRace(MobRace::RUndead),
                "IgnoreDefRaceFormlessPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Formless, int!(value)),
                "IgnoreDefRaceUndeadPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::RUndead, int!(value)),
                "IgnoreDefRaceBrutePercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Brute, int!(value)),
                "IgnoreDefRacePlantPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Plant, int!(value)),
                "IgnoreDefRaceInsectPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Insect, int!(value)),
                "IgnoreDefRaceFishPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Fish, int!(value)),
                "IgnoreDefRaceDemonPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Demon, int!(value)),
                "IgnoreDefRaceDemiHumanPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::DemiHuman, int!(value)),
                "IgnoreDefRaceAngelPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Angel, int!(value)),
                "IgnoreDefRaceDragonPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Dragon, int!(value)),
                "IgnoreMDefRaceFormlessPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Formless, int!(value)),
                "IgnoreMDefRaceUndeadPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::RUndead, int!(value)),
                "IgnoreMDefRaceBrutePercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Brute, int!(value)),
                "IgnoreMDefRacePlantPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Plant, int!(value)),
                "IgnoreMDefRaceInsectPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Insect, int!(value)),
                "IgnoreMDefRaceFishPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Fish, int!(value)),
                "IgnoreMDefRaceDemonPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Demon, int!(value)),
                "IgnoreMDefRaceDemiHumanPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::DemiHuman, int!(value)),
                "IgnoreMDefRaceAngelPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Angel, int!(value)),
                "IgnoreMDefRaceDragonPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Dragon, int!(value)),
                "IgnoreMDefClassNormalPercentage" => BonusType::IgnoreMDefClassPercentage(MobClass::Normal, int!(value)),
                "IgnoreMDefClassBossPercentage" => BonusType::IgnoreMDefClassPercentage(MobClass::Boss, int!(value)),
                "IgnoreMDefClassGuardianPercentage" => BonusType::IgnoreMDefClassPercentage(MobClass::Guardian, int!(value)),
                "ResistanceRangeAttackPercentage" => BonusType::ResistanceRangeAttackPercentage(int!(value)),
                "DamageRangedAtkPercentage" => BonusType::DamageRangedAtkPercentage(int!(value)),
                "ResistanceMagicAttackPercentage" => BonusType::ResistanceMagicAttackPercentage(int!(value)),
                "MagicAttackReflectChancePercentage" => BonusType::MagicAttackReflectChancePercentage(int!(value)),
                "MeleeAttackReflectChancePercentage" => BonusType::PhysicalAttackReflectChancePercentage(int!(value)),
                "PhysicalAttackReflectChancePercentage" => BonusType::PhysicalAttackReflectChancePercentage(int!(value)),
                "SplashRadius" => BonusType::SplashRadius(int!(value)),
                "SpeedPercentage" => BonusType::SpeedPercentage(int!(value)),
                "EnableFullHpSpRecoverOnResurrect" => BonusType::EnableFullHpSpRecoverOnResurrect,
                "EnableSeeHidden" => BonusType::EnableSeeHidden,
                "EnableNoCancelCast" => BonusType::EnableNoCancelCast,
                "EnableNoGemstoneRequired" => BonusType::EnableNoGemstoneRequired,
                "EnableIgnoreSizeModifier" => BonusType::EnableIgnoreSizeModifier,
                "EnableNoKnockback" => BonusType::EnableNoKnockback,
                "EnableNoWalkDelay" => BonusType::EnableNoWalkDelay,
                "UnbreakableArmor" => BonusType::UnbreakableArmor,
                "UnbreakableShoulder" => BonusType::UnbreakableShoulder,
                "UnbreakableHelm" => BonusType::UnbreakableHelm,
                "UnbreakableShield" => BonusType::UnbreakableShield,
                "UnbreakableShoes" => BonusType::UnbreakableShoes,
                "UnbreakableWeapon" => BonusType::UnbreakableWeapon,
                "BreakSelfWeaponPercentage" => BonusType::BreakSelfWeaponPercentage(value_f32.unwrap()),
                "ResistancePhysicalAttackFromMobIdPercentage" => {
                    BonusType::ResistancePhysicalAttackFromMobIdPercentage(value.unwrap() as u32, int!(value2))
                }
                "DropChanceItemIdPercentage" => BonusType::DropChanceItemIdPercentage(value.unwrap() as u32, int!(value2)),
                "DropChanceJewelPercentage" => BonusType::DropChanceJewelPercentage(int!(value)),
                "DropChanceOrePercentage" => BonusType::DropChanceOrePercentage(int!(value)),
                "DropChanceRecoveryPercentage" => BonusType::DropChanceRecoveryPercentage(int!(value)),
                "DropChanceFoodPercentage" => BonusType::DropChanceFoodPercentage(int!(value)),
                "KnockbackWhenUsingSkillId" => BonusType::KnockbackWhenUsingSkillId(value.unwrap() as u32, int!(value2)),
                "GainExpWhenKillingRaceFormlessPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Formless, int!(value))
                }
                "GainExpWhenKillingRaceUndeadPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::RUndead, int!(value))
                }
                "GainExpWhenKillingRaceBrutePercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Brute, int!(value))
                }
                "GainExpWhenKillingRacePlantPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Plant, int!(value))
                }
                "GainExpWhenKillingRaceInsectPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Insect, int!(value))
                }
                "GainExpWhenKillingRaceFishPercentage" => BonusType::GainExpWhenKillingRacePercentage(MobRace::Fish, int!(value)),
                "GainExpWhenKillingRaceDemonPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Demon, int!(value))
                }
                "GainExpWhenKillingRaceDemiHumanPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::DemiHuman, int!(value))
                }
                "GainExpWhenKillingRaceAngelPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Angel, int!(value))
                }
                "GainExpWhenKillingRaceDragonPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Dragon, int!(value))
                }
                "GainZenyWhenKillingMonster" => BonusType::GainZenyWhenKillingMonster(int!(value), int!(value2)),
                // "zeny" => BonusType::zeny, chance
                "HpDrainWhenAttackingPercentage" => BonusType::HpDrainWhenAttackingPercentage(int!(value), int!(value2)),
                // hp "percentage" => BonusType::percentage, chance
                "SpDrainWhenAttackingPercentage" => BonusType::SpDrainWhenAttackingPercentage(int!(value), int!(value2)),
                "SpDrainPerHit" => BonusType::SpDrainPerHit(int!(value)),
                // sp "percentage" => BonusType::percentage, chance
                "SpDrainWhenAttackingRaceFormless" => BonusType::SpDrainWhenAttackingRace(MobRace::Formless, int!(value)),
                "SpDrainWhenAttackingRaceUndead" => BonusType::SpDrainWhenAttackingRace(MobRace::RUndead, int!(value)),
                "SpDrainWhenAttackingRaceBrute" => BonusType::SpDrainWhenAttackingRace(MobRace::Brute, int!(value)),
                "SpDrainWhenAttackingRacePlant" => BonusType::SpDrainWhenAttackingRace(MobRace::Plant, int!(value)),
                "SpDrainWhenAttackingRaceInsect" => BonusType::SpDrainWhenAttackingRace(MobRace::Insect, int!(value)),
                "SpDrainWhenAttackingRaceFish" => BonusType::SpDrainWhenAttackingRace(MobRace::Fish, int!(value)),
                "SpDrainWhenAttackingRaceDemon" => BonusType::SpDrainWhenAttackingRace(MobRace::Demon, int!(value)),
                "SpDrainWhenAttackingRaceDemiHuman" => BonusType::SpDrainWhenAttackingRace(MobRace::DemiHuman, int!(value)),
                "SpDrainWhenAttackingRaceAngel" => BonusType::SpDrainWhenAttackingRace(MobRace::Angel, int!(value)),
                "SpDrainWhenAttackingRaceDragon" => BonusType::SpDrainWhenAttackingRace(MobRace::Dragon, int!(value)),
                "SpDrainWhenKillingRaceFormless" => BonusType::SpDrainWhenKillingRace(MobRace::Formless, int!(value)),
                "SpDrainWhenKillingRaceUndead" => BonusType::SpDrainWhenKillingRace(MobRace::RUndead, int!(value)),
                "SpDrainWhenKillingRaceBrute" => BonusType::SpDrainWhenKillingRace(MobRace::Brute, int!(value)),
                "SpDrainWhenKillingRacePlant" => BonusType::SpDrainWhenKillingRace(MobRace::Plant, int!(value)),
                "SpDrainWhenKillingRaceInsect" => BonusType::SpDrainWhenKillingRace(MobRace::Insect, int!(value)),
                "SpDrainWhenKillingRaceFish" => BonusType::SpDrainWhenKillingRace(MobRace::Fish, int!(value)),
                "SpDrainWhenKillingRaceDemon" => BonusType::SpDrainWhenKillingRace(MobRace::Demon, int!(value)),
                "SpDrainWhenKillingRaceDemiHuman" => BonusType::SpDrainWhenKillingRace(MobRace::DemiHuman, int!(value)),
                "SpDrainWhenKillingRaceAngel" => BonusType::SpDrainWhenKillingRace(MobRace::Angel, int!(value)),
                "SpDrainWhenKillingRaceDragon" => BonusType::SpDrainWhenKillingRace(MobRace::Dragon, int!(value)),
                "VisionDistance" => BonusType::VisionDistance(int!(value)),
                "SpBurnOnTargetWhenAttackingPercentage" => {
                    BonusType::SpBurnOnTargetWhenAttackingPercentage(int!(value), int!(value2))
                }
                // "percentage" => BonusType::percentage, chance
                "HpLossEveryMs" => BonusType::HpLossEveryMs(int!(value), int!(value2)),
                //"amount" => BonusType::amount, every ms
                "HpRegenEveryMs" => BonusType::HpRegenEveryMs(int!(value), int!(value2)),
                //"amount" => BonusType::amount, every ms
                "SpLossEveryMs" => BonusType::SpLossEveryMs(int!(value), int!(value2)),
                //"amount" => BonusType::amount, every ms
                "SpRegenEveryMs" => BonusType::SpRegenEveryMs(int!(value), int!(value2)),
                //"amount" => BonusType::amount, every ms
                "SkillIdDamagePercentage" => BonusType::SkillIdDamagePercentage(
                    value.ok_or_else(|| serde::de::Error::custom("Empty value for SkillIdDamagePercentage"))? as u32,
                    int!(value2),
                ),
                "SkillIdSuccessPercentage" => BonusType::SkillIdSuccessPercentage(
                    value.ok_or_else(|| serde::de::Error::custom("Empty value for SkillIdSuccessPercentage"))? as u32,
                    Self::f32_value(value2, value2_f32, "SkillIdSuccessPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "AutospellSkillIdChancePercentage" => BonusType::AutospellSkillIdChancePercentage(
                    value.ok_or_else(|| serde::de::Error::custom("Empty value for AutospellSkillIdChancePercentage"))? as u32,
                    Self::f32_value(value2, value2_f32, "SkillIdSuccessPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "EnableSkill" => BonusType::EnableSkillId(value.unwrap() as u32, int!(value2)),
                "MasteryDamageUsingWeaponType" => {
                    BonusType::MasteryDamageUsingWeaponType(WeaponType::from_string(&value_str.unwrap()), int!(value2))
                }
                "DamageUsingElementPercentage" => {
                    BonusType::DamageUsingElementPercentage(Element::from_string(&value_str.unwrap()), int!(value2))
                }
                "AccuracyPercentage" => BonusType::AccuracyPercentage(int!(value)),
                "HpRecoveryMaxSpPercentage" => BonusType::HpRecoveryMaxSpPercentage(
                    Self::f32_value(value, value_f32, "HpRecoveryMaxSpPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "SpRecoveryMaxSpPercentage" => BonusType::SpRecoveryMaxSpPercentage(
                    Self::f32_value(value, value_f32, "SpRecoveryMaxSpPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                _ => Err(serde::de::Error::custom(format!("Bonus not found with name {}", bonus)))?,
            };
            return Ok(BonusTypeWrapper(bonus));
        }
        Err(serde::de::Error::missing_field("bonus"))
    }
}

impl BonusTypeWrapperVisitor {
    fn int_value<T: TryFrom<i32>>(value: Option<i32>, bonus: &str) -> Result<T, String> {
        let value = value.ok_or_else(|| format!("{}: missing value", bonus))?;
        T::try_from(value).map_err(|_| format!("{}: value {} out of range for {}", bonus, value, std::any::type_name::<T>()))
    }

    fn f32_value(value: Option<i32>, value_f32: Option<f32>, bonus: &str) -> Result<f32, String> {
        if let Some(val) = value_f32 {
            Ok(val)
        } else {
            value.map(|v| v as f32).ok_or_else(|| format!("not value found for {}", bonus))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<BonusTypeWrapper, serde_json::Error> {
        serde_json::from_str(json)
    }

    fn sc_value(json: &str) -> i32 {
        parse(json).unwrap().0.serialize_to_sc_data().1
    }

    #[test]
    fn wide_pct_atk_300_kept() {
        assert_eq!(sc_value(r#"{"bonus":"AtkPercentage","value":300}"#), 300);
    }

    #[test]
    fn wide_pct_all_widened_variants_kept() {
        let cases = [
            ("SpeedPercentage", 400),
            ("VitDefPercentage", 150),
            ("HpRegenFromItemPercentage", 200),
            ("SpRegenFromItemPercentage", 200),
        ];
        for (bonus, value) in cases {
            let json = format!(r#"{{"bonus":"{bonus}","value":{value}}}"#);
            assert_eq!(sc_value(&json), value, "{bonus}");
        }
    }

    #[test]
    fn wide_pct_i8_overflow_rejected() {
        let err = parse(r#"{"bonus":"Str","value":200}"#).unwrap_err().to_string();
        assert!(err.contains("Str") && err.contains("200"), "{err}");
    }

    #[test]
    fn wide_pct_i16_overflow_rejected() {
        let err = parse(r#"{"bonus":"SpeedPercentage","value":40000}"#).unwrap_err().to_string();
        assert!(err.contains("SpeedPercentage"), "{err}");
    }

    #[test]
    fn wide_pct_value2_overflow_rejected() {
        let result = parse(r#"{"bonus":"DamageUsingElementPercentage","value":"Water","value2":200}"#);
        assert!(result.is_err());
    }

    #[test]
    fn wide_pct_i8_bounds_accepted() {
        assert_eq!(sc_value(r#"{"bonus":"Str","value":127}"#), 127);
        assert_eq!(sc_value(r#"{"bonus":"Str","value":-128}"#), -128);
    }

    #[test]
    fn wide_pct_mastery_weapon_150_kept() {
        let json = r#"{"bonus":"MasteryDamageUsingWeaponType","value":"AllWeaponType","value2":150}"#;
        assert_eq!(parse(json).unwrap().0.serialize_to_sc_data().2, 150);
    }
}
