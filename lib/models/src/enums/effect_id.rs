// Auto-generated from rathena `e_special_effects` (src/map/script.hpp).
#![allow(dead_code, clippy::enum_clike_unportable_variant)]

use crate::enums::*;
use crate::enums::skill_enums::SkillEnum;

#[derive(WithNumberValue, WithStringValue, Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum EffectId {
    /// `EF_HIT1`
    #[value_string = "EF_HIT1"]
    #[value = 0]
    Hit1,
    /// `EF_HIT2`
    #[value_string = "EF_HIT2"]
    Hit2,
    /// `EF_HIT3`
    #[value_string = "EF_HIT3"]
    Hit3,
    /// `EF_HIT4`
    #[value_string = "EF_HIT4"]
    Hit4,
    /// `EF_HIT5`
    #[value_string = "EF_HIT5"]
    Hit5,
    /// `EF_HIT6`
    #[value_string = "EF_HIT6"]
    Hit6,
    /// `EF_ENTRY`
    #[value_string = "EF_ENTRY"]
    Entry,
    /// `EF_EXIT`
    #[value_string = "EF_EXIT"]
    Exit,
    /// `EF_WARP`
    #[value_string = "EF_WARP"]
    Warp,
    /// `EF_ENHANCE`
    #[value_string = "EF_ENHANCE"]
    Enhance,
    /// `EF_COIN`
    #[value_string = "EF_COIN"]
    Coin,
    /// `EF_ENDURE`
    #[value_string = "EF_ENDURE"]
    Endure,
    /// `EF_BEGINSPELL`
    #[value_string = "EF_BEGINSPELL"]
    BeginSpell,
    /// `EF_GLASSWALL`
    #[value_string = "EF_GLASSWALL"]
    GlassWall,
    /// `EF_HEALSP`
    #[value_string = "EF_HEALSP"]
    HealSp,
    /// `EF_SOULSTRIKE`
    #[value_string = "EF_SOULSTRIKE"]
    SoulStrike,
    /// `EF_BASH`
    #[value_string = "EF_BASH"]
    Bash,
    /// `EF_MAGNUMBREAK`
    #[value_string = "EF_MAGNUMBREAK"]
    MagnumBreak,
    /// `EF_STEAL`
    #[value_string = "EF_STEAL"]
    Steal,
    /// `EF_HIDING`
    #[value_string = "EF_HIDING"]
    Hiding,
    /// `EF_PATTACK`
    #[value_string = "EF_PATTACK"]
    PAttack,
    /// `EF_DETOXICATION`
    #[value_string = "EF_DETOXICATION"]
    Detoxication,
    /// `EF_SIGHT`
    #[value_string = "EF_SIGHT"]
    Sight,
    /// `EF_STONECURSE`
    #[value_string = "EF_STONECURSE"]
    StoneCurse,
    /// `EF_FIREBALL`
    #[value_string = "EF_FIREBALL"]
    FireBall,
    /// `EF_FIREWALL`
    #[value_string = "EF_FIREWALL"]
    FireWall,
    /// `EF_ICEARROW`
    #[value_string = "EF_ICEARROW"]
    IceArrow,
    /// `EF_FROSTDIVER`
    #[value_string = "EF_FROSTDIVER"]
    FrostDiver,
    /// `EF_FROSTDIVER2`
    #[value_string = "EF_FROSTDIVER2"]
    FrostDiver2,
    /// `EF_LIGHTBOLT`
    #[value_string = "EF_LIGHTBOLT"]
    LightBolt,
    /// `EF_THUNDERSTORM`
    #[value_string = "EF_THUNDERSTORM"]
    ThunderStorm,
    /// `EF_FIREARROW`
    #[value_string = "EF_FIREARROW"]
    FireArrow,
    /// `EF_NAPALMBEAT`
    #[value_string = "EF_NAPALMBEAT"]
    NapalmBeat,
    /// `EF_RUWACH`
    #[value_string = "EF_RUWACH"]
    Ruwach,
    /// `EF_TELEPORTATION`
    #[value_string = "EF_TELEPORTATION"]
    Teleportation,
    /// `EF_READYPORTAL`
    #[value_string = "EF_READYPORTAL"]
    ReadyPortal,
    /// `EF_PORTAL`
    #[value_string = "EF_PORTAL"]
    Portal,
    /// `EF_INCAGILITY`
    #[value_string = "EF_INCAGILITY"]
    IncAgility,
    /// `EF_DECAGILITY`
    #[value_string = "EF_DECAGILITY"]
    DecAgility,
    /// `EF_AQUA`
    #[value_string = "EF_AQUA"]
    Aqua,
    /// `EF_SIGNUM`
    #[value_string = "EF_SIGNUM"]
    Signum,
    /// `EF_ANGELUS`
    #[value_string = "EF_ANGELUS"]
    Angelus,
    /// `EF_BLESSING`
    #[value_string = "EF_BLESSING"]
    Blessing,
    /// `EF_INCAGIDEX`
    #[value_string = "EF_INCAGIDEX"]
    IncAgiDex,
    /// `EF_SMOKE`
    #[value_string = "EF_SMOKE"]
    Smoke,
    /// `EF_FIREFLY`
    #[value_string = "EF_FIREFLY"]
    Firefly,
    /// `EF_SANDWIND`
    #[value_string = "EF_SANDWIND"]
    SandWind,
    /// `EF_TORCH`
    #[value_string = "EF_TORCH"]
    Torch,
    /// `EF_SPRAYPOND`
    #[value_string = "EF_SPRAYPOND"]
    SprayPond,
    /// `EF_FIREHIT`
    #[value_string = "EF_FIREHIT"]
    FireHit,
    /// `EF_FIRESPLASHHIT`
    #[value_string = "EF_FIRESPLASHHIT"]
    FireSplashHit,
    /// `EF_COLDHIT`
    #[value_string = "EF_COLDHIT"]
    ColdHit,
    /// `EF_WINDHIT`
    #[value_string = "EF_WINDHIT"]
    WindHit,
    /// `EF_POISONHIT`
    #[value_string = "EF_POISONHIT"]
    PoisonHit,
    /// `EF_BEGINSPELL2`
    #[value_string = "EF_BEGINSPELL2"]
    BeginSpell2,
    /// `EF_BEGINSPELL3`
    #[value_string = "EF_BEGINSPELL3"]
    BeginSpell3,
    /// `EF_BEGINSPELL4`
    #[value_string = "EF_BEGINSPELL4"]
    BeginSpell4,
    /// `EF_BEGINSPELL5`
    #[value_string = "EF_BEGINSPELL5"]
    BeginSpell5,
    /// `EF_BEGINSPELL6`
    #[value_string = "EF_BEGINSPELL6"]
    BeginSpell6,
    /// `EF_BEGINSPELL7`
    #[value_string = "EF_BEGINSPELL7"]
    BeginSpell7,
    /// `EF_LOCKON`
    #[value_string = "EF_LOCKON"]
    LockOn,
    /// `EF_WARPZONE`
    #[value_string = "EF_WARPZONE"]
    WarpZone,
    /// `EF_SIGHTRASHER`
    #[value_string = "EF_SIGHTRASHER"]
    SightRasher,
    /// `EF_BARRIER`
    #[value_string = "EF_BARRIER"]
    Barrier,
    /// `EF_ARROWSHOT`
    #[value_string = "EF_ARROWSHOT"]
    ArrowShot,
    /// `EF_INVENOM`
    #[value_string = "EF_INVENOM"]
    Invenom,
    /// `EF_CURE`
    #[value_string = "EF_CURE"]
    Cure,
    /// `EF_PROVOKE`
    #[value_string = "EF_PROVOKE"]
    Provoke,
    /// `EF_MVP`
    #[value_string = "EF_MVP"]
    Mvp,
    /// `EF_SKIDTRAP`
    #[value_string = "EF_SKIDTRAP"]
    SkidTrap,
    /// `EF_BRANDISHSPEAR`
    #[value_string = "EF_BRANDISHSPEAR"]
    BrandishSpear,
    /// `EF_CONE`
    #[value_string = "EF_CONE"]
    Cone,
    /// `EF_SPHERE`
    #[value_string = "EF_SPHERE"]
    Sphere,
    /// `EF_BOWLINGBASH`
    #[value_string = "EF_BOWLINGBASH"]
    BowlingBash,
    /// `EF_ICEWALL`
    #[value_string = "EF_ICEWALL"]
    IceWall,
    /// `EF_GLORIA`
    #[value_string = "EF_GLORIA"]
    Gloria,
    /// `EF_MAGNIFICAT`
    #[value_string = "EF_MAGNIFICAT"]
    Magnificat,
    /// `EF_RESURRECTION`
    #[value_string = "EF_RESURRECTION"]
    Resurrection,
    /// `EF_RECOVERY`
    #[value_string = "EF_RECOVERY"]
    Recovery,
    /// `EF_EARTHSPIKE`
    #[value_string = "EF_EARTHSPIKE"]
    EarthSpike,
    /// `EF_SPEARBMR`
    #[value_string = "EF_SPEARBMR"]
    SpearBmr,
    /// `EF_PIERCE`
    #[value_string = "EF_PIERCE"]
    Pierce,
    /// `EF_TURNUNDEAD`
    #[value_string = "EF_TURNUNDEAD"]
    TurnUndead,
    /// `EF_SANCTUARY`
    #[value_string = "EF_SANCTUARY"]
    Sanctuary,
    /// `EF_IMPOSITIO`
    #[value_string = "EF_IMPOSITIO"]
    Impositio,
    /// `EF_LEXAETERNA`
    #[value_string = "EF_LEXAETERNA"]
    LexAeterna,
    /// `EF_ASPERSIO`
    #[value_string = "EF_ASPERSIO"]
    Aspersio,
    /// `EF_LEXDIVINA`
    #[value_string = "EF_LEXDIVINA"]
    LexDivina,
    /// `EF_SUFFRAGIUM`
    #[value_string = "EF_SUFFRAGIUM"]
    Suffragium,
    /// `EF_STORMGUST`
    #[value_string = "EF_STORMGUST"]
    StormGust,
    /// `EF_LORD`
    #[value_string = "EF_LORD"]
    Lord,
    /// `EF_BENEDICTIO`
    #[value_string = "EF_BENEDICTIO"]
    Benedictio,
    /// `EF_METEORSTORM`
    #[value_string = "EF_METEORSTORM"]
    MeteorStorm,
    /// `EF_YUFITEL`
    #[value_string = "EF_YUFITEL"]
    Yufitel,
    /// `EF_YUFITELHIT`
    #[value_string = "EF_YUFITELHIT"]
    Yufitelhit,
    /// `EF_QUAGMIRE`
    #[value_string = "EF_QUAGMIRE"]
    Quagmire,
    /// `EF_FIREPILLAR`
    #[value_string = "EF_FIREPILLAR"]
    FirePillar,
    /// `EF_FIREPILLARBOMB`
    #[value_string = "EF_FIREPILLARBOMB"]
    FirePillarBomb,
    /// `EF_HASTEUP`
    #[value_string = "EF_HASTEUP"]
    HasteUp,
    /// `EF_FLASHER`
    #[value_string = "EF_FLASHER"]
    Flasher,
    /// `EF_REMOVETRAP`
    #[value_string = "EF_REMOVETRAP"]
    RemoveTrap,
    /// `EF_REPAIRWEAPON`
    #[value_string = "EF_REPAIRWEAPON"]
    RepairWeapon,
    /// `EF_CRASHEARTH`
    #[value_string = "EF_CRASHEARTH"]
    CrashEarth,
    /// `EF_PERFECTION`
    #[value_string = "EF_PERFECTION"]
    Perfection,
    /// `EF_MAXPOWER`
    #[value_string = "EF_MAXPOWER"]
    MaxPower,
    /// `EF_BLASTMINE`
    #[value_string = "EF_BLASTMINE"]
    BlastMine,
    /// `EF_BLASTMINEBOMB`
    #[value_string = "EF_BLASTMINEBOMB"]
    BlastMineBomb,
    /// `EF_CLAYMORE`
    #[value_string = "EF_CLAYMORE"]
    Claymore,
    /// `EF_FREEZING`
    #[value_string = "EF_FREEZING"]
    Freezing,
    /// `EF_BUBBLE`
    #[value_string = "EF_BUBBLE"]
    Bubble,
    /// `EF_GASPUSH`
    #[value_string = "EF_GASPUSH"]
    GasPush,
    /// `EF_SPRINGTRAP`
    #[value_string = "EF_SPRINGTRAP"]
    SpringTrap,
    /// `EF_KYRIE`
    #[value_string = "EF_KYRIE"]
    Kyrie,
    /// `EF_MAGNUS`
    #[value_string = "EF_MAGNUS"]
    Magnus,
    /// `EF_BOTTOM`
    #[value_string = "EF_BOTTOM"]
    Bottom,
    /// `EF_BLITZBEAT`
    #[value_string = "EF_BLITZBEAT"]
    BlitzBeat,
    /// `EF_WATERBALL`
    #[value_string = "EF_WATERBALL"]
    WaterBall,
    /// `EF_WATERBALL2`
    #[value_string = "EF_WATERBALL2"]
    WaterBall2,
    /// `EF_FIREIVY`
    #[value_string = "EF_FIREIVY"]
    FireIvy,
    /// `EF_DETECTING`
    #[value_string = "EF_DETECTING"]
    Detecting,
    /// `EF_CLOAKING`
    #[value_string = "EF_CLOAKING"]
    Cloaking,
    /// `EF_SONICBLOW`
    #[value_string = "EF_SONICBLOW"]
    SonicBlow,
    /// `EF_SONICBLOWHIT`
    #[value_string = "EF_SONICBLOWHIT"]
    SonicBlowHit,
    /// `EF_GRIMTOOTH`
    #[value_string = "EF_GRIMTOOTH"]
    Grimtooth,
    /// `EF_VENOMDUST`
    #[value_string = "EF_VENOMDUST"]
    VenomDust,
    /// `EF_ENCHANTPOISON`
    #[value_string = "EF_ENCHANTPOISON"]
    EnchantPoison,
    /// `EF_POISONREACT`
    #[value_string = "EF_POISONREACT"]
    PoisonReact,
    /// `EF_POISONREACT2`
    #[value_string = "EF_POISONREACT2"]
    PoisonReact2,
    /// `EF_OVERTHRUST`
    #[value_string = "EF_OVERTHRUST"]
    OverThrust,
    /// `EF_SPLASHER`
    #[value_string = "EF_SPLASHER"]
    Splasher,
    /// `EF_TWOHANDQUICKEN`
    #[value_string = "EF_TWOHANDQUICKEN"]
    TwoHandQuicken,
    /// `EF_AUTOCOUNTER`
    #[value_string = "EF_AUTOCOUNTER"]
    AutoCounter,
    /// `EF_GRIMTOOTHATK`
    #[value_string = "EF_GRIMTOOTHATK"]
    GrimtoothAtk,
    /// `EF_FREEZE`
    #[value_string = "EF_FREEZE"]
    Freeze,
    /// `EF_FREEZED`
    #[value_string = "EF_FREEZED"]
    Freezed,
    /// `EF_ICECRASH`
    #[value_string = "EF_ICECRASH"]
    IceCrash,
    /// `EF_SLOWPOISON`
    #[value_string = "EF_SLOWPOISON"]
    SlowPoison,
    /// `EF_BOTTOM2`
    #[value_string = "EF_BOTTOM2"]
    Bottom2,
    /// `EF_FIREPILLARON`
    #[value_string = "EF_FIREPILLARON"]
    FirePillarOn,
    /// `EF_SANDMAN`
    #[value_string = "EF_SANDMAN"]
    Sandman,
    /// `EF_REVIVE`
    #[value_string = "EF_REVIVE"]
    Revive,
    /// `EF_PNEUMA`
    #[value_string = "EF_PNEUMA"]
    Pneuma,
    /// `EF_HEAVENSDRIVE`
    #[value_string = "EF_HEAVENSDRIVE"]
    HeavensDrive,
    /// `EF_SONICBLOW2`
    #[value_string = "EF_SONICBLOW2"]
    SonicBlow2,
    /// `EF_BRANDISH2`
    #[value_string = "EF_BRANDISH2"]
    Brandish2,
    /// `EF_SHOCKWAVE`
    #[value_string = "EF_SHOCKWAVE"]
    ShockWave,
    /// `EF_SHOCKWAVEHIT`
    #[value_string = "EF_SHOCKWAVEHIT"]
    ShockWaveHit,
    /// `EF_EARTHHIT`
    #[value_string = "EF_EARTHHIT"]
    EarthHit,
    /// `EF_PIERCESELF`
    #[value_string = "EF_PIERCESELF"]
    PierceSelf,
    /// `EF_BOWLINGSELF`
    #[value_string = "EF_BOWLINGSELF"]
    BowlingSelf,
    /// `EF_SPEARSTABSELF`
    #[value_string = "EF_SPEARSTABSELF"]
    SpearStabSelf,
    /// `EF_SPEARBMRSELF`
    #[value_string = "EF_SPEARBMRSELF"]
    SpearBmrSelf,
    /// `EF_HOLYHIT`
    #[value_string = "EF_HOLYHIT"]
    HolyHit,
    /// `EF_CONCENTRATION`
    #[value_string = "EF_CONCENTRATION"]
    Concentration,
    /// `EF_REFINEOK`
    #[value_string = "EF_REFINEOK"]
    RefineOk,
    /// `EF_REFINEFAIL`
    #[value_string = "EF_REFINEFAIL"]
    RefineFail,
    /// `EF_JOBCHANGE`
    #[value_string = "EF_JOBCHANGE"]
    JobChange,
    /// `EF_LVUP`
    #[value_string = "EF_LVUP"]
    LvUp,
    /// `EF_JOBLVUP`
    #[value_string = "EF_JOBLVUP"]
    JobLvUp,
    /// `EF_TOPRANK`
    #[value_string = "EF_TOPRANK"]
    TopRank,
    /// `EF_PARTY`
    #[value_string = "EF_PARTY"]
    Party,
    /// `EF_RAIN`
    #[value_string = "EF_RAIN"]
    Rain,
    /// `EF_SNOW`
    #[value_string = "EF_SNOW"]
    Snow,
    /// `EF_SAKURA`
    #[value_string = "EF_SAKURA"]
    Sakura,
    /// `EF_STATUS_STATE`
    #[value_string = "EF_STATUS_STATE"]
    StatusState,
    /// `EF_BANJJAKII`
    #[value_string = "EF_BANJJAKII"]
    Banjjakii,
    /// `EF_MAKEBLUR`
    #[value_string = "EF_MAKEBLUR"]
    MakeBlur,
    /// `EF_TAMINGSUCCESS`
    #[value_string = "EF_TAMINGSUCCESS"]
    TamingSuccess,
    /// `EF_TAMINGFAILED`
    #[value_string = "EF_TAMINGFAILED"]
    TamingFailed,
    /// `EF_ENERGYCOAT`
    #[value_string = "EF_ENERGYCOAT"]
    EnergyCoat,
    /// `EF_CARTREVOLUTION`
    #[value_string = "EF_CARTREVOLUTION"]
    CartRevolution,
    /// `EF_VENOMDUST2`
    #[value_string = "EF_VENOMDUST2"]
    VenomDust2,
    /// `EF_CHANGEDARK`
    #[value_string = "EF_CHANGEDARK"]
    ChangeDark,
    /// `EF_CHANGEFIRE`
    #[value_string = "EF_CHANGEFIRE"]
    ChangeFire,
    /// `EF_CHANGECOLD`
    #[value_string = "EF_CHANGECOLD"]
    ChangeCold,
    /// `EF_CHANGEWIND`
    #[value_string = "EF_CHANGEWIND"]
    ChangeWind,
    /// `EF_CHANGEFLAME`
    #[value_string = "EF_CHANGEFLAME"]
    ChangeFlame,
    /// `EF_CHANGEEARTH`
    #[value_string = "EF_CHANGEEARTH"]
    ChangeEarth,
    /// `EF_CHAINGEHOLY`
    #[value_string = "EF_CHAINGEHOLY"]
    Chaingeholy,
    /// `EF_CHANGEPOISON`
    #[value_string = "EF_CHANGEPOISON"]
    ChangePoison,
    /// `EF_HITDARK`
    #[value_string = "EF_HITDARK"]
    HitDark,
    /// `EF_MENTALBREAK`
    #[value_string = "EF_MENTALBREAK"]
    MentalBreak,
    /// `EF_MAGICALATTHIT`
    #[value_string = "EF_MAGICALATTHIT"]
    MagicalAttHit,
    /// `EF_SUI_EXPLOSION`
    #[value_string = "EF_SUI_EXPLOSION"]
    SuiExplosion,
    /// `EF_DARKATTACK`
    #[value_string = "EF_DARKATTACK"]
    DarkAttack,
    /// `EF_SUICIDE`
    #[value_string = "EF_SUICIDE"]
    Suicide,
    /// `EF_COMBOATTACK1`
    #[value_string = "EF_COMBOATTACK1"]
    ComboAttack1,
    /// `EF_COMBOATTACK2`
    #[value_string = "EF_COMBOATTACK2"]
    ComboAttack2,
    /// `EF_COMBOATTACK3`
    #[value_string = "EF_COMBOATTACK3"]
    ComboAttack3,
    /// `EF_COMBOATTACK4`
    #[value_string = "EF_COMBOATTACK4"]
    ComboAttack4,
    /// `EF_COMBOATTACK5`
    #[value_string = "EF_COMBOATTACK5"]
    ComboAttack5,
    /// `EF_GUIDEDATTACK`
    #[value_string = "EF_GUIDEDATTACK"]
    GuidedAttack,
    /// `EF_POISONATTACK`
    #[value_string = "EF_POISONATTACK"]
    PoisonAttack,
    /// `EF_SILENCEATTACK`
    #[value_string = "EF_SILENCEATTACK"]
    SilenceAttack,
    /// `EF_STUNATTACK`
    #[value_string = "EF_STUNATTACK"]
    StunAttack,
    /// `EF_PETRIFYATTACK`
    #[value_string = "EF_PETRIFYATTACK"]
    PetrifyAttack,
    /// `EF_CURSEATTACK`
    #[value_string = "EF_CURSEATTACK"]
    CurseAttack,
    /// `EF_SLEEPATTACK`
    #[value_string = "EF_SLEEPATTACK"]
    SleepAttack,
    /// `EF_TELEKHIT`
    #[value_string = "EF_TELEKHIT"]
    Telekhit,
    /// `EF_PONG`
    #[value_string = "EF_PONG"]
    Pong,
    /// `EF_LEVEL99`
    #[value_string = "EF_LEVEL99"]
    Level99,
    /// `EF_LEVEL99_2`
    #[value_string = "EF_LEVEL99_2"]
    Level992,
    /// `EF_LEVEL99_3`
    #[value_string = "EF_LEVEL99_3"]
    Level993,
    /// `EF_GUMGANG`
    #[value_string = "EF_GUMGANG"]
    GumGang,
    /// `EF_POTION1`
    #[value_string = "EF_POTION1"]
    Potion1,
    /// `EF_POTION2`
    #[value_string = "EF_POTION2"]
    Potion2,
    /// `EF_POTION3`
    #[value_string = "EF_POTION3"]
    Potion3,
    /// `EF_POTION4`
    #[value_string = "EF_POTION4"]
    Potion4,
    /// `EF_POTION5`
    #[value_string = "EF_POTION5"]
    Potion5,
    /// `EF_POTION6`
    #[value_string = "EF_POTION6"]
    Potion6,
    /// `EF_POTION7`
    #[value_string = "EF_POTION7"]
    Potion7,
    /// `EF_POTION8`
    #[value_string = "EF_POTION8"]
    Potion8,
    /// `EF_DARKBREATH`
    #[value_string = "EF_DARKBREATH"]
    DarkBreath,
    /// `EF_DEFFENDER`
    #[value_string = "EF_DEFFENDER"]
    Deffender,
    /// `EF_KEEPING`
    #[value_string = "EF_KEEPING"]
    Keeping,
    /// `EF_SUMMONSLAVE`
    #[value_string = "EF_SUMMONSLAVE"]
    SummonSlave,
    /// `EF_BLOODDRAIN`
    #[value_string = "EF_BLOODDRAIN"]
    BloodDrain,
    /// `EF_ENERGYDRAIN`
    #[value_string = "EF_ENERGYDRAIN"]
    EnergyDrain,
    /// `EF_POTION_CON`
    #[value_string = "EF_POTION_CON"]
    PotionCon,
    /// `EF_POTION_`
    #[value_string = "EF_POTION_"]
    Potion,
    /// `EF_POTION_BERSERK`
    #[value_string = "EF_POTION_BERSERK"]
    PotionBerserk,
    /// `EF_POTIONPILLAR`
    #[value_string = "EF_POTIONPILLAR"]
    PotionPillar,
    /// `EF_DEFENDER`
    #[value_string = "EF_DEFENDER"]
    Defender,
    /// `EF_GANBANTEIN`
    #[value_string = "EF_GANBANTEIN"]
    Ganbantein,
    /// `EF_WIND`
    #[value_string = "EF_WIND"]
    Wind,
    /// `EF_VOLCANO`
    #[value_string = "EF_VOLCANO"]
    Volcano,
    /// `EF_GRANDCROSS`
    #[value_string = "EF_GRANDCROSS"]
    GrandCross,
    /// `EF_INTIMIDATE`
    #[value_string = "EF_INTIMIDATE"]
    Intimidate,
    /// `EF_CHOOKGI`
    #[value_string = "EF_CHOOKGI"]
    Chookgi,
    /// `EF_CLOUD`
    #[value_string = "EF_CLOUD"]
    Cloud,
    /// `EF_CLOUD2`
    #[value_string = "EF_CLOUD2"]
    Cloud2,
    /// `EF_MAPPILLAR`
    #[value_string = "EF_MAPPILLAR"]
    MapPillar,
    /// `EF_LINELINK`
    #[value_string = "EF_LINELINK"]
    LineLink,
    /// `EF_CLOUD3`
    #[value_string = "EF_CLOUD3"]
    Cloud3,
    /// `EF_SPELLBREAKER`
    #[value_string = "EF_SPELLBREAKER"]
    SpellBreaker,
    /// `EF_DISPELL`
    #[value_string = "EF_DISPELL"]
    Dispell,
    /// `EF_DELUGE`
    #[value_string = "EF_DELUGE"]
    Deluge,
    /// `EF_VIOLENTGALE`
    #[value_string = "EF_VIOLENTGALE"]
    ViolentGale,
    /// `EF_LANDPROTECTOR`
    #[value_string = "EF_LANDPROTECTOR"]
    LandProtector,
    /// `EF_BOTTOM_VO`
    #[value_string = "EF_BOTTOM_VO"]
    BottomVo,
    /// `EF_BOTTOM_DE`
    #[value_string = "EF_BOTTOM_DE"]
    BottomDe,
    /// `EF_BOTTOM_VI`
    #[value_string = "EF_BOTTOM_VI"]
    BottomVi,
    /// `EF_BOTTOM_LA`
    #[value_string = "EF_BOTTOM_LA"]
    BottomLa,
    /// `EF_FASTMOVE`
    #[value_string = "EF_FASTMOVE"]
    FastMove,
    /// `EF_MAGICROD`
    #[value_string = "EF_MAGICROD"]
    MagicRod,
    /// `EF_HOLYCROSS`
    #[value_string = "EF_HOLYCROSS"]
    HolyCross,
    /// `EF_SHIELDCHARGE`
    #[value_string = "EF_SHIELDCHARGE"]
    ShieldCharge,
    /// `EF_MAPPILLAR2`
    #[value_string = "EF_MAPPILLAR2"]
    MapPillar2,
    /// `EF_PROVIDENCE`
    #[value_string = "EF_PROVIDENCE"]
    Providence,
    /// `EF_SHIELDBOOMERANG`
    #[value_string = "EF_SHIELDBOOMERANG"]
    ShieldBoomerang,
    /// `EF_SPEARQUICKEN`
    #[value_string = "EF_SPEARQUICKEN"]
    SpearQuicken,
    /// `EF_DEVOTION`
    #[value_string = "EF_DEVOTION"]
    Devotion,
    /// `EF_REFLECTSHIELD`
    #[value_string = "EF_REFLECTSHIELD"]
    ReflectShield,
    /// `EF_ABSORBSPIRITS`
    #[value_string = "EF_ABSORBSPIRITS"]
    AbsorbSpirits,
    /// `EF_STEELBODY`
    #[value_string = "EF_STEELBODY"]
    SteelBody,
    /// `EF_FLAMELAUNCHER`
    #[value_string = "EF_FLAMELAUNCHER"]
    FlameLauncher,
    /// `EF_FROSTWEAPON`
    #[value_string = "EF_FROSTWEAPON"]
    FrostWeapon,
    /// `EF_LIGHTNINGLOADER`
    #[value_string = "EF_LIGHTNINGLOADER"]
    LightningLoader,
    /// `EF_SEISMICWEAPON`
    #[value_string = "EF_SEISMICWEAPON"]
    SeismicWeapon,
    /// `EF_MAPPILLAR3`
    #[value_string = "EF_MAPPILLAR3"]
    MapPillar3,
    /// `EF_MAPPILLAR4`
    #[value_string = "EF_MAPPILLAR4"]
    MapPillar4,
    /// `EF_GUMGANG2`
    #[value_string = "EF_GUMGANG2"]
    GumGang2,
    /// `EF_TEIHIT1`
    #[value_string = "EF_TEIHIT1"]
    TeiHit1,
    /// `EF_GUMGANG3`
    #[value_string = "EF_GUMGANG3"]
    GumGang3,
    /// `EF_TEIHIT2`
    #[value_string = "EF_TEIHIT2"]
    TeiHit2,
    /// `EF_TANJI`
    #[value_string = "EF_TANJI"]
    Tanji,
    /// `EF_TEIHIT1X`
    #[value_string = "EF_TEIHIT1X"]
    TeiHit1x,
    /// `EF_CHIMTO`
    #[value_string = "EF_CHIMTO"]
    Chimto,
    /// `EF_STEALCOIN`
    #[value_string = "EF_STEALCOIN"]
    StealCoin,
    /// `EF_STRIPWEAPON`
    #[value_string = "EF_STRIPWEAPON"]
    StripWeapon,
    /// `EF_STRIPSHIELD`
    #[value_string = "EF_STRIPSHIELD"]
    StripShield,
    /// `EF_STRIPARMOR`
    #[value_string = "EF_STRIPARMOR"]
    StripArmor,
    /// `EF_STRIPHELM`
    #[value_string = "EF_STRIPHELM"]
    StripHelm,
    /// `EF_CHAINCOMBO`
    #[value_string = "EF_CHAINCOMBO"]
    ChainCombo,
    /// `EF_RG_COIN`
    #[value_string = "EF_RG_COIN"]
    RgCoin,
    /// `EF_BACKSTAP`
    #[value_string = "EF_BACKSTAP"]
    BackStap,
    /// `EF_TEIHIT3`
    #[value_string = "EF_TEIHIT3"]
    TeiHit3,
    /// `EF_BOTTOM_DISSONANCE`
    #[value_string = "EF_BOTTOM_DISSONANCE"]
    BottomDissonance,
    /// `EF_BOTTOM_LULLABY`
    #[value_string = "EF_BOTTOM_LULLABY"]
    BottomLullaby,
    /// `EF_BOTTOM_RICHMANKIM`
    #[value_string = "EF_BOTTOM_RICHMANKIM"]
    BottomRichManKim,
    /// `EF_BOTTOM_ETERNALCHAOS`
    #[value_string = "EF_BOTTOM_ETERNALCHAOS"]
    BottomEternalChaos,
    /// `EF_BOTTOM_DRUMBATTLEFIELD`
    #[value_string = "EF_BOTTOM_DRUMBATTLEFIELD"]
    BottomDrumBattlefield,
    /// `EF_BOTTOM_RINGNIBELUNGEN`
    #[value_string = "EF_BOTTOM_RINGNIBELUNGEN"]
    BottomRingnibelungen,
    /// `EF_BOTTOM_ROKISWEIL`
    #[value_string = "EF_BOTTOM_ROKISWEIL"]
    BottomRokisweil,
    /// `EF_BOTTOM_INTOABYSS`
    #[value_string = "EF_BOTTOM_INTOABYSS"]
    BottomIntoAbyss,
    /// `EF_BOTTOM_SIEGFRIED`
    #[value_string = "EF_BOTTOM_SIEGFRIED"]
    BottomSiegfried,
    /// `EF_BOTTOM_WHISTLE`
    #[value_string = "EF_BOTTOM_WHISTLE"]
    BottomWhistle,
    /// `EF_BOTTOM_ASSASSINCROSS`
    #[value_string = "EF_BOTTOM_ASSASSINCROSS"]
    BottomAssassinCross,
    /// `EF_BOTTOM_POEMBRAGI`
    #[value_string = "EF_BOTTOM_POEMBRAGI"]
    BottomPoemBragi,
    /// `EF_BOTTOM_APPLEIDUN`
    #[value_string = "EF_BOTTOM_APPLEIDUN"]
    BottomAppleIdun,
    /// `EF_BOTTOM_UGLYDANCE`
    #[value_string = "EF_BOTTOM_UGLYDANCE"]
    BottomUglyDance,
    /// `EF_BOTTOM_HUMMING`
    #[value_string = "EF_BOTTOM_HUMMING"]
    BottomHumming,
    /// `EF_BOTTOM_DONTFORGETME`
    #[value_string = "EF_BOTTOM_DONTFORGETME"]
    BottomDontForgetMe,
    /// `EF_BOTTOM_FORTUNEKISS`
    #[value_string = "EF_BOTTOM_FORTUNEKISS"]
    BottomFortuneKiss,
    /// `EF_BOTTOM_SERVICEFORYOU`
    #[value_string = "EF_BOTTOM_SERVICEFORYOU"]
    BottomServiceForYou,
    /// `EF_TALK_FROSTJOKE`
    #[value_string = "EF_TALK_FROSTJOKE"]
    TalkFrostJoke,
    /// `EF_TALK_SCREAM`
    #[value_string = "EF_TALK_SCREAM"]
    TalkScream,
    /// `EF_POKJUK`
    #[value_string = "EF_POKJUK"]
    Pokjuk,
    /// `EF_THROWITEM`
    #[value_string = "EF_THROWITEM"]
    ThrowItem,
    /// `EF_THROWITEM2`
    #[value_string = "EF_THROWITEM2"]
    ThrowItem2,
    /// `EF_CHEMICALPROTECTION`
    #[value_string = "EF_CHEMICALPROTECTION"]
    ChemicalProtection,
    /// `EF_POKJUK_SOUND`
    #[value_string = "EF_POKJUK_SOUND"]
    PokjukSound,
    /// `EF_DEMONSTRATION`
    #[value_string = "EF_DEMONSTRATION"]
    Demonstration,
    /// `EF_CHEMICAL2`
    #[value_string = "EF_CHEMICAL2"]
    Chemical2,
    /// `EF_TELEPORTATION2`
    #[value_string = "EF_TELEPORTATION2"]
    Teleportation2,
    /// `EF_PHARMACY_OK`
    #[value_string = "EF_PHARMACY_OK"]
    PharmacyOk,
    /// `EF_PHARMACY_FAIL`
    #[value_string = "EF_PHARMACY_FAIL"]
    PharmacyFail,
    /// `EF_FORESTLIGHT`
    #[value_string = "EF_FORESTLIGHT"]
    ForestLight,
    /// `EF_THROWITEM3`
    #[value_string = "EF_THROWITEM3"]
    ThrowItem3,
    /// `EF_FIRSTAID`
    #[value_string = "EF_FIRSTAID"]
    FirstAid,
    /// `EF_SPRINKLESAND`
    #[value_string = "EF_SPRINKLESAND"]
    SprinkleSand,
    /// `EF_LOUD`
    #[value_string = "EF_LOUD"]
    Loud,
    /// `EF_HEAL`
    #[value_string = "EF_HEAL"]
    Heal,
    /// `EF_HEAL2`
    #[value_string = "EF_HEAL2"]
    Heal2,
    /// `EF_EXIT2`
    #[value_string = "EF_EXIT2"]
    Exit2,
    /// `EF_GLASSWALL2`
    #[value_string = "EF_GLASSWALL2"]
    GlassWall2,
    /// `EF_READYPORTAL2`
    #[value_string = "EF_READYPORTAL2"]
    ReadyPortal2,
    /// `EF_PORTAL2`
    #[value_string = "EF_PORTAL2"]
    Portal2,
    /// `EF_BOTTOM_MAG`
    #[value_string = "EF_BOTTOM_MAG"]
    BottomMag,
    /// `EF_BOTTOM_SANC`
    #[value_string = "EF_BOTTOM_SANC"]
    BottomSanc,
    /// `EF_HEAL3`
    #[value_string = "EF_HEAL3"]
    Heal3,
    /// `EF_WARPZONE2`
    #[value_string = "EF_WARPZONE2"]
    WarpZone2,
    /// `EF_FORESTLIGHT2`
    #[value_string = "EF_FORESTLIGHT2"]
    ForestLight2,
    /// `EF_FORESTLIGHT3`
    #[value_string = "EF_FORESTLIGHT3"]
    ForestLight3,
    /// `EF_FORESTLIGHT4`
    #[value_string = "EF_FORESTLIGHT4"]
    ForestLight4,
    /// `EF_HEAL4`
    #[value_string = "EF_HEAL4"]
    Heal4,
    /// `EF_FOOT`
    #[value_string = "EF_FOOT"]
    Foot,
    /// `EF_FOOT2`
    #[value_string = "EF_FOOT2"]
    Foot2,
    /// `EF_BEGINASURA`
    #[value_string = "EF_BEGINASURA"]
    BeginAsura,
    /// `EF_TRIPLEATTACK`
    #[value_string = "EF_TRIPLEATTACK"]
    TripleAttack,
    /// `EF_HITLINE`
    #[value_string = "EF_HITLINE"]
    HitLine,
    /// `EF_HPTIME`
    #[value_string = "EF_HPTIME"]
    HpTime,
    /// `EF_SPTIME`
    #[value_string = "EF_SPTIME"]
    SpTime,
    /// `EF_MAPLE`
    #[value_string = "EF_MAPLE"]
    Maple,
    /// `EF_BLIND`
    #[value_string = "EF_BLIND"]
    Blind,
    /// `EF_POISON`
    #[value_string = "EF_POISON"]
    Poison,
    /// `EF_GUARD`
    #[value_string = "EF_GUARD"]
    Guard,
    /// `EF_JOBLVUP50`
    #[value_string = "EF_JOBLVUP50"]
    JobLvUp50,
    /// `EF_ANGEL2`
    #[value_string = "EF_ANGEL2"]
    Angel2,
    /// `EF_MAGNUM2`
    #[value_string = "EF_MAGNUM2"]
    Magnum2,
    /// `EF_CALLZONE`
    #[value_string = "EF_CALLZONE"]
    CallZone,
    /// `EF_PORTAL3`
    #[value_string = "EF_PORTAL3"]
    Portal3,
    /// `EF_COUPLECASTING`
    #[value_string = "EF_COUPLECASTING"]
    CoupleCasting,
    /// `EF_HEARTCASTING`
    #[value_string = "EF_HEARTCASTING"]
    HeartCasting,
    /// `EF_ENTRY2`
    #[value_string = "EF_ENTRY2"]
    Entry2,
    /// `EF_SAINTWING`
    #[value_string = "EF_SAINTWING"]
    SaintWing,
    /// `EF_SPHEREWIND`
    #[value_string = "EF_SPHEREWIND"]
    SphereWind,
    /// `EF_COLORPAPER`
    #[value_string = "EF_COLORPAPER"]
    ColorPaper,
    /// `EF_LIGHTSPHERE`
    #[value_string = "EF_LIGHTSPHERE"]
    LightSphere,
    /// `EF_WATERFALL`
    #[value_string = "EF_WATERFALL"]
    Waterfall,
    /// `EF_WATERFALL_90`
    #[value_string = "EF_WATERFALL_90"]
    Waterfall90,
    /// `EF_WATERFALL_SMALL`
    #[value_string = "EF_WATERFALL_SMALL"]
    WaterfallSmall,
    /// `EF_WATERFALL_SMALL_90`
    #[value_string = "EF_WATERFALL_SMALL_90"]
    WaterfallSmall90,
    /// `EF_WATERFALL_T2`
    #[value_string = "EF_WATERFALL_T2"]
    WaterfallT2,
    /// `EF_WATERFALL_T2_90`
    #[value_string = "EF_WATERFALL_T2_90"]
    WaterfallT290,
    /// `EF_WATERFALL_SMALL_T2`
    #[value_string = "EF_WATERFALL_SMALL_T2"]
    WaterfallSmallT2,
    /// `EF_WATERFALL_SMALL_T2_90`
    #[value_string = "EF_WATERFALL_SMALL_T2_90"]
    WaterfallSmallT290,
    /// `EF_MINI_TETRIS`
    #[value_string = "EF_MINI_TETRIS"]
    MiniTetris,
    /// `EF_GHOST`
    #[value_string = "EF_GHOST"]
    Ghost,
    /// `EF_BAT`
    #[value_string = "EF_BAT"]
    Bat,
    /// `EF_BAT2`
    #[value_string = "EF_BAT2"]
    Bat2,
    /// `EF_SOULBREAKER`
    #[value_string = "EF_SOULBREAKER"]
    SoulBreaker,
    /// `EF_LEVEL99_4`
    #[value_string = "EF_LEVEL99_4"]
    Level994,
    /// `EF_VALLENTINE`
    #[value_string = "EF_VALLENTINE"]
    Vallentine,
    /// `EF_VALLENTINE2`
    #[value_string = "EF_VALLENTINE2"]
    Vallentine2,
    /// `EF_PRESSURE`
    #[value_string = "EF_PRESSURE"]
    Pressure,
    /// `EF_BASH3D`
    #[value_string = "EF_BASH3D"]
    Bash3d,
    /// `EF_AURABLADE`
    #[value_string = "EF_AURABLADE"]
    AuraBlade,
    /// `EF_REDBODY`
    #[value_string = "EF_REDBODY"]
    RedBody,
    /// `EF_LKCONCENTRATION`
    #[value_string = "EF_LKCONCENTRATION"]
    LkConcentration,
    /// `EF_BOTTOM_GOSPEL`
    #[value_string = "EF_BOTTOM_GOSPEL"]
    BottomGospel,
    /// `EF_ANGEL`
    #[value_string = "EF_ANGEL"]
    Angel,
    /// `EF_DEVIL`
    #[value_string = "EF_DEVIL"]
    Devil,
    /// `EF_DRAGONSMOKE`
    #[value_string = "EF_DRAGONSMOKE"]
    DragonSmoke,
    /// `EF_BOTTOM_BASILICA`
    #[value_string = "EF_BOTTOM_BASILICA"]
    BottomBasilica,
    /// `EF_ASSUMPTIO`
    #[value_string = "EF_ASSUMPTIO"]
    Assumptio,
    /// `EF_HITLINE2`
    #[value_string = "EF_HITLINE2"]
    HitLine2,
    /// `EF_BASH3D2`
    #[value_string = "EF_BASH3D2"]
    Bash3d2,
    /// `EF_ENERGYDRAIN2`
    #[value_string = "EF_ENERGYDRAIN2"]
    EnergyDrain2,
    /// `EF_TRANSBLUEBODY`
    #[value_string = "EF_TRANSBLUEBODY"]
    TransBlueBody,
    /// `EF_MAGICCRASHER`
    #[value_string = "EF_MAGICCRASHER"]
    MagicCrasher,
    /// `EF_LIGHTSPHERE2`
    #[value_string = "EF_LIGHTSPHERE2"]
    LightSphere2,
    /// `EF_LIGHTBLADE`
    #[value_string = "EF_LIGHTBLADE"]
    LightBlade,
    /// `EF_ENERGYDRAIN3`
    #[value_string = "EF_ENERGYDRAIN3"]
    EnergyDrain3,
    /// `EF_LINELINK2`
    #[value_string = "EF_LINELINK2"]
    LineLink2,
    /// `EF_LINKLIGHT`
    #[value_string = "EF_LINKLIGHT"]
    LinkLight,
    /// `EF_TRUESIGHT`
    #[value_string = "EF_TRUESIGHT"]
    TrueSight,
    /// `EF_FALCONASSAULT`
    #[value_string = "EF_FALCONASSAULT"]
    FalconAssault,
    /// `EF_TRIPLEATTACK2`
    #[value_string = "EF_TRIPLEATTACK2"]
    TripleAttack2,
    /// `EF_PORTAL4`
    #[value_string = "EF_PORTAL4"]
    Portal4,
    /// `EF_MELTDOWN`
    #[value_string = "EF_MELTDOWN"]
    Meltdown,
    /// `EF_CARTBOOST`
    #[value_string = "EF_CARTBOOST"]
    CartBoost,
    /// `EF_REJECTSWORD`
    #[value_string = "EF_REJECTSWORD"]
    RejectSword,
    /// `EF_TRIPLEATTACK3`
    #[value_string = "EF_TRIPLEATTACK3"]
    TripleAttack3,
    /// `EF_SPHEREWIND2`
    #[value_string = "EF_SPHEREWIND2"]
    SphereWind2,
    /// `EF_LINELINK3`
    #[value_string = "EF_LINELINK3"]
    LineLink3,
    /// `EF_PINKBODY`
    #[value_string = "EF_PINKBODY"]
    PinkBody,
    /// `EF_LEVEL99_5`
    #[value_string = "EF_LEVEL99_5"]
    Level995,
    /// `EF_LEVEL99_6`
    #[value_string = "EF_LEVEL99_6"]
    Level996,
    /// `EF_BASH3D3`
    #[value_string = "EF_BASH3D3"]
    Bash3d3,
    /// `EF_BASH3D4`
    #[value_string = "EF_BASH3D4"]
    Bash3d4,
    /// `EF_NAPALMVALCAN`
    #[value_string = "EF_NAPALMVALCAN"]
    NapalmValcan,
    /// `EF_PORTAL5`
    #[value_string = "EF_PORTAL5"]
    Portal5,
    /// `EF_MAGICCRASHER2`
    #[value_string = "EF_MAGICCRASHER2"]
    MagicCrasher2,
    /// `EF_BOTTOM_SPIDER`
    #[value_string = "EF_BOTTOM_SPIDER"]
    BottomSpider,
    /// `EF_BOTTOM_FOGWALL`
    #[value_string = "EF_BOTTOM_FOGWALL"]
    BottomFogWall,
    /// `EF_SOULBURN`
    #[value_string = "EF_SOULBURN"]
    SoulBurn,
    /// `EF_SOULCHANGE`
    #[value_string = "EF_SOULCHANGE"]
    SoulChange,
    /// `EF_BABY`
    #[value_string = "EF_BABY"]
    Baby,
    /// `EF_SOULBREAKER2`
    #[value_string = "EF_SOULBREAKER2"]
    SoulBreaker2,
    /// `EF_RAINBOW`
    #[value_string = "EF_RAINBOW"]
    Rainbow,
    /// `EF_PEONG`
    #[value_string = "EF_PEONG"]
    Peong,
    /// `EF_TANJI2`
    #[value_string = "EF_TANJI2"]
    Tanji2,
    /// `EF_PRESSEDBODY`
    #[value_string = "EF_PRESSEDBODY"]
    PressedBody,
    /// `EF_SPINEDBODY`
    #[value_string = "EF_SPINEDBODY"]
    SpinedBody,
    /// `EF_KICKEDBODY`
    #[value_string = "EF_KICKEDBODY"]
    KickedBody,
    /// `EF_AIRTEXTURE`
    #[value_string = "EF_AIRTEXTURE"]
    AirTexture,
    /// `EF_HITBODY`
    #[value_string = "EF_HITBODY"]
    HitBody,
    /// `EF_DOUBLEGUMGANG`
    #[value_string = "EF_DOUBLEGUMGANG"]
    DoubleGumGang,
    /// `EF_REFLECTBODY`
    #[value_string = "EF_REFLECTBODY"]
    ReflectBody,
    /// `EF_BABYBODY`
    #[value_string = "EF_BABYBODY"]
    BabyBody,
    /// `EF_BABYBODY2`
    #[value_string = "EF_BABYBODY2"]
    BabyBody2,
    /// `EF_GIANTBODY`
    #[value_string = "EF_GIANTBODY"]
    GiantBody,
    /// `EF_GIANTBODY2`
    #[value_string = "EF_GIANTBODY2"]
    GiantBody2,
    /// `EF_ASURABODY`
    #[value_string = "EF_ASURABODY"]
    AsuraBody,
    /// `EF_4WAYBODY`
    #[value_string = "EF_4WAYBODY"]
    Ef4WayBody,
    /// `EF_QUAKEBODY`
    #[value_string = "EF_QUAKEBODY"]
    QuakeBody,
    /// `EF_ASURABODY_MONSTER`
    #[value_string = "EF_ASURABODY_MONSTER"]
    AsuraBodyMonster,
    /// `EF_HITLINE3`
    #[value_string = "EF_HITLINE3"]
    HitLine3,
    /// `EF_HITLINE4`
    #[value_string = "EF_HITLINE4"]
    HitLine4,
    /// `EF_HITLINE5`
    #[value_string = "EF_HITLINE5"]
    HitLine5,
    /// `EF_HITLINE6`
    #[value_string = "EF_HITLINE6"]
    HitLine6,
    /// `EF_ELECTRIC`
    #[value_string = "EF_ELECTRIC"]
    Electric,
    /// `EF_ELECTRIC2`
    #[value_string = "EF_ELECTRIC2"]
    Electric2,
    /// `EF_HITLINE7`
    #[value_string = "EF_HITLINE7"]
    HitLine7,
    /// `EF_STORMKICK`
    #[value_string = "EF_STORMKICK"]
    StormKick,
    /// `EF_HALFSPHERE`
    #[value_string = "EF_HALFSPHERE"]
    HalfSphere,
    /// `EF_ATTACKENERGY`
    #[value_string = "EF_ATTACKENERGY"]
    AttackEnergy,
    /// `EF_ATTACKENERGY2`
    #[value_string = "EF_ATTACKENERGY2"]
    AttackEnergy2,
    /// `EF_CHEMICAL3`
    #[value_string = "EF_CHEMICAL3"]
    Chemical3,
    /// `EF_ASSUMPTIO2`
    #[value_string = "EF_ASSUMPTIO2"]
    Assumptio2,
    /// `EF_BLUECASTING`
    #[value_string = "EF_BLUECASTING"]
    BlueCasting,
    /// `EF_RUN`
    #[value_string = "EF_RUN"]
    Run,
    /// `EF_STOPRUN`
    #[value_string = "EF_STOPRUN"]
    StopRun,
    /// `EF_STOPEFFECT`
    #[value_string = "EF_STOPEFFECT"]
    StopEffect,
    /// `EF_JUMPBODY`
    #[value_string = "EF_JUMPBODY"]
    JumpBody,
    /// `EF_LANDBODY`
    #[value_string = "EF_LANDBODY"]
    LandBody,
    /// `EF_FOOT3`
    #[value_string = "EF_FOOT3"]
    Foot3,
    /// `EF_FOOT4`
    #[value_string = "EF_FOOT4"]
    Foot4,
    /// `EF_TAE_READY`
    #[value_string = "EF_TAE_READY"]
    TaeReady,
    /// `EF_GRANDCROSS2`
    #[value_string = "EF_GRANDCROSS2"]
    GrandCross2,
    /// `EF_SOULSTRIKE2`
    #[value_string = "EF_SOULSTRIKE2"]
    SoulStrike2,
    /// `EF_YUFITEL2`
    #[value_string = "EF_YUFITEL2"]
    Yufitel2,
    /// `EF_NPC_STOP`
    #[value_string = "EF_NPC_STOP"]
    NpcStop,
    /// `EF_DARKCASTING`
    #[value_string = "EF_DARKCASTING"]
    DarkCasting,
    /// `EF_GUMGANGNPC`
    #[value_string = "EF_GUMGANGNPC"]
    GumGangNpc,
    /// `EF_AGIUP`
    #[value_string = "EF_AGIUP"]
    AgiUp,
    /// `EF_JUMPKICK`
    #[value_string = "EF_JUMPKICK"]
    JumpKick,
    /// `EF_QUAKEBODY2`
    #[value_string = "EF_QUAKEBODY2"]
    QuakeBody2,
    /// `EF_STORMKICK1`
    #[value_string = "EF_STORMKICK1"]
    StormKick1,
    /// `EF_STORMKICK2`
    #[value_string = "EF_STORMKICK2"]
    StormKick2,
    /// `EF_STORMKICK3`
    #[value_string = "EF_STORMKICK3"]
    StormKick3,
    /// `EF_STORMKICK4`
    #[value_string = "EF_STORMKICK4"]
    StormKick4,
    /// `EF_STORMKICK5`
    #[value_string = "EF_STORMKICK5"]
    StormKick5,
    /// `EF_STORMKICK6`
    #[value_string = "EF_STORMKICK6"]
    StormKick6,
    /// `EF_STORMKICK7`
    #[value_string = "EF_STORMKICK7"]
    StormKick7,
    /// `EF_SPINEDBODY2`
    #[value_string = "EF_SPINEDBODY2"]
    SpinedBody2,
    /// `EF_BEGINASURA1`
    #[value_string = "EF_BEGINASURA1"]
    BeginAsura1,
    /// `EF_BEGINASURA2`
    #[value_string = "EF_BEGINASURA2"]
    BeginAsura2,
    /// `EF_BEGINASURA3`
    #[value_string = "EF_BEGINASURA3"]
    BeginAsura3,
    /// `EF_BEGINASURA4`
    #[value_string = "EF_BEGINASURA4"]
    BeginAsura4,
    /// `EF_BEGINASURA5`
    #[value_string = "EF_BEGINASURA5"]
    BeginAsura5,
    /// `EF_BEGINASURA6`
    #[value_string = "EF_BEGINASURA6"]
    BeginAsura6,
    /// `EF_BEGINASURA7`
    #[value_string = "EF_BEGINASURA7"]
    BeginAsura7,
    /// `EF_AURABLADE2`
    #[value_string = "EF_AURABLADE2"]
    AuraBlade2,
    /// `EF_DEVIL1`
    #[value_string = "EF_DEVIL1"]
    Devil1,
    /// `EF_DEVIL2`
    #[value_string = "EF_DEVIL2"]
    Devil2,
    /// `EF_DEVIL3`
    #[value_string = "EF_DEVIL3"]
    Devil3,
    /// `EF_DEVIL4`
    #[value_string = "EF_DEVIL4"]
    Devil4,
    /// `EF_DEVIL5`
    #[value_string = "EF_DEVIL5"]
    Devil5,
    /// `EF_DEVIL6`
    #[value_string = "EF_DEVIL6"]
    Devil6,
    /// `EF_DEVIL7`
    #[value_string = "EF_DEVIL7"]
    Devil7,
    /// `EF_DEVIL8`
    #[value_string = "EF_DEVIL8"]
    Devil8,
    /// `EF_DEVIL9`
    #[value_string = "EF_DEVIL9"]
    Devil9,
    /// `EF_DEVIL10`
    #[value_string = "EF_DEVIL10"]
    Devil10,
    /// `EF_DOUBLEGUMGANG2`
    #[value_string = "EF_DOUBLEGUMGANG2"]
    DoubleGumGang2,
    /// `EF_DOUBLEGUMGANG3`
    #[value_string = "EF_DOUBLEGUMGANG3"]
    DoubleGumGang3,
    /// `EF_BLACKDEVIL`
    #[value_string = "EF_BLACKDEVIL"]
    BlackDevil,
    /// `EF_FLOWERCAST`
    #[value_string = "EF_FLOWERCAST"]
    FlowerCast,
    /// `EF_FLOWERCAST2`
    #[value_string = "EF_FLOWERCAST2"]
    FlowerCast2,
    /// `EF_FLOWERCAST3`
    #[value_string = "EF_FLOWERCAST3"]
    FlowerCast3,
    /// `EF_MOCHI`
    #[value_string = "EF_MOCHI"]
    Mochi,
    /// `EF_LAMADAN`
    #[value_string = "EF_LAMADAN"]
    Lamadan,
    /// `EF_EDP`
    #[value_string = "EF_EDP"]
    Edp,
    /// `EF_SHIELDBOOMERANG2`
    #[value_string = "EF_SHIELDBOOMERANG2"]
    ShieldBoomerang2,
    /// `EF_RG_COIN2`
    #[value_string = "EF_RG_COIN2"]
    RgCoin2,
    /// `EF_GUARD2`
    #[value_string = "EF_GUARD2"]
    Guard2,
    /// `EF_SLIM`
    #[value_string = "EF_SLIM"]
    Slim,
    /// `EF_SLIM2`
    #[value_string = "EF_SLIM2"]
    Slim2,
    /// `EF_SLIM3`
    #[value_string = "EF_SLIM3"]
    Slim3,
    /// `EF_CHEMICALBODY`
    #[value_string = "EF_CHEMICALBODY"]
    ChemicalBody,
    /// `EF_CASTSPIN`
    #[value_string = "EF_CASTSPIN"]
    CastSpin,
    /// `EF_PIERCEBODY`
    #[value_string = "EF_PIERCEBODY"]
    PierceBody,
    /// `EF_SOULLINK`
    #[value_string = "EF_SOULLINK"]
    SoulLink,
    /// `EF_CHOOKGI2`
    #[value_string = "EF_CHOOKGI2"]
    Chookgi2,
    /// `EF_MEMORIZE`
    #[value_string = "EF_MEMORIZE"]
    Memorize,
    /// `EF_SOULLIGHT`
    #[value_string = "EF_SOULLIGHT"]
    SoulLight,
    /// `EF_MAPAE`
    #[value_string = "EF_MAPAE"]
    Mapae,
    /// `EF_ITEMPOKJUK`
    #[value_string = "EF_ITEMPOKJUK"]
    ItemPokjuk,
    /// `EF_05VAL`
    #[value_string = "EF_05VAL"]
    Ef05Val,
    /// `EF_BEGINASURA11`
    #[value_string = "EF_BEGINASURA11"]
    BeginAsura11,
    /// `EF_NIGHT`
    #[value_string = "EF_NIGHT"]
    Night,
    /// `EF_CHEMICAL2DASH`
    #[value_string = "EF_CHEMICAL2DASH"]
    Chemical2Dash,
    /// `EF_GROUNDSAMPLE`
    #[value_string = "EF_GROUNDSAMPLE"]
    GroundSample,
    /// `EF_GI_EXPLOSION`
    #[value_string = "EF_GI_EXPLOSION"]
    GiExplosion,
    /// `EF_CLOUD4`
    #[value_string = "EF_CLOUD4"]
    Cloud4,
    /// `EF_CLOUD5`
    #[value_string = "EF_CLOUD5"]
    Cloud5,
    /// `EF_BOTTOM_HERMODE`
    #[value_string = "EF_BOTTOM_HERMODE"]
    BottomHermode,
    /// `EF_CARTTER`
    #[value_string = "EF_CARTTER"]
    Cartter,
    /// `EF_ITEMFAST`
    #[value_string = "EF_ITEMFAST"]
    ItemFast,
    /// `EF_SHIELDBOOMERANG3`
    #[value_string = "EF_SHIELDBOOMERANG3"]
    ShieldBoomerang3,
    /// `EF_DOUBLECASTBODY`
    #[value_string = "EF_DOUBLECASTBODY"]
    DoubleCastBody,
    /// `EF_GRAVITATION`
    #[value_string = "EF_GRAVITATION"]
    Gravitation,
    /// `EF_TAROTCARD1`
    #[value_string = "EF_TAROTCARD1"]
    TarotCard1,
    /// `EF_TAROTCARD2`
    #[value_string = "EF_TAROTCARD2"]
    TarotCard2,
    /// `EF_TAROTCARD3`
    #[value_string = "EF_TAROTCARD3"]
    TarotCard3,
    /// `EF_TAROTCARD4`
    #[value_string = "EF_TAROTCARD4"]
    TarotCard4,
    /// `EF_TAROTCARD5`
    #[value_string = "EF_TAROTCARD5"]
    TarotCard5,
    /// `EF_TAROTCARD6`
    #[value_string = "EF_TAROTCARD6"]
    TarotCard6,
    /// `EF_TAROTCARD7`
    #[value_string = "EF_TAROTCARD7"]
    TarotCard7,
    /// `EF_TAROTCARD8`
    #[value_string = "EF_TAROTCARD8"]
    TarotCard8,
    /// `EF_TAROTCARD9`
    #[value_string = "EF_TAROTCARD9"]
    TarotCard9,
    /// `EF_TAROTCARD10`
    #[value_string = "EF_TAROTCARD10"]
    TarotCard10,
    /// `EF_TAROTCARD11`
    #[value_string = "EF_TAROTCARD11"]
    TarotCard11,
    /// `EF_TAROTCARD12`
    #[value_string = "EF_TAROTCARD12"]
    TarotCard12,
    /// `EF_TAROTCARD13`
    #[value_string = "EF_TAROTCARD13"]
    TarotCard13,
    /// `EF_TAROTCARD14`
    #[value_string = "EF_TAROTCARD14"]
    TarotCard14,
    /// `EF_ACIDDEMON`
    #[value_string = "EF_ACIDDEMON"]
    AcidDemon,
    /// `EF_GREENBODY`
    #[value_string = "EF_GREENBODY"]
    GreenBody,
    /// `EF_THROWITEM4`
    #[value_string = "EF_THROWITEM4"]
    ThrowItem4,
    /// `EF_BABYBODY_BACK`
    #[value_string = "EF_BABYBODY_BACK"]
    BabyBodyBack,
    /// `EF_THROWITEM5`
    #[value_string = "EF_THROWITEM5"]
    ThrowItem5,
    /// `EF_BLUEBODY`
    #[value_string = "EF_BLUEBODY"]
    BlueBody,
    /// `EF_HATED`
    #[value_string = "EF_HATED"]
    Hated,
    /// `EF_REDLIGHTBODY`
    #[value_string = "EF_REDLIGHTBODY"]
    RedLightBody,
    /// `EF_RO2YEAR`
    #[value_string = "EF_RO2YEAR"]
    Ro2Year,
    /// `EF_SMA_READY`
    #[value_string = "EF_SMA_READY"]
    SmaReady,
    /// `EF_STIN`
    #[value_string = "EF_STIN"]
    Stin,
    /// `EF_RED_HIT`
    #[value_string = "EF_RED_HIT"]
    RedHit,
    /// `EF_BLUE_HIT`
    #[value_string = "EF_BLUE_HIT"]
    BlueHit,
    /// `EF_QUAKEBODY3`
    #[value_string = "EF_QUAKEBODY3"]
    QuakeBody3,
    /// `EF_SMA`
    #[value_string = "EF_SMA"]
    Sma,
    /// `EF_SMA2`
    #[value_string = "EF_SMA2"]
    Sma2,
    /// `EF_STIN2`
    #[value_string = "EF_STIN2"]
    Stin2,
    /// `EF_HITTEXTURE`
    #[value_string = "EF_HITTEXTURE"]
    HitTexture,
    /// `EF_STIN3`
    #[value_string = "EF_STIN3"]
    Stin3,
    /// `EF_SMA3`
    #[value_string = "EF_SMA3"]
    Sma3,
    /// `EF_BLUEFALL`
    #[value_string = "EF_BLUEFALL"]
    BlueFall,
    /// `EF_BLUEFALL_90`
    #[value_string = "EF_BLUEFALL_90"]
    BlueFall90,
    /// `EF_FASTBLUEFALL`
    #[value_string = "EF_FASTBLUEFALL"]
    FastBlueFall,
    /// `EF_FASTBLUEFALL_90`
    #[value_string = "EF_FASTBLUEFALL_90"]
    FastBlueFall90,
    /// `EF_BIG_PORTAL`
    #[value_string = "EF_BIG_PORTAL"]
    BigPortal,
    /// `EF_BIG_PORTAL2`
    #[value_string = "EF_BIG_PORTAL2"]
    BigPortal2,
    /// `EF_SCREEN_QUAKE`
    #[value_string = "EF_SCREEN_QUAKE"]
    ScreenQuake,
    /// `EF_HOMUNCASTING`
    #[value_string = "EF_HOMUNCASTING"]
    HomunCasting,
    /// `EF_HFLIMOON1`
    #[value_string = "EF_HFLIMOON1"]
    Hflimoon1,
    /// `EF_HFLIMOON2`
    #[value_string = "EF_HFLIMOON2"]
    Hflimoon2,
    /// `EF_HFLIMOON3`
    #[value_string = "EF_HFLIMOON3"]
    Hflimoon3,
    /// `EF_HO_UP`
    #[value_string = "EF_HO_UP"]
    HoUp,
    /// `EF_HAMIDEFENCE`
    #[value_string = "EF_HAMIDEFENCE"]
    HamiDefence,
    /// `EF_HAMICASTLE`
    #[value_string = "EF_HAMICASTLE"]
    HamiCastle,
    /// `EF_HAMIBLOOD`
    #[value_string = "EF_HAMIBLOOD"]
    HamiBlood,
    /// `EF_HATED2`
    #[value_string = "EF_HATED2"]
    Hated2,
    /// `EF_TWILIGHT1`
    #[value_string = "EF_TWILIGHT1"]
    Twilight1,
    /// `EF_TWILIGHT2`
    #[value_string = "EF_TWILIGHT2"]
    Twilight2,
    /// `EF_TWILIGHT3`
    #[value_string = "EF_TWILIGHT3"]
    Twilight3,
    /// `EF_ITEM_THUNDER`
    #[value_string = "EF_ITEM_THUNDER"]
    ItemThunder,
    /// `EF_ITEM_CLOUD`
    #[value_string = "EF_ITEM_CLOUD"]
    ItemCloud,
    /// `EF_ITEM_CURSE`
    #[value_string = "EF_ITEM_CURSE"]
    ItemCurse,
    /// `EF_ITEM_ZZZ`
    #[value_string = "EF_ITEM_ZZZ"]
    ItemZzz,
    /// `EF_ITEM_RAIN`
    #[value_string = "EF_ITEM_RAIN"]
    ItemRain,
    /// `EF_ITEM_LIGHT`
    #[value_string = "EF_ITEM_LIGHT"]
    ItemLight,
    /// `EF_ANGEL3`
    #[value_string = "EF_ANGEL3"]
    Angel3,
    /// `EF_M01`
    #[value_string = "EF_M01"]
    M01,
    /// `EF_M02`
    #[value_string = "EF_M02"]
    M02,
    /// `EF_M03`
    #[value_string = "EF_M03"]
    M03,
    /// `EF_M04`
    #[value_string = "EF_M04"]
    M04,
    /// `EF_M05`
    #[value_string = "EF_M05"]
    M05,
    /// `EF_M06`
    #[value_string = "EF_M06"]
    M06,
    /// `EF_M07`
    #[value_string = "EF_M07"]
    M07,
    /// `EF_KAIZEL`
    #[value_string = "EF_KAIZEL"]
    Kaizel,
    /// `EF_KAAHI`
    #[value_string = "EF_KAAHI"]
    Kaahi,
    /// `EF_CLOUD6`
    #[value_string = "EF_CLOUD6"]
    Cloud6,
    /// `EF_FOOD01`
    #[value_string = "EF_FOOD01"]
    Food01,
    /// `EF_FOOD02`
    #[value_string = "EF_FOOD02"]
    Food02,
    /// `EF_FOOD03`
    #[value_string = "EF_FOOD03"]
    Food03,
    /// `EF_FOOD04`
    #[value_string = "EF_FOOD04"]
    Food04,
    /// `EF_FOOD05`
    #[value_string = "EF_FOOD05"]
    Food05,
    /// `EF_FOOD06`
    #[value_string = "EF_FOOD06"]
    Food06,
    /// `EF_SHRINK`
    #[value_string = "EF_SHRINK"]
    Shrink,
    /// `EF_THROWITEM6`
    #[value_string = "EF_THROWITEM6"]
    ThrowItem6,
    /// `EF_SIGHT2`
    #[value_string = "EF_SIGHT2"]
    Sight2,
    /// `EF_QUAKEBODY4`
    #[value_string = "EF_QUAKEBODY4"]
    QuakeBody4,
    /// `EF_FIREHIT2`
    #[value_string = "EF_FIREHIT2"]
    FireHit2,
    /// `EF_NPC_STOP2`
    #[value_string = "EF_NPC_STOP2"]
    NpcStop2,
    /// `EF_NPC_STOP2_DEL`
    #[value_string = "EF_NPC_STOP2_DEL"]
    NpcStop2Del,
    /// `EF_FVOICE`
    #[value_string = "EF_FVOICE"]
    Fvoice,
    /// `EF_WINK`
    #[value_string = "EF_WINK"]
    Wink,
    /// `EF_COOKING_OK`
    #[value_string = "EF_COOKING_OK"]
    CookingOk,
    /// `EF_COOKING_FAIL`
    #[value_string = "EF_COOKING_FAIL"]
    CookingFail,
    /// `EF_TEMP_OK`
    #[value_string = "EF_TEMP_OK"]
    TempOk,
    /// `EF_TEMP_FAIL`
    #[value_string = "EF_TEMP_FAIL"]
    TempFail,
    /// `EF_HAPGYEOK`
    #[value_string = "EF_HAPGYEOK"]
    Hapgyeok,
    /// `EF_THROWITEM7`
    #[value_string = "EF_THROWITEM7"]
    ThrowItem7,
    /// `EF_THROWITEM8`
    #[value_string = "EF_THROWITEM8"]
    ThrowItem8,
    /// `EF_THROWITEM9`
    #[value_string = "EF_THROWITEM9"]
    ThrowItem9,
    /// `EF_THROWITEM10`
    #[value_string = "EF_THROWITEM10"]
    ThrowItem10,
    /// `EF_BUNSINJYUTSU`
    #[value_string = "EF_BUNSINJYUTSU"]
    Bunsinjyutsu,
    /// `EF_KOUENKA`
    #[value_string = "EF_KOUENKA"]
    Kouenka,
    /// `EF_HYOUSENSOU`
    #[value_string = "EF_HYOUSENSOU"]
    Hyousensou,
    /// `EF_BOTTOM_SUITON`
    #[value_string = "EF_BOTTOM_SUITON"]
    BottomSuiton,
    /// `EF_STIN4`
    #[value_string = "EF_STIN4"]
    Stin4,
    /// `EF_THUNDERSTORM2`
    #[value_string = "EF_THUNDERSTORM2"]
    ThunderStorm2,
    /// `EF_CHEMICAL4`
    #[value_string = "EF_CHEMICAL4"]
    Chemical4,
    /// `EF_STIN5`
    #[value_string = "EF_STIN5"]
    Stin5,
    /// `EF_MADNESS_BLUE`
    #[value_string = "EF_MADNESS_BLUE"]
    MadnessBlue,
    /// `EF_MADNESS_RED`
    #[value_string = "EF_MADNESS_RED"]
    MadnessRed,
    /// `EF_RG_COIN3`
    #[value_string = "EF_RG_COIN3"]
    RgCoin3,
    /// `EF_BASH3D5`
    #[value_string = "EF_BASH3D5"]
    Bash3d5,
    /// `EF_CHOOKGI3`
    #[value_string = "EF_CHOOKGI3"]
    Chookgi3,
    /// `EF_KIRIKAGE`
    #[value_string = "EF_KIRIKAGE"]
    Kirikage,
    /// `EF_TATAMI`
    #[value_string = "EF_TATAMI"]
    Tatami,
    /// `EF_KASUMIKIRI`
    #[value_string = "EF_KASUMIKIRI"]
    Kasumikiri,
    /// `EF_ISSEN`
    #[value_string = "EF_ISSEN"]
    Issen,
    /// `EF_KAEN`
    #[value_string = "EF_KAEN"]
    Kaen,
    /// `EF_BAKU`
    #[value_string = "EF_BAKU"]
    Baku,
    /// `EF_HYOUSYOURAKU`
    #[value_string = "EF_HYOUSYOURAKU"]
    Hyousyouraku,
    /// `EF_DESPERADO`
    #[value_string = "EF_DESPERADO"]
    Desperado,
    /// `EF_LIGHTNING_S`
    #[value_string = "EF_LIGHTNING_S"]
    LightningS,
    /// `EF_BLIND_S`
    #[value_string = "EF_BLIND_S"]
    BlindS,
    /// `EF_POISON_S`
    #[value_string = "EF_POISON_S"]
    PoisonS,
    /// `EF_FREEZING_S`
    #[value_string = "EF_FREEZING_S"]
    FreezingS,
    /// `EF_FLARE_S`
    #[value_string = "EF_FLARE_S"]
    FlareS,
    /// `EF_RAPIDSHOWER`
    #[value_string = "EF_RAPIDSHOWER"]
    RapidShower,
    /// `EF_MAGICALBULLET`
    #[value_string = "EF_MAGICALBULLET"]
    MagicalBullet,
    /// `EF_SPREADATTACK`
    #[value_string = "EF_SPREADATTACK"]
    SpreadAttack,
    /// `EF_TRACKCASTING`
    #[value_string = "EF_TRACKCASTING"]
    TrackCasting,
    /// `EF_TRACKING`
    #[value_string = "EF_TRACKING"]
    Tracking,
    /// `EF_TRIPLEACTION`
    #[value_string = "EF_TRIPLEACTION"]
    TripleAction,
    /// `EF_BULLSEYE`
    #[value_string = "EF_BULLSEYE"]
    Bullseye,
    /// `EF_MAP_MAGICZONE`
    #[value_string = "EF_MAP_MAGICZONE"]
    MapMagicZone,
    /// `EF_MAP_MAGICZONE2`
    #[value_string = "EF_MAP_MAGICZONE2"]
    MapMagicZone2,
    /// `EF_DAMAGE1`
    #[value_string = "EF_DAMAGE1"]
    Damage1,
    /// `EF_DAMAGE1_2`
    #[value_string = "EF_DAMAGE1_2"]
    Damage12,
    /// `EF_DAMAGE1_3`
    #[value_string = "EF_DAMAGE1_3"]
    Damage13,
    /// `EF_UNDEADBODY`
    #[value_string = "EF_UNDEADBODY"]
    UndeadBody,
    /// `EF_UNDEADBODY_DEL`
    #[value_string = "EF_UNDEADBODY_DEL"]
    UndeadBodyDel,
    /// `EF_GREEN_NUMBER`
    #[value_string = "EF_GREEN_NUMBER"]
    GreenNumber,
    /// `EF_BLUE_NUMBER`
    #[value_string = "EF_BLUE_NUMBER"]
    BlueNumber,
    /// `EF_RED_NUMBER`
    #[value_string = "EF_RED_NUMBER"]
    RedNumber,
    /// `EF_PURPLE_NUMBER`
    #[value_string = "EF_PURPLE_NUMBER"]
    PurpleNumber,
    /// `EF_BLACK_NUMBER`
    #[value_string = "EF_BLACK_NUMBER"]
    BlackNumber,
    /// `EF_WHITE_NUMBER`
    #[value_string = "EF_WHITE_NUMBER"]
    WhiteNumber,
    /// `EF_YELLOW_NUMBER`
    #[value_string = "EF_YELLOW_NUMBER"]
    YellowNumber,
    /// `EF_PINK_NUMBER`
    #[value_string = "EF_PINK_NUMBER"]
    PinkNumber,
    /// `EF_BUBBLE_DROP`
    #[value_string = "EF_BUBBLE_DROP"]
    BubbleDrop,
    /// `EF_NPC_EARTHQUAKE`
    #[value_string = "EF_NPC_EARTHQUAKE"]
    NpcEarthquake,
    /// `EF_DA_SPACE`
    #[value_string = "EF_DA_SPACE"]
    DaSpace,
    /// `EF_DRAGONFEAR`
    #[value_string = "EF_DRAGONFEAR"]
    DragonFear,
    /// `EF_BLEEDING`
    #[value_string = "EF_BLEEDING"]
    Bleeding,
    /// `EF_WIDECONFUSE`
    #[value_string = "EF_WIDECONFUSE"]
    WideConfuse,
    /// `EF_BOTTOM_RUNNER`
    #[value_string = "EF_BOTTOM_RUNNER"]
    BottomRunner,
    /// `EF_BOTTOM_TRANSFER`
    #[value_string = "EF_BOTTOM_TRANSFER"]
    BottomTransfer,
    /// `EF_CRYSTAL_BLUE`
    #[value_string = "EF_CRYSTAL_BLUE"]
    CrystalBlue,
    /// `EF_BOTTOM_EVILLAND`
    #[value_string = "EF_BOTTOM_EVILLAND"]
    BottomEvilLand,
    /// `EF_GUARD3`
    #[value_string = "EF_GUARD3"]
    Guard3,
    /// `EF_NPC_SLOWCAST`
    #[value_string = "EF_NPC_SLOWCAST"]
    NpcSlowCast,
    /// `EF_CRITICALWOUND`
    #[value_string = "EF_CRITICALWOUND"]
    CriticalWound,
    /// `EF_GREEN99_3`
    #[value_string = "EF_GREEN99_3"]
    Green993,
    /// `EF_GREEN99_5`
    #[value_string = "EF_GREEN99_5"]
    Green995,
    /// `EF_GREEN99_6`
    #[value_string = "EF_GREEN99_6"]
    Green996,
    /// `EF_MAPSPHERE`
    #[value_string = "EF_MAPSPHERE"]
    MapSphere,
    /// `EF_POK_LOVE`
    #[value_string = "EF_POK_LOVE"]
    PokLove,
    /// `EF_POK_WHITE`
    #[value_string = "EF_POK_WHITE"]
    PokWhite,
    /// `EF_POK_VALEN`
    #[value_string = "EF_POK_VALEN"]
    PokValen,
    /// `EF_POK_BIRTH`
    #[value_string = "EF_POK_BIRTH"]
    PokBirth,
    /// `EF_POK_CHRISTMAS`
    #[value_string = "EF_POK_CHRISTMAS"]
    PokChristmas,
    /// `EF_MAP_MAGICZONE3`
    #[value_string = "EF_MAP_MAGICZONE3"]
    MapMagicZone3,
    /// `EF_MAP_MAGICZONE4`
    #[value_string = "EF_MAP_MAGICZONE4"]
    MapMagicZone4,
    /// `EF_DUST`
    #[value_string = "EF_DUST"]
    Dust,
    /// `EF_TORCH_RED`
    #[value_string = "EF_TORCH_RED"]
    TorchRed,
    /// `EF_TORCH_GREEN`
    #[value_string = "EF_TORCH_GREEN"]
    TorchGreen,
    /// `EF_MAP_GHOST`
    #[value_string = "EF_MAP_GHOST"]
    MapGhost,
    /// `EF_GLOW1`
    #[value_string = "EF_GLOW1"]
    Glow1,
    /// `EF_GLOW2`
    #[value_string = "EF_GLOW2"]
    Glow2,
    /// `EF_GLOW4`
    #[value_string = "EF_GLOW4"]
    Glow4,
    /// `EF_TORCH_PURPLE`
    #[value_string = "EF_TORCH_PURPLE"]
    TorchPurple,
    /// `EF_CLOUD7`
    #[value_string = "EF_CLOUD7"]
    Cloud7,
    /// `EF_CLOUD8`
    #[value_string = "EF_CLOUD8"]
    Cloud8,
    /// `EF_FLOWERLEAF`
    #[value_string = "EF_FLOWERLEAF"]
    FlowerLeaf,
    /// `EF_MAPSPHERE2`
    #[value_string = "EF_MAPSPHERE2"]
    MapSphere2,
    /// `EF_GLOW11`
    #[value_string = "EF_GLOW11"]
    Glow11,
    /// `EF_GLOW12`
    #[value_string = "EF_GLOW12"]
    Glow12,
    /// `EF_FOOT5`
    #[value_string = "EF_FOOT5"]
    Foot5,
    /// `EF_FOOT6`
    #[value_string = "EF_FOOT6"]
    Foot6,
    /// `EF_AIRTEXTURE2`
    #[value_string = "EF_AIRTEXTURE2"]
    AirTexture2,
    /// `EF_AIRTEXTURE3`
    #[value_string = "EF_AIRTEXTURE3"]
    AirTexture3,
    /// `EF_AIRTEXTURE4`
    #[value_string = "EF_AIRTEXTURE4"]
    AirTexture4,
    /// `EF_CODE_EFFECT_BEGIN`
    #[value_string = "EF_CODE_EFFECT_BEGIN"]
    #[value = 1000]
    CodeEffectBegin,
    /// `EF_MAKEBLUR3`
    #[value_string = "EF_MAKEBLUR3"]
    MakeBlur3,
    /// `EF_MAKEBLUR4`
    #[value_string = "EF_MAKEBLUR4"]
    MakeBlur4,
    /// `EF_BLOOD_FLY`
    #[value_string = "EF_BLOOD_FLY"]
    BloodFly,
    /// `EF_HIT7`
    #[value_string = "EF_HIT7"]
    Hit7,
    /// `EF_TEIHIT1REVERSE`
    #[value_string = "EF_TEIHIT1REVERSE"]
    TeiHit1Reverse,
    /// `EF_TEIHIT2REVERSE`
    #[value_string = "EF_TEIHIT2REVERSE"]
    TeiHit2Reverse,
    /// `EF_MAKEBLUR5`
    #[value_string = "EF_MAKEBLUR5"]
    MakeBlur5,
    /// `EF_ENCHANTPOISON_FLOW`
    #[value_string = "EF_ENCHANTPOISON_FLOW"]
    EnchantPoisonFlow,
    /// `EF_ARROW_YELLOW`
    #[value_string = "EF_ARROW_YELLOW"]
    ArrowYellow,
    /// `EF_ARROW_RED`
    #[value_string = "EF_ARROW_RED"]
    ArrowRed,
    /// `EF_SIGHT3`
    #[value_string = "EF_SIGHT3"]
    Sight3,
    /// `EF_TEIHIT3REVERSE`
    #[value_string = "EF_TEIHIT3REVERSE"]
    TeiHit3Reverse,
    /// `EF_BEGINSPELLWHITE`
    #[value_string = "EF_BEGINSPELLWHITE"]
    BeginSpellWhite,
    /// `EF_BEGINSPELL8`
    #[value_string = "EF_BEGINSPELL8"]
    BeginSpell8,
    /// `EF_ENDURE_ZHAN`
    #[value_string = "EF_ENDURE_ZHAN"]
    EndureZhan,
    /// `EF_ENDURE_SOU`
    #[value_string = "EF_ENDURE_SOU"]
    EndureSou,
    /// `EF_ENDURE_SHAN`
    #[value_string = "EF_ENDURE_SHAN"]
    EndureShan,
    /// `EF_ENDURE_JING`
    #[value_string = "EF_ENDURE_JING"]
    EndureJing,
    /// `EF_WIND_BUFF`
    #[value_string = "EF_WIND_BUFF"]
    WindBuff,
    /// `EF_BEGINSPELLRED`
    #[value_string = "EF_BEGINSPELLRED"]
    BeginSpellRed,
    /// `EF_GREEN_POP`
    #[value_string = "EF_GREEN_POP"]
    GreenPop,
    /// `EF_BEGINSPELL_N`
    #[value_string = "EF_BEGINSPELL_N"]
    BeginSpellN,
    /// `EF_ARROW_DOWN`
    #[value_string = "EF_ARROW_DOWN"]
    ArrowDown,
    /// `EF_CODE_EFFECT_END`
    #[value_string = "EF_CODE_EFFECT_END"]
    CodeEffectEnd,
    /// `EF_PROCESS2_BEGIN`
    #[value_string = "EF_PROCESS2_BEGIN"]
    #[value = 1030]
    Process2Begin,
    /// `EF_TEXTURE_FALLING`
    #[value_string = "EF_TEXTURE_FALLING"]
    TextureFalling,
    /// `EF_SPHEREWIND3`
    #[value_string = "EF_SPHEREWIND3"]
    SphereWind3,
    /// `EF_PROCESS2_END`
    #[value_string = "EF_PROCESS2_END"]
    Process2End,
    /// `EF_FILE_EFFECT_BEGIN`
    #[value_string = "EF_FILE_EFFECT_BEGIN"]
    #[value = 1100]
    FileEffectBegin,
    /// `EF_SHAKE`
    #[value_string = "EF_SHAKE"]
    Shake,
    /// `EF_LEVELUP`
    #[value_string = "EF_LEVELUP"]
    LevelUp,
    /// `EF_JOBLEVELUP`
    #[value_string = "EF_JOBLEVELUP"]
    JobLevelUp,
    /// `EF_NPCDEAD`
    #[value_string = "EF_NPCDEAD"]
    NpcDead,
    /// `EF_CLAW_ATK`
    #[value_string = "EF_CLAW_ATK"]
    ClawAtk,
    /// `EF_SWORD_LIGHT`
    #[value_string = "EF_SWORD_LIGHT"]
    SwordLight,
    /// `EF_RING4`
    #[value_string = "EF_RING4"]
    Ring4,
    /// `EF_HIT8`
    #[value_string = "EF_HIT8"]
    Hit8,
    /// `EF_CAST_MAGIC_RED`
    #[value_string = "EF_CAST_MAGIC_RED"]
    CastMagicRed,
    /// `EF_CAST_MAGIC_RED2`
    #[value_string = "EF_CAST_MAGIC_RED2"]
    CastMagicRed2,
    /// `EF_CAST_MAGIC_BLUE`
    #[value_string = "EF_CAST_MAGIC_BLUE"]
    CastMagicBlue,
    /// `EF_CAST_MAGIC_BLUE2`
    #[value_string = "EF_CAST_MAGIC_BLUE2"]
    CastMagicBlue2,
    /// `EF_CAST_MAGIC_WHITE`
    #[value_string = "EF_CAST_MAGIC_WHITE"]
    CastMagicWhite,
    /// `EF_CAST_MAGIC_WHITE2`
    #[value_string = "EF_CAST_MAGIC_WHITE2"]
    CastMagicWhite2,
    /// `EF_CAST_MAGIC_YELLOW`
    #[value_string = "EF_CAST_MAGIC_YELLOW"]
    CastMagicYellow,
    /// `EF_CAST_MAGIC_YELLOW2`
    #[value_string = "EF_CAST_MAGIC_YELLOW2"]
    CastMagicYellow2,
    /// `EF_FLAMMULE`
    #[value_string = "EF_FLAMMULE"]
    Flammule,
    /// `EF_BLINGLINE`
    #[value_string = "EF_BLINGLINE"]
    BlingLine,
    /// `EF_BLINGLINE2`
    #[value_string = "EF_BLINGLINE2"]
    BlingLine2,
    /// `EF_GROUNDIMAGE`
    #[value_string = "EF_GROUNDIMAGE"]
    GroundImage,
    /// `EF_GROUNDIMAGE3`
    #[value_string = "EF_GROUNDIMAGE3"]
    GroundImage3,
    /// `EF_GROUNDIMAGE5`
    #[value_string = "EF_GROUNDIMAGE5"]
    GroundImage5,
    /// `EF_GROUNDIMAGE7`
    #[value_string = "EF_GROUNDIMAGE7"]
    GroundImage7,
    /// `EF_GROUNDIMAGE9`
    #[value_string = "EF_GROUNDIMAGE9"]
    GroundImage9,
    /// `EF_CODE2_EFFECT_BEGIN`
    #[value_string = "EF_CODE2_EFFECT_BEGIN"]
    #[value = 1200]
    Code2EffectBegin,
    /// `EF_CASTFLOWER`
    #[value_string = "EF_CASTFLOWER"]
    CastFlower,
    /// `EF_ROTATEFLOWER`
    #[value_string = "EF_ROTATEFLOWER"]
    RotateFlower,
    /// `EF_FLYUP`
    #[value_string = "EF_FLYUP"]
    FlyUp,
    /// `EF_ACTOR_COLOR`
    #[value_string = "EF_ACTOR_COLOR"]
    ActorColor,
    /// `EF_LIGHT_SWORD`
    #[value_string = "EF_LIGHT_SWORD"]
    LightSword,
    /// `EF_LIGHT_BODY`
    #[value_string = "EF_LIGHT_BODY"]
    LightBody,
    /// `EF_LIGHT_RIDE`
    #[value_string = "EF_LIGHT_RIDE"]
    LightRide,
    /// `EF_PRINT_FOOT`
    #[value_string = "EF_PRINT_FOOT"]
    PrintFoot,
    /// `EF_COLOR_SWORD`
    #[value_string = "EF_COLOR_SWORD"]
    ColorSword,
    /// `EF_COLOR_BODY`
    #[value_string = "EF_COLOR_BODY"]
    ColorBody,
    /// `EF_COLOR_RIDE`
    #[value_string = "EF_COLOR_RIDE"]
    ColorRide,
    /// `EF_MOVE_TO_SPRITE`
    #[value_string = "EF_MOVE_TO_SPRITE"]
    MoveToSprite,
    /// `EF_GET_ITEM`
    #[value_string = "EF_GET_ITEM"]
    GetItem,
    /// `EF_LIGHT_ROLESHIELD`
    #[value_string = "EF_LIGHT_ROLESHIELD"]
    LightRoleShield,
    /// `EF_LIGHT_HEAD1`
    #[value_string = "EF_LIGHT_HEAD1"]
    LightHead1,
    /// `EF_LIGHT_HEAD2`
    #[value_string = "EF_LIGHT_HEAD2"]
    LightHead2,
    /// `EF_LIGHT_HEAD3`
    #[value_string = "EF_LIGHT_HEAD3"]
    LightHead3,
    /// `EF_COLOR_HEAD1`
    #[value_string = "EF_COLOR_HEAD1"]
    ColorHead1,
    /// `EF_COLOR_HEAD2`
    #[value_string = "EF_COLOR_HEAD2"]
    ColorHead2,
    /// `EF_COLOR_HEAD3`
    #[value_string = "EF_COLOR_HEAD3"]
    ColorHead3,
    /// `EF_CODE_EFFECT_BEGIN2`
    #[value_string = "EF_CODE_EFFECT_BEGIN2"]
    #[value = 1300]
    CodeEffectBegin2,
    /// `EF_RIPPLE_YELLOW`
    #[value_string = "EF_RIPPLE_YELLOW"]
    RippleYellow,
    /// `EF_RIPPLE_BLACKK`
    #[value_string = "EF_RIPPLE_BLACKK"]
    RippleBlackk,
    /// `EF_RIPPLE_WHITE`
    #[value_string = "EF_RIPPLE_WHITE"]
    RippleWhite,
    /// `EF_RIPPLE_RED`
    #[value_string = "EF_RIPPLE_RED"]
    RippleRed,
    /// `EF_RIPPLE_PURPLE`
    #[value_string = "EF_RIPPLE_PURPLE"]
    RipplePurple,
    /// `EF_AGGREGATION_YELLOW`
    #[value_string = "EF_AGGREGATION_YELLOW"]
    AggregationYellow,
    /// `EF_AGGREGATION_BLACKK`
    #[value_string = "EF_AGGREGATION_BLACKK"]
    AggregationBlackk,
    /// `EF_AGGREGATION_WHITE`
    #[value_string = "EF_AGGREGATION_WHITE"]
    AggregationWhite,
    /// `EF_AGGREGATION_RED`
    #[value_string = "EF_AGGREGATION_RED"]
    AggregationRed,
    /// `EF_AGGREGATION_PURPLE`
    #[value_string = "EF_AGGREGATION_PURPLE"]
    AggregationPurple,
    /// `EF_CODE_EFFECT_END2`
    #[value_string = "EF_CODE_EFFECT_END2"]
    CodeEffectEnd2,
    /// `EF_TEST_EFFECT_BEGIN`
    #[value_string = "EF_TEST_EFFECT_BEGIN"]
    #[value = 2000]
    TestEffectBegin,
    /// `EF_SELECTRING`
    #[value_string = "EF_SELECTRING"]
    SelectRing,
    /// `EF_TESTEFFECT`
    #[value_string = "EF_TESTEFFECT"]
    TestEffect,
    /// `EF_TESTBODYLIGHT`
    #[value_string = "EF_TESTBODYLIGHT"]
    TestBodyLight,
    /// `EF_ZOOM_IN`
    #[value_string = "EF_ZOOM_IN"]
    ZoomIn,
    /// `EF_ZOOM_OUT`
    #[value_string = "EF_ZOOM_OUT"]
    ZoomOut,
    /// `EF_BLOW_LINE`
    #[value_string = "EF_BLOW_LINE"]
    BlowLine,
    /// `EF_LIGHT_SHIELD`
    #[value_string = "EF_LIGHT_SHIELD"]
    LightShield,
    /// `EF_TYPING`
    #[value_string = "EF_TYPING"]
    Typing,
    /// `EF_SMATK1`
    #[value_string = "EF_SMATK1"]
    SmAtk1,
    /// `EF_SMATK2`
    #[value_string = "EF_SMATK2"]
    SmAtk2,
    /// `EF_SMATK3`
    #[value_string = "EF_SMATK3"]
    SmAtk3,
    /// `EF_SMATK4`
    #[value_string = "EF_SMATK4"]
    SmAtk4,
    /// `EF_SMDEF`
    #[value_string = "EF_SMDEF"]
    SmDef,
    /// `EF_MGATTACK1`
    #[value_string = "EF_MGATTACK1"]
    MgAttack1,
    /// `EF_MGATTACK2`
    #[value_string = "EF_MGATTACK2"]
    MgAttack2,
    /// `EF_ALATTACK1`
    #[value_string = "EF_ALATTACK1"]
    AlAttack1,
    /// `EF_ALATTACK2`
    #[value_string = "EF_ALATTACK2"]
    AlAttack2,
    /// `EF_ALATTACK3`
    #[value_string = "EF_ALATTACK3"]
    AlAttack3,
    /// `EF_ALATTACK4`
    #[value_string = "EF_ALATTACK4"]
    AlAttack4,
    /// `EF_ALDEF2`
    #[value_string = "EF_ALDEF2"]
    AlDef2,
    /// `EF_ALDEF3`
    #[value_string = "EF_ALDEF3"]
    AlDef3,
    /// `EF_MGDEF1`
    #[value_string = "EF_MGDEF1"]
    MgDef1,
    /// `EF_MGDEF2`
    #[value_string = "EF_MGDEF2"]
    MgDef2,
    /// `EF_MGDEF3`
    #[value_string = "EF_MGDEF3"]
    MgDef3,
    /// `EF_MGDEF4`
    #[value_string = "EF_MGDEF4"]
    MgDef4,
    /// `EF_DEVIL_RED`
    #[value_string = "EF_DEVIL_RED"]
    DevilRed,
    /// `EF_DECAGILITYBUF`
    #[value_string = "EF_DECAGILITYBUF"]
    DecAgilityBuf,
}


impl EffectId {
    pub fn from_skill(skill_id: SkillEnum) -> Option<Self> {
        Some(match skill_id {
            SkillEnum::SmBash => EffectId::Bash,
            SkillEnum::SmProvoke => EffectId::Invenom,
            SkillEnum::SmMagnum => EffectId::MagnumBreak,
            SkillEnum::SmEndure => EffectId::Endure,
            SkillEnum::MgSight => EffectId::Sight,
            SkillEnum::MgSafetywall => EffectId::GlassWall2,
            SkillEnum::MgSoulstrike => EffectId::SoulStrike,
            SkillEnum::MgColdbolt => EffectId::FireSplashHit,
            SkillEnum::MgFrostdiver => EffectId::FrostDiver,
            SkillEnum::MgStonecurse => EffectId::StoneCurse,
            SkillEnum::MgFireball => EffectId::FireBall,
            SkillEnum::MgFirewall => EffectId::FireWall,
            SkillEnum::MgFirebolt => EffectId::SprayPond,
            SkillEnum::MgLightningbolt => EffectId::LightBolt,
            SkillEnum::MgThunderstorm => EffectId::ThunderStorm,
            SkillEnum::AlRuwach => EffectId::Ruwach,
            SkillEnum::AlPneuma => EffectId::FirePillarOn,
            SkillEnum::AlWarp => EffectId::ReadyPortal,
            SkillEnum::AlHeal => EffectId::Heal,
            SkillEnum::AlIncagi => EffectId::IncAgility,
            SkillEnum::AlDecagi => EffectId::DecAgility,
            SkillEnum::AlHolywater => EffectId::Aqua,
            SkillEnum::AlCrucis => EffectId::Signum,
            SkillEnum::AlAngelus => EffectId::Angelus,
            SkillEnum::AlBlessing => EffectId::Blessing,
            SkillEnum::AlCure => EffectId::ArrowShot,
            SkillEnum::AcConcentration => EffectId::SpearStabSelf,
            SkillEnum::AcDouble => EffectId::Bash,
            SkillEnum::TfSteal => EffectId::Steal,
            SkillEnum::TfPoison => EffectId::PAttack,
            SkillEnum::TfDetoxify => EffectId::PoisonAttack,
            SkillEnum::KnPierce => EffectId::ShockWave,
            SkillEnum::KnBrandishspear => EffectId::Mvp,
            SkillEnum::KnSpearstab => EffectId::EarthHit,
            SkillEnum::KnSpearboomerang => EffectId::PierceSelf,
            SkillEnum::KnTwohandquicken => EffectId::PoisonReact2,
            SkillEnum::KnAutocounter => EffectId::Splasher,
            SkillEnum::KnBowlingbash => EffectId::ShockWaveHit,
            SkillEnum::PrImpositio => EffectId::TurnUndead,
            SkillEnum::PrSuffragium => EffectId::LexAeterna,
            SkillEnum::PrAspersio => EffectId::Sanctuary,
            SkillEnum::PrBenedictio => EffectId::StormGust,
            SkillEnum::PrSanctuary => EffectId::Pierce,
            SkillEnum::PrSlowpoison => EffectId::Freeze,
            SkillEnum::PrStrecovery => EffectId::Magnificat,
            SkillEnum::PrKyrie => EffectId::GasPush,
            SkillEnum::PrMagnificat => EffectId::IceWall,
            SkillEnum::PrGloria => EffectId::BowlingBash,
            SkillEnum::PrLexdivina => EffectId::Impositio,
            SkillEnum::PrTurnundead => EffectId::BowlingSelf,
            SkillEnum::WzFirepillar => EffectId::Yufitelhit,
            SkillEnum::WzSightrasher => EffectId::LockOn,
            SkillEnum::WzMeteor => EffectId::Lord,
            SkillEnum::WzJupitel => EffectId::Benedictio,
            SkillEnum::WzVermilion => EffectId::Suffragium,
            SkillEnum::WzWaterball => EffectId::Magnus,
            SkillEnum::WzIcewall => EffectId::Sphere,
            SkillEnum::WzFrostnova => EffectId::FrostDiver2,
            SkillEnum::WzStormgust => EffectId::LexDivina,
            SkillEnum::WzEarthspike => EffectId::Resurrection,
            SkillEnum::WzHeavendrive => EffectId::Sandman,
            SkillEnum::WzQuagmire => EffectId::Yufitel,
            SkillEnum::BsRepairweapon => EffectId::Flasher,
            SkillEnum::BsHammerfall => EffectId::RemoveTrap,
            SkillEnum::BsAdrenaline => EffectId::FirePillar,
            SkillEnum::BsWeaponperfect => EffectId::RepairWeapon,
            SkillEnum::BsOverthrust => EffectId::EnchantPoison,
            SkillEnum::BsMaximize => EffectId::CrashEarth,
            SkillEnum::HtSkidtrap => EffectId::Provoke,
            SkillEnum::HtShockwave => EffectId::HeavensDrive,
            SkillEnum::HtSandman => EffectId::SlowPoison,
            SkillEnum::HtFlasher => EffectId::FirePillarBomb,
            SkillEnum::HtFreezingtrap => EffectId::BlastMineBomb,
            SkillEnum::HtBlastmine => EffectId::MaxPower,
            SkillEnum::HtClaymoretrap => EffectId::BlastMine,
            SkillEnum::HtRemovetrap => EffectId::HasteUp,
            SkillEnum::HtBlitzbeat => EffectId::Kyrie,
            SkillEnum::HtDetecting => EffectId::WaterBall,
            SkillEnum::HtSpringtrap => EffectId::Bubble,
            SkillEnum::AsCloaking => EffectId::WaterBall2,
            SkillEnum::AsSonicblow => EffectId::Revive,
            SkillEnum::AsGrimtooth => EffectId::Cloaking,
            SkillEnum::AsEnchantpoison => EffectId::PAttack,
            SkillEnum::AsPoisonreact => EffectId::Grimtooth,
            SkillEnum::AsVenomdust => EffectId::SonicBlow,
            SkillEnum::AsSplasher => EffectId::PoisonReact,
            SkillEnum::NvFirstaid => EffectId::FirstAid,
            SkillEnum::TfSprinklesand => EffectId::SprinkleSand,
            SkillEnum::TfThrowstone => EffectId::ForestLight,
            SkillEnum::McCartrevolution => EffectId::TamingFailed,
            SkillEnum::McLoud => EffectId::Loud,
            SkillEnum::AlHolylight => EffectId::BowlingSelf,
            SkillEnum::MgEnergycoat => EffectId::TamingSuccess,
            SkillEnum::NpcPiercingatt => EffectId::ShockWave,
            SkillEnum::NpcChangewater => EffectId::ChangeCold,
            SkillEnum::NpcChangeground => EffectId::ChangeEarth,
            SkillEnum::NpcChangefire => EffectId::ChangeFire,
            SkillEnum::NpcChangewind => EffectId::ChangeWind,
            SkillEnum::NpcChangeholy => EffectId::Chaingeholy,
            SkillEnum::NpcChangedarkness => EffectId::ChangeDark,
            SkillEnum::NpcCriticalslash => EffectId::Bash,
            SkillEnum::NpcGuidedattack => EffectId::ComboAttack3,
            SkillEnum::NpcSelfdestruction => EffectId::HitDark,
            SkillEnum::NpcSuicide => EffectId::MagicalAttHit,
            SkillEnum::NpcPoison => EffectId::ComboAttack4,
            SkillEnum::NpcSilenceattack => EffectId::ComboAttack5,
            SkillEnum::NpcStunattack => EffectId::GuidedAttack,
            SkillEnum::NpcSleepattack => EffectId::SilenceAttack,
            SkillEnum::NpcWaterattack => EffectId::FireSplashHit,
            SkillEnum::NpcGroundattack => EffectId::Brandish2,
            SkillEnum::NpcFireattack => EffectId::SprayPond,
            SkillEnum::NpcPoisonattack => EffectId::ColdHit,
            SkillEnum::NpcHolyattack => EffectId::BowlingSelf,
            SkillEnum::NpcDarknessattack => EffectId::MentalBreak,
            SkillEnum::NpcTelekinesisattack => EffectId::StunAttack,
            SkillEnum::NpcMagicalattack => EffectId::ChangePoison,
            SkillEnum::NpcProvocation => EffectId::Invenom,
            SkillEnum::NpcKeeping => EffectId::Keeping,
            SkillEnum::NpcDarkbreath => EffectId::DarkBreath,
            SkillEnum::NpcDefender => EffectId::Deffender,
            SkillEnum::RgBackstap => EffectId::StripShield,
            SkillEnum::RgRaid => EffectId::StripArmor,
            SkillEnum::RgStripweapon => EffectId::StealCoin,
            SkillEnum::RgIntimidate => EffectId::GrandCross,
            SkillEnum::AmDemonstration => EffectId::PokjukSound,
            SkillEnum::AmAcidterror => EffectId::Pokjuk,
            SkillEnum::AmPotionpitcher => EffectId::ThrowItem,
            SkillEnum::AmCpWeapon => EffectId::ThrowItem2,
            SkillEnum::AmCpShield => EffectId::ThrowItem2,
            SkillEnum::AmCpArmor => EffectId::ThrowItem2,
            SkillEnum::AmCpHelm => EffectId::ThrowItem2,
            SkillEnum::CrAutoguard => EffectId::Blind,
            SkillEnum::CrShieldcharge => EffectId::HolyCross,
            SkillEnum::CrReflectshield => EffectId::Providence,
            SkillEnum::CrHolycross => EffectId::MagicRod,
            SkillEnum::CrGrandcross => EffectId::Volcano,
            SkillEnum::CrDefender => EffectId::PotionPillar,
            SkillEnum::MoTripleattack => EffectId::Foot2,
            SkillEnum::MoInvestigate => EffectId::TeiHit1x,
            SkillEnum::MoFingeroffensive => EffectId::TeiHit2,
            SkillEnum::MoChaincombo => EffectId::TeiHit1,
            SkillEnum::SaMagicrod => EffectId::FastMove,
            SkillEnum::SaSpellbreaker => EffectId::Cloud3,
            SkillEnum::SaFlamelauncher => EffectId::SteelBody,
            SkillEnum::SaFrostweapon => EffectId::ReflectShield,
            SkillEnum::SaSeismicweapon => EffectId::FlameLauncher,
            SkillEnum::SaVolcano => EffectId::LandProtector,
            SkillEnum::SaDeluge => EffectId::BottomVo,
            SkillEnum::SaViolentgale => EffectId::BottomDe,
            SkillEnum::SaLandprotector => EffectId::BottomVi,
            SkillEnum::SaDispell => EffectId::SpellBreaker,
            SkillEnum::BdLullaby => EffectId::ChainCombo,
            SkillEnum::BdRichmankim => EffectId::RgCoin,
            SkillEnum::BdEternalchaos => EffectId::BackStap,
            SkillEnum::BdDrumbattlefield => EffectId::TeiHit3,
            SkillEnum::BdRingnibelungen => EffectId::BottomDissonance,
            SkillEnum::BdRokisweil => EffectId::BottomLullaby,
            SkillEnum::BdIntoabyss => EffectId::BottomDrumBattlefield,
            SkillEnum::BdSiegfried => EffectId::BottomRingnibelungen,
            SkillEnum::BaWhistle => EffectId::BottomRokisweil,
            SkillEnum::BaAssassincross => EffectId::BottomIntoAbyss,
            SkillEnum::BaPoembragi => EffectId::BottomSiegfried,
            SkillEnum::BaAppleidun => EffectId::BottomWhistle,
            SkillEnum::DcHumming => EffectId::BottomPoemBragi,
            SkillEnum::DcDontforgetme => EffectId::BottomAppleIdun,
            SkillEnum::DcFortunekiss => EffectId::BottomUglyDance,
            SkillEnum::DcServiceforyou => EffectId::BottomFortuneKiss,
            SkillEnum::ItmTomahawk => EffectId::Mochi,
            SkillEnum::NpcDarkcross => EffectId::Foot3,
            SkillEnum::NpcDarkstrike => EffectId::Foot4,
            SkillEnum::NpcDarkthunder => EffectId::Benedictio,
            SkillEnum::NpcStop => EffectId::GrandCross2,
            SkillEnum::NpcPowerup => EffectId::NpcStop,
            SkillEnum::LkAurablade => EffectId::Vallentine2,
            SkillEnum::LkParrying => EffectId::Blind,
            SkillEnum::HpAssumptio => EffectId::AttackEnergy,
            SkillEnum::HpBasilica => EffectId::BottomGospel,
            SkillEnum::HwMagiccrasher => EffectId::Bash3d2,
            SkillEnum::HwMagicpower => EffectId::Bash,
            SkillEnum::PaPressure => EffectId::Level994,
            SkillEnum::PaSacrifice => EffectId::Vallentine,
            SkillEnum::PaGospel => EffectId::Bash3d,
            SkillEnum::ChTigerfist => EffectId::TeiHit1,
            SkillEnum::ChChaincrush => EffectId::Ef05Val,
            SkillEnum::PfHpconversion => EffectId::MagicCrasher,
            SkillEnum::PfSoulchange => EffectId::LightSphere2,
            SkillEnum::PfSoulburn => EffectId::MagicCrasher2,
            SkillEnum::AscEdp => EffectId::FlowerCast3,
            SkillEnum::AscBreaker => EffectId::Ghost,
            SkillEnum::SnSight => EffectId::EnergyDrain3,
            SkillEnum::SnFalconassault => EffectId::LineLink2,
            SkillEnum::SnSharpshooting => EffectId::LinkLight,
            SkillEnum::SnWindwalk => EffectId::TrueSight,
            SkillEnum::WsMeltdown => EffectId::FalconAssault,
            SkillEnum::WsCartboost => EffectId::TripleAttack2,
            SkillEnum::StChasewalk => EffectId::Slim2,
            SkillEnum::StRejectsword => EffectId::Portal4,
            SkillEnum::CgArrowvulcan => EffectId::Meltdown,
            SkillEnum::CgMoonlit => EffectId::CartBoost,
            SkillEnum::CgMarionette => EffectId::RejectSword,
            SkillEnum::LkSpiralpierce => EffectId::JobLvUp50,
            SkillEnum::LkHeadcrush => EffectId::PinkBody,
            SkillEnum::LkJointbeat => EffectId::Level995,
            SkillEnum::HwNapalmvulcan => EffectId::Level996,
            SkillEnum::ChSoulcollect => EffectId::Bash3d3,
            SkillEnum::PfMindbreaker => EffectId::Bash3d4,
            SkillEnum::PfMemorize => EffectId::PierceBody,
            SkillEnum::PfSpiderweb => EffectId::NapalmValcan,
            SkillEnum::AscMeteorassault => EffectId::SoulBurn,
            SkillEnum::WeBaby => EffectId::BottomFogWall,
            SkillEnum::TkRun => EffectId::Assumptio2,
            SkillEnum::TkStormkick => EffectId::Electric,
            SkillEnum::TkDownkick => EffectId::Rainbow,
            SkillEnum::TkTurnkick => EffectId::Peong,
            SkillEnum::TkCounter => EffectId::Tanji2,
            SkillEnum::TkJumpkick => EffectId::HalfSphere,
            SkillEnum::TkHighjump => EffectId::Baby,
            SkillEnum::SgFeel => EffectId::HitLine4,
            SkillEnum::SgSunWarm => EffectId::DoubleGumGang2,
            SkillEnum::SgMoonWarm => EffectId::DoubleGumGang2,
            SkillEnum::SgStarWarm => EffectId::DoubleGumGang2,
            SkillEnum::SgSunComfort => EffectId::AttackEnergy2,
            SkillEnum::SgMoonComfort => EffectId::AttackEnergy2,
            SkillEnum::SgStarComfort => EffectId::AttackEnergy2,
            SkillEnum::SgHate => EffectId::Devil10,
            SkillEnum::AmBerserkpitcher => EffectId::Potion,
            SkillEnum::SlKaizel => EffectId::M04,
            SkillEnum::SlKaahi => EffectId::ThrowItem4,
            SkillEnum::SlKaupe => EffectId::BlueBody,
            SkillEnum::SlKaite => EffectId::AirTexture,
            SkillEnum::SlStin => EffectId::Hated,
            SkillEnum::SlStun => EffectId::Sma,
            SkillEnum::SlSma => EffectId::BlueHit,
            SkillEnum::SlSwoo => EffectId::M03,
            SkillEnum::SlSke => EffectId::AsuraBody,
            SkillEnum::StPreserve => EffectId::Edp,
            SkillEnum::StFullstrip => EffectId::Lamadan,
            SkillEnum::PfDoublecasting => EffectId::Cartter,
            SkillEnum::HwGanbantein => EffectId::Defender,
            SkillEnum::WsCarttermination => EffectId::Cloud4,
            SkillEnum::CgLongingfreedom => EffectId::Slim,
            SkillEnum::CgHermode => EffectId::GiExplosion,
            SkillEnum::CgTarotcard => EffectId::Slim,
            SkillEnum::CrAciddemonstration => EffectId::TarotCard11,
            SkillEnum::AmTwilight1 => EffectId::ShieldBoomerang2,
            SkillEnum::AmTwilight2 => EffectId::RgCoin2,
            SkillEnum::AmTwilight3 => EffectId::Guard2,
            SkillEnum::GsTripleaction => EffectId::MagicalBullet,
            SkillEnum::GsBullseye => EffectId::SpreadAttack,
            SkillEnum::GsMadnesscancel => EffectId::Stin4,
            SkillEnum::GsAdjustment => EffectId::ThunderStorm2,
            SkillEnum::GsIncreasing => EffectId::NpcStop,
            SkillEnum::GsMagicalbullet => EffectId::PoisonS,
            SkillEnum::GsTracking => EffectId::FlareS,
            SkillEnum::GsDisarm => EffectId::Chemical4,
            SkillEnum::GsRapidshower => EffectId::BlindS,
            SkillEnum::GsDesperado => EffectId::Issen,
            SkillEnum::GsGatlingfever => EffectId::ThunderStorm2,
            SkillEnum::GsDust => EffectId::Stin5,
            SkillEnum::GsFullbuster => EffectId::ItemRain,
            SkillEnum::GsSpreadattack => EffectId::FreezingS,
            SkillEnum::NjSyuriken => EffectId::CookingFail,
            SkillEnum::NjKunai => EffectId::TempOk,
            SkillEnum::NjHuuma => EffectId::TempFail,
            SkillEnum::NjZenynage => EffectId::Hapgyeok,
            SkillEnum::NjTatamigaeshi => EffectId::RgCoin3,
            SkillEnum::NjKasumikiri => EffectId::Bash3d5,
            SkillEnum::NjKirikage => EffectId::MadnessRed,
            SkillEnum::NjBunsinjyutsu => EffectId::ThrowItem7,
            SkillEnum::NjKouenka => EffectId::ThrowItem8,
            SkillEnum::NjKaensin => EffectId::Kirikage,
            SkillEnum::NjBakuenryu => EffectId::Tatami,
            SkillEnum::NjHyousensou => EffectId::ThrowItem9,
            SkillEnum::NjSuiton => EffectId::ThrowItem10,
            SkillEnum::NjHyousyouraku => EffectId::Kasumikiri,
            SkillEnum::NjHuujin => EffectId::Bunsinjyutsu,
            SkillEnum::NjRaigekisai => EffectId::Kouenka,
            SkillEnum::NjIssen => EffectId::Chookgi3,
            SkillEnum::NpcEarthquake => EffectId::WhiteNumber,
            SkillEnum::NpcFirebreath => EffectId::SprayPond,
            SkillEnum::NpcDragonfear => EffectId::PinkNumber,
            SkillEnum::NpcPulsestrike => EffectId::SoulBurn,
            SkillEnum::NpcWidefreeze => EffectId::LexDivina,
            SkillEnum::NpcWidebleeding => EffectId::BubbleDrop,
            SkillEnum::NpcEvilland => EffectId::WideConfuse,
            SkillEnum::NpcCriticalwound => EffectId::CrystalBlue,
            SkillEnum::AllWewish => EffectId::TeiHit1Reverse,
            SkillEnum::CrShrink => EffectId::Food03,
            SkillEnum::AsVenomknife => EffectId::Food04,
            SkillEnum::RgCloseconfine => EffectId::Food06,
            SkillEnum::WzSightblaster => EffectId::Food05,
            SkillEnum::SaElementwater => EffectId::ReflectShield,
            SkillEnum::BaPangvoice => EffectId::QuakeBody4,
            SkillEnum::DcWinkcharm => EffectId::FireHit2,
            SkillEnum::MoBalkyoung => EffectId::Night,
            SkillEnum::SaElementground => EffectId::FlameLauncher,
            SkillEnum::SaElementfire => EffectId::SteelBody,
            SkillEnum::HlifChange => EffectId::PierceBody,
            SkillEnum::HamiCastle => EffectId::Hflimoon2,
            SkillEnum::HamiDefence => EffectId::Hflimoon1,
            SkillEnum::HamiBloodlust => EffectId::Hflimoon3,
            SkillEnum::HfliFleet => EffectId::FastBlueFall90,
            SkillEnum::HfliSpeed => EffectId::FastBlueFall90,
            SkillEnum::HvanExplosion => EffectId::HitDark,
            _ => return None,
        })
    }
}
