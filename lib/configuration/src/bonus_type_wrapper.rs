use std::fmt::{Debug, Formatter};

use models::enums::bonus::BonusType;
use models::enums::element::Element;
use models::enums::mob::{MobClass, MobGroup, MobRace};
use models::enums::size::Size;
use models::enums::status::StatusEffect;
use models::enums::weapon::WeaponType;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};
use serde::de::{self, MapAccess, Visitor};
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

fn missing<E: de::Error>(bonus: &str, field: &str) -> E {
    E::custom(format!("bonus {bonus}: missing {field}"))
}

fn int<T: TryFrom<i32>, E: de::Error>(bonus: &str, field: &str, value: Option<i32>) -> Result<T, E> {
    let value = value.ok_or_else(|| missing::<E>(bonus, field))?;
    T::try_from(value).map_err(|_| {
        E::custom(format!(
            "bonus {bonus}: {field}={value} out of range for {}",
            std::any::type_name::<T>()
        ))
    })
}

fn str_value<'a, E: de::Error>(bonus: &str, field: &str, value: &'a Option<String>) -> Result<&'a str, E> {
    value.as_deref().ok_or_else(|| missing::<E>(bonus, field))
}

fn number_out_of_range<E: de::Error>(bonus: Option<&str>, field: &str, value: i64) -> E {
    E::custom(format!("bonus {}: {field}={value} out of range for i32", bonus.unwrap_or("?")))
}

struct BonusTypeWrapperVisitor;
impl<'de> Visitor<'de> for BonusTypeWrapperVisitor {
    type Value = BonusTypeWrapper;

    fn expecting(&self, formatter: &mut Formatter) -> std::fmt::Result {
        formatter.write_str("a bonus object with a \"bonus\" name")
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
                            value_f32 = val.as_f64().map(|v| v as f32);
                        } else if let Some(v) = val.as_i64() {
                            value = Some(i32::try_from(v).map_err(|_| number_out_of_range(bonus.as_deref(), "value", v))?);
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
                            value2_f32 = val.as_f64().map(|v| v as f32);
                        } else if let Some(v) = val.as_i64() {
                            value2 = Some(i32::try_from(v).map_err(|_| number_out_of_range(bonus.as_deref(), "value2", v))?);
                        }
                    }
                    Value::String(val) => _value2_str = Some(val),
                    _ => {}
                }
            }
        }
        if let Some(bonus) = bonus {
            // To add entry, copy from BonusType enum, then perform following replacements
            // ([A-z]*)\(([A-z0-9]+)\),
            // "$1" => BonusType::$1(int(&bonus, "value", value)? as $2),
            //
            // ([A-z]*)\(([A-z0-9]+), ([A-z0-9]+)\),
            // "$1" => BonusType::$1(int(&bonus, "value", value)? as $2, int(&bonus, "value2", value2)? as $3),
            //
            // ([A-z]+),
            // "$1" => BonusType::$1,
            let bonus = match bonus.as_str() {
                "Str" => BonusType::Str(int(&bonus, "value", value)?),
                "Agi" => BonusType::Agi(int(&bonus, "value", value)?),
                "Vit" => BonusType::Vit(int(&bonus, "value", value)?),
                "Int" => BonusType::Int(int(&bonus, "value", value)?),
                "Dex" => BonusType::Dex(int(&bonus, "value", value)?),
                "Luk" => BonusType::Luk(int(&bonus, "value", value)?),
                "AllStats" => BonusType::AllStats(int(&bonus, "value", value)?),
                "Hit" => BonusType::Hit(int(&bonus, "value", value)?),
                "HitPercentage" => BonusType::HitPercentage(int(&bonus, "value", value)?),
                "Flee" => BonusType::Flee(int(&bonus, "value", value)?),
                "Crit" => BonusType::Crit(Self::f32_value(value, value_f32, "Crit").map_err(|e| serde::de::Error::custom(e.as_str()))?),
                "PerfectDodge" => BonusType::PerfectDodge(int(&bonus, "value", value)?),
                "Aspd" => BonusType::Aspd(int(&bonus, "value", value)?),
                "AspdPercentage" => BonusType::AspdPercentage(
                    Self::f32_value(value, value_f32, "AspdPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "Maxhp" => BonusType::Maxhp(int(&bonus, "value", value)?),
                "Maxsp" => BonusType::Maxsp(int(&bonus, "value", value)?),
                "MaxhpPercentage" => BonusType::MaxhpPercentage(int(&bonus, "value", value)?),
                "MaxspPercentage" => BonusType::MaxspPercentage(int(&bonus, "value", value)?),
                "Atk" => BonusType::Atk(int(&bonus, "value", value)?),
                "Def" => BonusType::Def(int(&bonus, "value", value)?),
                "VitDefPercentage" => BonusType::VitDefPercentage(int(&bonus, "value", value)?),
                "DefPercentage" => BonusType::DefPercentage(int(&bonus, "value", value)?),
                "Mdef" => BonusType::Mdef(int(&bonus, "value", value)?),
                "Matk" => BonusType::Matk(int(&bonus, "value", value)?),
                "MatkBasedOnStaffPercentage" => BonusType::MatkBasedOnStaffPercentage(int(&bonus, "value", value)?),
                "MatkPercentage" => BonusType::MatkPercentage(int(&bonus, "value", value)?),
                "AtkPercentage" => BonusType::AtkPercentage(int(&bonus, "value", value)?),
                "AtkBaneAgainstRace" => BonusType::AtkBaneAgainstRace(
                    MobRace::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "PerfectHitPercentage" => BonusType::PerfectHitPercentage(int(&bonus, "value", value)?),
                "ElementWeapon" => BonusType::ElementWeapon(
                    Element::try_from_value(int::<usize, _>(&bonus, "value", value)?)
                        .map_err(|e| serde::de::Error::custom(format!("bonus {bonus}: {e}")))?,
                ),
                "ElementDefense" => BonusType::ElementDefense(
                    Element::try_from_value(int::<usize, _>(&bonus, "value", value)?)
                        .map_err(|e| serde::de::Error::custom(format!("bonus {bonus}: {e}")))?,
                ),
                "CriticalDamagePercentage" => BonusType::CriticalDamagePercentage(int(&bonus, "value", value)?),
                "CastTimePercentage" => BonusType::CastTimePercentage(int(&bonus, "value", value)?),
                "CastTimeWhenUsingSkillIdPercentage" => {
                    BonusType::CastTimeWhenUsingSkillIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "AfterCastDelayPercentage" => BonusType::AfterCastDelayPercentage(int(&bonus, "value", value)?),
                "NaturalHpRecoveryPercentage" => BonusType::NaturalHpRecoveryPercentage(int(&bonus, "value", value)?),
                "NaturalSpRecoveryPercentage" => BonusType::NaturalSpRecoveryPercentage(int(&bonus, "value", value)?),
                "HpRegenFromItemPercentage" => BonusType::HpRegenFromItemPercentage(int(&bonus, "value", value)?),
                "SpRegenFromItemPercentage" => BonusType::SpRegenFromItemPercentage(int(&bonus, "value", value)?),
                "HpRegenFromItemIDPercentage" => {
                    BonusType::HpRegenFromItemIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "HpRegenFromHerbPercentage" => BonusType::HpRegenFromHerbPercentage(int(&bonus, "value", value)?),
                "HpRegenFromFruitPercentage" => BonusType::HpRegenFromFruitPercentage(int(&bonus, "value", value)?),
                "HpRegenFromMeatPercentage" => BonusType::HpRegenFromMeatPercentage(int(&bonus, "value", value)?),
                "HpRegenFromCandyPercentage" => BonusType::HpRegenFromCandyPercentage(int(&bonus, "value", value)?),
                "HpRegenFromJuicePercentage" => BonusType::HpRegenFromJuicePercentage(int(&bonus, "value", value)?),
                "HpRegenFromFishPercentage" => BonusType::HpRegenFromFishPercentage(int(&bonus, "value", value)?),
                "HpRegenFromFoodPercentage" => BonusType::HpRegenFromFoodPercentage(int(&bonus, "value", value)?),
                "HpRegenFromPotionPercentage" => BonusType::HpRegenFromPotionPercentage(int(&bonus, "value", value)?),
                "GainHpWhenKillingEnemy" => BonusType::GainHpWhenKillingEnemy(int(&bonus, "value", value)?),
                "GainHpWhenKillingEnemyWithMagicAttack" => BonusType::GainHpWhenKillingEnemyWithMagicAttack(int(&bonus, "value", value)?),
                "GainSpWhenKillingEnemyWithMagicAttack" => BonusType::GainSpWhenKillingEnemyWithMagicAttack(int(&bonus, "value", value)?),
                "HpRegenFromSkillPercentage" => BonusType::HpRegenFromSkillPercentage(int(&bonus, "value", value)?),
                "DisableHpRegen" => BonusType::DisableHpRegen,
                "DisableSpRegen" => BonusType::DisableSpRegen,
                "GainSpWhenHittingEnemy" => BonusType::GainSpWhenHittingEnemy(int(&bonus, "value", value)?),
                "GainSpWhenKillingEnemy" => BonusType::GainSpWhenKillingEnemy(int(&bonus, "value", value)?),
                "SpConsumption" => BonusType::SpConsumption(int(&bonus, "value", value)?),
                "NormalAttackPercentage" => BonusType::NormalAttackPercentage(int(&bonus, "value", value)?),
                "PhysicalDamageAgainstSizeSmallPercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Small, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstSizeMediumPercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Medium, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstSizeLargePercentage" => {
                    BonusType::PhysicalDamageAgainstSizePercentage(Size::Large, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstSizeSmallPercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Small, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstSizeMediumPercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Medium, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstSizeLargePercentage" => {
                    BonusType::MagicalDamageAgainstSizePercentage(Size::Large, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRacePercentage" => BonusType::PhysicalDamageAgainstRacePercentage(
                    MobRace::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "PhysicalDamageAgainstRaceFormlessPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Formless, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceUndeadPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceBrutePercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Brute, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRacePlantPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Plant, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceInsectPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Insect, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceFishPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Fish, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceDemonPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Demon, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceDemiHumanPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceAngelPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Angel, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstRaceDragonPercentage" => {
                    BonusType::PhysicalDamageAgainstRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRacePercentage" => BonusType::MagicalDamageAgainstRacePercentage(
                    MobRace::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "MagicalDamageAgainstRaceFormlessPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Formless, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceUndeadPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceBrutePercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Brute, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRacePlantPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Plant, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceInsectPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Insect, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceFishPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Fish, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceDemonPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Demon, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceDemiHumanPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceAngelPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Angel, int(&bonus, "value", value)?)
                }
                "MagicalDamageAgainstRaceDragonPercentage" => {
                    BonusType::MagicalDamageAgainstRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementNeutralPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Neutral, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementWaterPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Water, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementEarthPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Earth, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementFirePercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Fire, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementWindPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Wind, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementPoisonPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Poison, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementHolyPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Holy, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementDarkPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Dark, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementGhostPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Ghost, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstElementUndeadPercentage" => {
                    BonusType::PhysicalDamageAgainstElementPercentage(Element::Undead, int(&bonus, "value", value)?)
                }
                "DamageAgainstMobGroupGoblinPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Goblin, int(&bonus, "value", value)?)
                }
                "DamageAgainstMobGroupKoboldPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Kobold, int(&bonus, "value", value)?)
                }
                "DamageAgainstMobGroupOrcPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Orc, int(&bonus, "value", value)?)
                }
                "DamageAgainstMobGroupGolemPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Golem, int(&bonus, "value", value)?)
                }
                "DamageAgainstMobGroupGuardianPercentage" => {
                    BonusType::DamageAgainstMobGroupPercentage(MobGroup::Guardian, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceFormlessPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Formless, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceUndeadPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceBrutePercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Brute, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRacePlantPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Plant, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceInsectPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Insect, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceFishPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Fish, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceDemonPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Demon, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceDemiHumanPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceAngelPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Angel, int(&bonus, "value", value)?)
                }
                "CriticalAgainstRaceDragonPercentage" => {
                    BonusType::CriticalAgainstRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?)
                }
                "ChanceToInflictStatusOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    f32::from(int::<i16, _>(&bonus, "value2", value2)?),
                ),
                "ChanceToInflictStatusPoisonOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Poisoned,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStunOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Stun,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusFreezeOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Freeze,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusCurseOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Curse,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBlindOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Blind,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSleepOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Sleep,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSilenceOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Silence,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBurningOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Burning,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusChaosOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Chaos,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBleedingOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Bleeding,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStoneOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Stone,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusWeaponBreakOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::WeaponBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusArmorBreakOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::ArmorBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Coma,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackOnBossClassPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(
                    MobClass::Boss,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackOnNormalClassPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(
                        MobClass::Normal,
                        f32::from(int::<i16, _>(&bonus, "value", value)?),
                    )
                }
                "ChanceToInflictStatusComaOnAttackOnGuardianClassPercentage" => {
                    BonusType::ChanceToInflictStatusComaOnAttackOnClassPercentage(
                        MobClass::Guardian,
                        f32::from(int::<i16, _>(&bonus, "value", value)?),
                    )
                }
                "ChanceToInflictStatusComaOnAttackOnRacePercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    Self::f32_value(value2, value2_f32, "ChanceToInflictStatusComaOnAttackOnRacePercentage")
                        .map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "ChanceToInflictStatusComaOnAttackRaceFormlessPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Formless,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceUndeadPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::RUndead,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceBrutePercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Brute,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRacePlantPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Plant,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceInsectPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Insect,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceFishPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Fish,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceDemonPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Demon,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceDemiHumanPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::DemiHuman,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceAngelPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Angel,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaOnAttackRaceDragonPercentage" => BonusType::ChanceToInflictStatusComaOnAttackOnRacePercentage(
                    MobRace::Dragon,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    Self::f32_value(value2, value2_f32, "ChanceToInflictStatusToSelfOnAttackPercentage")
                        .map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "ChanceToInflictStatusPoisonToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Poisoned,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStunToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Stun,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusFreezeToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Freeze,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusCurseToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Curse,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBlindToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Blind,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSleepToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Sleep,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSilenceToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Silence,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBurningToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Burning,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusChaosToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Chaos,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBleedingToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Bleeding,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStoneToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::Stone,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusWeaponBreakToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::WeaponBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusArmorBreakToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(
                    StatusEffect::ArmorBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusComaToSelfOnAttackPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Coma,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusPoisonWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Poisoned,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStunWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Stun,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusFreezeWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Freeze,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusCurseWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Curse,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBlindWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Blind,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSleepWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Sleep,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusSilenceWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Silence,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBurningWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Burning,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusChaosWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Chaos,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusBleedingWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Bleeding,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusStoneWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Stone,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusWeaponBreakWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::WeaponBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusArmorBreakWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::ArmorBreak,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ChanceToInflictStatusToPartyOnAttackPercentage" => BonusType::ChanceToInflictStatusToPartyOnAttackPercentage(
                    StatusEffect::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    f32::from(int::<i16, _>(&bonus, "value2", value2)?),
                ),
                "ChanceToInflictStatusComaWhenHitPercentage" => BonusType::ChanceToInflictStatusOnAttackPercentage(
                    StatusEffect::Coma,
                    f32::from(int::<i16, _>(&bonus, "value", value)?),
                ),
                "ResistanceToStatusPercentage" => BonusType::ResistanceToStatusPercentage(
                    StatusEffect::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    f32::from(int::<i8, _>(&bonus, "value2", value2)?),
                ),
                "ResistanceToStatusPoisonPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Poisoned, f32::from(int::<i8, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusStunPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusFreezePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Freeze, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusCursePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Curse, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusBurningPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Burning, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusBlindPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Blind, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusSleepPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Sleep, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusSilencePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Silence, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusChaosPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Chaos, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusBleedingPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Bleeding, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusStonePercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::Stone, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusWeaponBreakPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::WeaponBreak, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "ResistanceToStatusArmorBreakPercentage" => {
                    BonusType::ResistanceToStatusPercentage(StatusEffect::ArmorBreak, f32::from(int::<i16, _>(&bonus, "value", value)?))
                }
                "BreakArmorPercentage" => BonusType::BreakArmorPercentage(
                    Self::f32_value(value, value_f32, "BreakArmorPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "BreakWeaponPercentage" => BonusType::BreakWeaponPercentage(int(&bonus, "value", value)?),
                "ClassChangePercentageOnHit" => BonusType::ClassChangePercentageOnHit(int(&bonus, "value", value)?),
                "LongRangeCriticalChance" => BonusType::LongRangeCriticalChance(int(&bonus, "value", value)?),
                // Only when attacking with ranged weapon
                "IncreaseDamageAgainstClassBossBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Boss),
                "IncreaseDamageAgainstClassNormalBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Normal),
                "IncreaseDamageAgainstClassGuardianBaseOnDef" => BonusType::IncreaseDamageAgainstClassBaseOnDef(MobClass::Guardian),
                "PhysicalDamageAgainstClassBossPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Boss, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstClassNormalPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Normal, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstClassGuardianPercentage" => {
                    BonusType::PhysicalDamageAgainstClassPercentage(MobClass::Guardian, int(&bonus, "value", value)?)
                }
                "PhysicalDamageAgainstMobIdPercentage" => {
                    BonusType::PhysicalDamageAgainstMobIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "ResistanceDamageFromClassBossPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Boss, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromClassNormalPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Normal, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromClassGuardianPercentage" => {
                    BonusType::ResistanceDamageFromClassPercentage(MobClass::Guardian, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementPercentage" => BonusType::ResistanceDamageFromElementPercentage(
                    Element::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "ResistanceDamageFromElementNeutralPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Neutral, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementWaterPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Water, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementEarthPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Earth, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementFirePercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Fire, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementWindPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Wind, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementPoisonPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Poison, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementHolyPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Holy, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementDarkPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Dark, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementGhostPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Ghost, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromElementUndeadPercentage" => {
                    BonusType::ResistanceDamageFromElementPercentage(Element::Undead, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRacePercentage" => BonusType::ResistanceDamageFromRacePercentage(
                    MobRace::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "ResistanceDamageFromRaceFormlessPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Formless, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceUndeadPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceBrutePercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Brute, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRacePlantPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Plant, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceInsectPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Insect, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceFishPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Fish, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceDemonPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Demon, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceDemiHumanPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceAngelPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Angel, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromRaceDragonPercentage" => {
                    BonusType::ResistanceDamageFromRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromSizeSmallPercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Small, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromSizeMediumPercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Medium, int(&bonus, "value", value)?)
                }
                "ResistanceDamageFromSizeLargePercentage" => {
                    BonusType::ResistanceDamageFromSizePercentage(Size::Large, int(&bonus, "value", value)?)
                }

                "NullifyAttackChancePercentage" => BonusType::NullifyAttackChancePercentage(int(&bonus, "value", value)?),
                "PhysicalAttackBlockChancePercentage" => BonusType::PhysicalAttackBlockChancePercentage(int(&bonus, "value", value)?),

                "SkillDelayIncDecPercentage" => BonusType::SkillDelayIncDecPercentage(int(&bonus, "value", value)?),
                "DoubleAttackChancePercentage" => BonusType::DoubleAttackChancePercentage(int(&bonus, "value", value)?),
                "HealSkillPercentage" => BonusType::HealSkillPercentage(int(&bonus, "value", value)?),
                "HealSkillIdPercentage" => BonusType::HealSkillIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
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
                "IgnoreDefRaceFormlessPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Formless, int(&bonus, "value", value)?),
                "IgnoreDefRaceUndeadPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?),
                "IgnoreDefRaceBrutePercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Brute, int(&bonus, "value", value)?),
                "IgnoreDefRacePlantPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Plant, int(&bonus, "value", value)?),
                "IgnoreDefRaceInsectPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Insect, int(&bonus, "value", value)?),
                "IgnoreDefRaceFishPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Fish, int(&bonus, "value", value)?),
                "IgnoreDefRaceDemonPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Demon, int(&bonus, "value", value)?),
                "IgnoreDefRaceDemiHumanPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?),
                "IgnoreDefRaceAngelPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Angel, int(&bonus, "value", value)?),
                "IgnoreDefRaceDragonPercentage" => BonusType::IgnoreDefRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?),
                "IgnoreMDefRaceFormlessPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Formless, int(&bonus, "value", value)?),
                "IgnoreMDefRaceUndeadPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?),
                "IgnoreMDefRaceBrutePercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Brute, int(&bonus, "value", value)?),
                "IgnoreMDefRacePlantPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Plant, int(&bonus, "value", value)?),
                "IgnoreMDefRaceInsectPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Insect, int(&bonus, "value", value)?),
                "IgnoreMDefRaceFishPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Fish, int(&bonus, "value", value)?),
                "IgnoreMDefRaceDemonPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Demon, int(&bonus, "value", value)?),
                "IgnoreMDefRaceDemiHumanPercentage" => {
                    BonusType::IgnoreMDefRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "IgnoreMDefRaceAngelPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Angel, int(&bonus, "value", value)?),
                "IgnoreMDefRaceDragonPercentage" => BonusType::IgnoreMDefRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?),
                "IgnoreMDefClassNormalPercentage" => BonusType::IgnoreMDefClassPercentage(MobClass::Normal, int(&bonus, "value", value)?),
                "IgnoreMDefClassBossPercentage" => BonusType::IgnoreMDefClassPercentage(MobClass::Boss, int(&bonus, "value", value)?),
                "IgnoreMDefClassGuardianPercentage" => {
                    BonusType::IgnoreMDefClassPercentage(MobClass::Guardian, int(&bonus, "value", value)?)
                }
                "ResistanceRangeAttackPercentage" => BonusType::ResistanceRangeAttackPercentage(int(&bonus, "value", value)?),
                "DamageRangedAtkPercentage" => BonusType::DamageRangedAtkPercentage(int(&bonus, "value", value)?),
                "ResistanceMagicAttackPercentage" => BonusType::ResistanceMagicAttackPercentage(int(&bonus, "value", value)?),
                "MagicAttackReflectChancePercentage" => BonusType::MagicAttackReflectChancePercentage(int(&bonus, "value", value)?),
                "MeleeAttackReflectChancePercentage" => BonusType::PhysicalAttackReflectChancePercentage(int(&bonus, "value", value)?),
                "PhysicalAttackReflectChancePercentage" => BonusType::PhysicalAttackReflectChancePercentage(int(&bonus, "value", value)?),
                "SplashRadius" => BonusType::SplashRadius(int(&bonus, "value", value)?),
                "SpeedPercentage" => BonusType::SpeedPercentage(int(&bonus, "value", value)?),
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
                "BreakSelfWeaponPercentage" => BonusType::BreakSelfWeaponPercentage(value_f32.ok_or_else(|| missing(&bonus, "value"))?),
                "ResistancePhysicalAttackFromMobIdPercentage" => {
                    BonusType::ResistancePhysicalAttackFromMobIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "DropChanceItemIdPercentage" => {
                    BonusType::DropChanceItemIdPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "DropChanceJewelPercentage" => BonusType::DropChanceJewelPercentage(int(&bonus, "value", value)?),
                "DropChanceOrePercentage" => BonusType::DropChanceOrePercentage(int(&bonus, "value", value)?),
                "DropChanceRecoveryPercentage" => BonusType::DropChanceRecoveryPercentage(int(&bonus, "value", value)?),
                "DropChanceFoodPercentage" => BonusType::DropChanceFoodPercentage(int(&bonus, "value", value)?),
                "KnockbackWhenUsingSkillId" => {
                    BonusType::KnockbackWhenUsingSkillId(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "GainExpWhenKillingRaceFormlessPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Formless, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceUndeadPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::RUndead, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceBrutePercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Brute, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRacePlantPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Plant, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceInsectPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Insect, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceFishPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Fish, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceDemonPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Demon, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceDemiHumanPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceAngelPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Angel, int(&bonus, "value", value)?)
                }
                "GainExpWhenKillingRaceDragonPercentage" => {
                    BonusType::GainExpWhenKillingRacePercentage(MobRace::Dragon, int(&bonus, "value", value)?)
                }
                "GainZenyWhenKillingMonster" => {
                    BonusType::GainZenyWhenKillingMonster(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                // "zeny" => BonusType::zeny, chance
                "HpDrainWhenAttackingPercentage" => {
                    BonusType::HpDrainWhenAttackingPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                // hp "percentage" => BonusType::percentage, chance
                "SpDrainWhenAttackingPercentage" => {
                    BonusType::SpDrainWhenAttackingPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "SpDrainPerHit" => BonusType::SpDrainPerHit(int(&bonus, "value", value)?),
                // sp "percentage" => BonusType::percentage, chance
                "SpDrainWhenAttackingRaceFormless" => BonusType::SpDrainWhenAttackingRace(MobRace::Formless, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceUndead" => BonusType::SpDrainWhenAttackingRace(MobRace::RUndead, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceBrute" => BonusType::SpDrainWhenAttackingRace(MobRace::Brute, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRacePlant" => BonusType::SpDrainWhenAttackingRace(MobRace::Plant, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceInsect" => BonusType::SpDrainWhenAttackingRace(MobRace::Insect, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceFish" => BonusType::SpDrainWhenAttackingRace(MobRace::Fish, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceDemon" => BonusType::SpDrainWhenAttackingRace(MobRace::Demon, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceDemiHuman" => {
                    BonusType::SpDrainWhenAttackingRace(MobRace::DemiHuman, int(&bonus, "value", value)?)
                }
                "SpDrainWhenAttackingRaceAngel" => BonusType::SpDrainWhenAttackingRace(MobRace::Angel, int(&bonus, "value", value)?),
                "SpDrainWhenAttackingRaceDragon" => BonusType::SpDrainWhenAttackingRace(MobRace::Dragon, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceFormless" => BonusType::SpDrainWhenKillingRace(MobRace::Formless, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceUndead" => BonusType::SpDrainWhenKillingRace(MobRace::RUndead, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceBrute" => BonusType::SpDrainWhenKillingRace(MobRace::Brute, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRacePlant" => BonusType::SpDrainWhenKillingRace(MobRace::Plant, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceInsect" => BonusType::SpDrainWhenKillingRace(MobRace::Insect, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceFish" => BonusType::SpDrainWhenKillingRace(MobRace::Fish, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceDemon" => BonusType::SpDrainWhenKillingRace(MobRace::Demon, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceDemiHuman" => BonusType::SpDrainWhenKillingRace(MobRace::DemiHuman, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceAngel" => BonusType::SpDrainWhenKillingRace(MobRace::Angel, int(&bonus, "value", value)?),
                "SpDrainWhenKillingRaceDragon" => BonusType::SpDrainWhenKillingRace(MobRace::Dragon, int(&bonus, "value", value)?),
                "VisionDistance" => BonusType::VisionDistance(int(&bonus, "value", value)?),
                "SpBurnOnTargetWhenAttackingPercentage" => {
                    BonusType::SpBurnOnTargetWhenAttackingPercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                // "percentage" => BonusType::percentage, chance
                "HpLossEveryMs" => BonusType::HpLossEveryMs(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
                //"amount" => BonusType::amount, every ms
                "HpRegenEveryMs" => BonusType::HpRegenEveryMs(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
                //"amount" => BonusType::amount, every ms
                "SpLossEveryMs" => BonusType::SpLossEveryMs(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
                //"amount" => BonusType::amount, every ms
                "SpRegenEveryMs" => BonusType::SpRegenEveryMs(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
                //"amount" => BonusType::amount, every ms
                "SkillIdDamagePercentage" => {
                    BonusType::SkillIdDamagePercentage(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?)
                }
                "SkillIdSuccessPercentage" => BonusType::SkillIdSuccessPercentage(
                    int(&bonus, "value", value)?,
                    Self::f32_value(value2, value2_f32, "SkillIdSuccessPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "AutospellSkillIdChancePercentage" => BonusType::AutospellSkillIdChancePercentage(
                    int(&bonus, "value", value)?,
                    Self::f32_value(value2, value2_f32, "SkillIdSuccessPercentage").map_err(|e| serde::de::Error::custom(e.as_str()))?,
                ),
                "EnableSkill" => BonusType::EnableSkillId(int(&bonus, "value", value)?, int(&bonus, "value2", value2)?),
                "MasteryDamageUsingWeaponType" => BonusType::MasteryDamageUsingWeaponType(
                    WeaponType::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "DamageUsingElementPercentage" => BonusType::DamageUsingElementPercentage(
                    Element::try_from_string(str_value(&bonus, "value", &value_str)?).map_err(serde::de::Error::custom)?,
                    int(&bonus, "value2", value2)?,
                ),
                "AccuracyPercentage" => BonusType::AccuracyPercentage(int(&bonus, "value", value)?),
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
    fn f32_value(value: Option<i32>, value_f32: Option<f32>, bonus: &str) -> Result<f32, String> {
        if let Some(val) = value_f32 {
            Ok(val)
        } else {
            let v = value.ok_or_else(|| format!("not value found for {}", bonus))?;
            i16::try_from(v)
                .map(f32::from)
                .map_err(|_| format!("bonus {bonus}: value={v} out of range for i16"))
        }
    }
}

#[cfg(test)]
mod tests {
    use models::enums::bonus::BonusType;

    use super::BonusTypeWrapper;
    use crate::configuration::Config;

    fn parse(json: &str) -> Result<BonusType, String> {
        serde_json::from_str::<BonusTypeWrapper>(json)
            .map(|wrapper| wrapper.0)
            .map_err(|e| e.to_string())
    }

    fn sc_data(json: &str) -> (i32, i32, i32) {
        parse(json).expect("valid bonus").serialize_to_sc_data()
    }

    #[test]
    fn bonus_atk_percentage_above_i8_keeps_value() {
        assert_eq!(sc_data(r#"{"bonus":"AtkPercentage","value":150}"#), (29, 150, 0));
    }

    #[test]
    fn widened_bonuses_keep_value() {
        assert_eq!(sc_data(r#"{"bonus":"SpeedPercentage","value":200}"#), (109, 200, 0));
        assert_eq!(sc_data(r#"{"bonus":"HpRegenFromItemPercentage","value":200}"#), (41, 200, 0));
        assert_eq!(sc_data(r#"{"bonus":"SpRegenFromItemPercentage","value":200}"#), (42, 200, 0));
        assert_eq!(sc_data(r#"{"bonus":"VitDefPercentage","value":150}"#), (23, 150, 0));
        let mastery = parse(r#"{"bonus":"MasteryDamageUsingWeaponType","value":"Dagger","value2":175}"#).expect("valid bonus");
        assert_eq!(mastery.serialize_to_sc_data().2, 175);
    }

    #[test]
    fn out_of_range_bonus_value_is_error() {
        let error = parse(r#"{"bonus":"Str","value":300}"#).expect_err("300 does not fit Str");
        assert!(error.contains("Str") && error.contains("300"), "error was: {error}");
    }

    #[test]
    fn missing_bonus_value_is_error() {
        let error = parse(r#"{"bonus":"Str"}"#).expect_err("Str without value");
        assert!(error.contains("Str") && error.contains("value"), "error was: {error}");
    }

    #[test]
    fn unknown_element_value_is_error() {
        let error = parse(r#"{"bonus":"ElementWeapon","value":99}"#).expect_err("element 99 does not exist");
        assert!(error.contains("ElementWeapon"), "error was: {error}");
    }

    #[test]
    fn skill_json_bonuses_load_without_truncation() {
        let skills = Config::load_skills_config("../..").expect("skill.json loads");

        let edp = skills.values().find(|skill| skill.name == "ASC_EDP").expect("ASC_EDP exists");
        let edp_level_5 = edp
            .bonus_to_self()
            .iter()
            .find(|bonus| bonus.level == Some(5) && matches!(bonus.value.0, BonusType::AtkPercentage(_)))
            .expect("EDP level 5 AtkPercentage");
        assert_eq!(edp_level_5.value.0.serialize_to_sc_data(), (29, 300, 0));
    }
}
