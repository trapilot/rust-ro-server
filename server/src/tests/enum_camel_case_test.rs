use configuration::bonus_type_wrapper::BonusTypeWrapper;
use models::enums::bonus::BonusType;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::effect_id::EffectId;
use models::enums::mob::MobGroup;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};

use crate::server::script::constant::load_constant;
use rathena_script_lang_interpreter::lang::value::Value;

#[test]
fn mob_group_rc2_gvg_maps_to_gvg() {
    let value = load_constant(&"RC2_GVG".to_string());

    assert_eq!(value, Some(Value::new_number(MobGroup::Gvg.value() as i32)));
}

#[test]
fn bonus_wrapper_parses_hp_regen_from_item_id() {
    let wrapper: BonusTypeWrapper =
        serde_json::from_str(r#"{"bonus": "HpRegenFromItemIDPercentage", "value": 513, "value2": 100}"#).unwrap();

    assert_eq!(wrapper.0, BonusType::HpRegenFromItemIdPercentage(513, 100));
    assert_eq!(wrapper.0.serialize_to_sc_data(), (43, 513, 100));
}

#[test]
fn effect_id_camel_roundtrip() {
    let magnum_break = EffectId::from_string("EF_MAGNUMBREAK");
    assert_eq!(magnum_break, EffectId::MagnumBreak);
    assert_eq!(magnum_break.value(), 17);
    assert_eq!(EffectId::from_string("EF_FROSTDIVER2"), EffectId::FrostDiver2);
    assert_eq!(EffectId::from_string("EF_READYPORTAL"), EffectId::ReadyPortal);

    let mut variants = 0;
    for value in 0..=2100usize {
        if let Ok(effect) = EffectId::try_from_value(value) {
            variants += 1;
            assert_eq!(effect.value(), value);
            assert_eq!(EffectId::from_string(effect.as_str()), effect);
        }
    }
    assert_eq!(variants, 823);
}

#[test]
fn client_effect_icon_camel_parse() {
    let icon = ClientEffectIcon::from_string_ignore_case("twohandquicken");

    assert_eq!(icon, ClientEffectIcon::TwoHandQuicken);
    assert_eq!(icon.value(), 2);
    assert_eq!(
        ClientEffectIcon::from_string_ignore_case("Enchantpoison"),
        ClientEffectIcon::EnchantPoison
    );
}
