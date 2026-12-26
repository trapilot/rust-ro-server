use enum_macro::{WithNumberValue, WithStringValue};

use crate::enums::{EnumWithNumberValue, EnumWithStringValue};

#[derive(WithNumberValue, WithStringValue, Debug, Copy, Clone, PartialEq, Eq)]
pub enum ClientEffectIcon {
    #[value = 0]
    Provoke,
    #[value = 1]
    Endure,
    #[value = 2]
    TwoHandQuicken,
    #[value = 3]
    Concentration,
    #[value = 4]
    Hiding,
    #[value = 5]
    Cloaking,
    #[value = 6]
    EnchantPoison,
    #[value = 7]
    PoisonReact,
    #[value = 8]
    Quagmire,
    #[value = 9]
    Angelus,
    #[value = 10]
    Blessing,
    #[value = 11]
    Crucis,
    #[value = 12]
    IncAgi,
    #[value = 13]
    DecAgi,
    #[value = 14]
    SlowPoison,
    #[value = 15]
    Impositio,
    #[value = 16]
    Suffragium,
    #[value = 17]
    Aspersio,
    #[value = 18]
    Benedictio,
    #[value = 19]
    Kyrie,
    #[value = 20]
    Magnificat,
    #[value = 21]
    Gloria,
    #[value = 22]
    LexAeterna,
    #[value = 23]
    Adrenaline,
    #[value = 24]
    WeaponPerfect,
    #[value = 25]
    OverThrust,
    #[value = 26]
    Maximize,
    #[value = 29]
    TrickDead,
    #[value = 30]
    Shout,
    #[value = 31]
    EnergyCoat,
    #[value = 32]
    BrokenArmor,
    #[value = 33]
    BrokenWeapon,
    #[value = 34]
    Illusion,
    #[value = 35]
    WeightOver50,
    #[value = 36]
    WeightOver90,
    #[value = 37]
    AtthastePotion1,
    #[value = 38]
    AtthastePotion2,
    #[value = 39]
    AtthastePotion3,
    #[value = 40]
    AtthasteInfinity,
    #[value = 41]
    MovhastePotion,
    #[value = 42]
    MovhasteInfinity,
    #[value = 43]
    AutoCounter,
    #[value = 44]
    Splasher,
    #[value = 45]
    AnkleSnare,
    #[value = 46]
    PostDelay,
    #[value = 49]
    Barrier,
    #[value = 50]
    NoEquipWeapon,
    #[value = 51]
    NoEquipShield,
    #[value = 52]
    NoEquipArmor,
    #[value = 53]
    NoEquipHelm,
    #[value = 54]
    ProtectWeapon,
    #[value = 55]
    ProtectShield,
    #[value = 56]
    ProtectArmor,
    #[value = 57]
    ProtectHelm,
    #[value = 58]
    AutoGuard,
    #[value = 59]
    ReflectShield,
    #[value = 60]
    Devotion,
    #[value = 61]
    Providence,
    #[value = 62]
    Defender,
    #[value = 63]
    MagicRod,
    #[value = 64]
    WeaponProperty,
    #[value = 65]
    AutoSpell,
    #[value = 68]
    SpearQuicken,
    #[value = 69]
    Bdplaying,
    #[value = 70]
    Whistle,
    #[value = 71]
    AssassinCross,
    #[value = 72]
    PoemBragi,
    #[value = 73]
    AppleIdun,
    #[value = 74]
    Humming,
    #[value = 75]
    DontForgetMe,
    #[value = 76]
    FortuneKiss,
    #[value = 77]
    ServiceForYou,
    #[value = 78]
    RichManKim,
    #[value = 79]
    EternalChaos,
    #[value = 80]
    DrumBattlefield,
    #[value = 81]
    Ringnibelungen,
    #[value = 82]
    Rokisweil,
    #[value = 83]
    IntoAbyss,
    #[value = 84]
    Siegfried,
    #[value = 85]
    BladeStop,
    #[value = 86]
    ExplosionSpirits,
    #[value = 87]
    SteelBody,
    #[value = 90]
    PropertyFire,
    #[value = 91]
    PropertyWater,
    #[value = 92]
    PropertyWind,
    #[value = 93]
    PropertyGround,
    #[value = 95]
    Stop,
    #[value = 97]
    PropertyUndead,
    #[value = 103]
    AuraBlade,
    #[value = 104]
    Parrying,
    #[value = 105]
    Lkconcentration,
    #[value = 106]
    TensionRelax,
    #[value = 107]
    Berserk,
    #[value = 109]
    Gospel,
    #[value = 110]
    Assumptio,
    #[value = 112]
    GroundMagic,
    #[value = 113]
    MagicPower,
    #[value = 114]
    Edp,
    #[value = 115]
    TrueSight,
    #[value = 116]
    WindWalk,
    #[value = 117]
    Meltdown,
    #[value = 118]
    CartBoost,
    #[value = 119]
    ChaseWalk,
    #[value = 120]
    SwordReject,
    #[value = 121]
    MarionetteMaster,
    #[value = 122]
    Marionette,
    #[value = 124]
    Blooding,
    #[value = 125]
    JointBeat,
    #[value = 126]
    MindBreaker,
    #[value = 127]
    Memorize,
    #[value = 128]
    FogWall,
    #[value = 129]
    SpiderWeb,
    #[value = 130]
    Protectexp,
    #[value = 132]
    AutoBerserk,
    #[value = 133]
    Run,
    #[value = 134]
    Ting,
    #[value = 135]
    StormKickOn,
    #[value = 137]
    DownKickOn,
    #[value = 139]
    TurnKickOn,
    #[value = 141]
    CounterOn,
    #[value = 143]
    DodgeOn,
    #[value = 145]
    Strup,
    #[value = 146]
    PropertyDark,
    #[value = 147]
    Adrenaline2,
    #[value = 148]
    PropertyTelekinesis,
    #[value = 149]
    SoulLink,
    #[value = 150]
    PlusAttackPower,
    #[value = 151]
    PlusMagicPower,
    #[value = 153]
    Kaite,
    #[value = 154]
    Swoo,
    #[value = 156]
    Kaizel,
    #[value = 157]
    Kaahi,
    #[value = 158]
    Kaupe,
    #[value = 159]
    SmaReady,
    #[value = 161]
    OneHandQuicken,
    #[value = 165]
    SgSunWarm,
    #[value = 169]
    SunComfort,
    #[value = 170]
    MoonComfort,
    #[value = 171]
    StarComfort,
    #[value = 173]
    GdskillBattleOrder,
    #[value = 174]
    GdskillRegeneration,
    #[value = 181]
    Preserve,
    #[value = 184]
    Clairvoyance,
    #[value = 186]
    DoubleCasting,
    #[value = 187]
    Gravitation,
    #[value = 188]
    OverThrustMax,
    #[value = 189]
    Longing,
    #[value = 190]
    Hermode,
    #[value = 197]
    CrShrink,
    #[value = 198]
    WzSightBlaster,
    #[value = 199]
    DcWinkCharm,
    #[value = 200]
    RgCconfineM,
    #[value = 201]
    RgCconfineS,
    #[value = 203]
    GsMadnessCancel,
    #[value = 204]
    GsGatlingfever,
    #[value = 205]
    EarthScroll,
    #[value = 206]
    NjUtsusemi,
    #[value = 207]
    NjBunsinjyutsu,
    #[value = 208]
    NjNen,
    #[value = 209]
    GsAdjustment,
    #[value = 210]
    GsAccuracy,
    #[value = 211]
    NjSuiton,
    #[value = 241]
    FoodStr,
    #[value = 242]
    FoodAgi,
    #[value = 243]
    FoodVit,
    #[value = 244]
    FoodDex,
    #[value = 245]
    FoodInt,
    #[value = 246]
    FoodLuk,
    #[value = 247]
    FoodBasicAvoidance,
    #[value = 248]
    FoodBasicHit,
    #[value = 250]
    CashPlusexp,
    #[value = 251]
    CashDeathPenalty,
    #[value = 252]
    CashReceiveItem,
    #[value = 253]
    CashBossAlarm,
    #[value = 271]
    FoodStrCash,
    #[value = 272]
    FoodAgiCash,
    #[value = 273]
    FoodVitCash,
    #[value = 274]
    FoodDexCash,
    #[value = 275]
    FoodIntCash,
    #[value = 276]
    FoodLukCash,
    #[value = 277]
    MerFlee,
    #[value = 278]
    MerAtk,
    #[value = 279]
    MerHp,
    #[value = 280]
    MerSp,
    #[value = 281]
    MerHit,
    #[value = 282]
    SlowCast,
    #[value = 286]
    CriticalWound,
    #[value = 290]
    ProtectDef,
    #[value = 291]
    ProtectMdef,
    #[value = 292]
    HealPlus,
    #[value = 293]
    SLifePotion,
    #[value = 294]
    LLifePotion,
    #[value = 295]
    CriticalPercent,
    #[value = 296]
    PlusAvoidValue,
    #[value = 300]
    AtkerBlood,
    #[value = 301]
    TargetBlood,
    #[value = 302]
    ArmorProperty,
    #[value = 304]
    HellPower,
    #[value = 311]
    Invincible,
    #[value = 312]
    CashPlusonlyjobexp,
    #[value = 316]
    EnchantBlade,
    #[value = 317]
    DeathBound,
    #[value = 318]
    Refresh,
    #[value = 319]
    GiantGrowth,
    #[value = 320]
    StoneHardSkin,
    #[value = 321]
    VitalityActivation,
    #[value = 322]
    FightingSpirit,
    #[value = 323]
    Abundance,
    #[value = 324]
    ReuseMillenniumShield,
    #[value = 326]
    ReuseRefresh,
    #[value = 327]
    ReuseStormBlast,
    #[value = 328]
    VenomImpress,
    #[value = 329]
    Epiclesis,
    #[value = 330]
    Oratio,
    #[value = 331]
    LaudaAgnus,
    #[value = 332]
    LaudaRamus,
    #[value = 333]
    CloakingExceed,
    #[value = 334]
    HallucinationWalk,
    #[value = 335]
    HallucinationWalkPostDelay,
    #[value = 336]
    Renovatio,
    #[value = 337]
    WeaponBlocking,
    #[value = 339]
    RollingCutter,
    #[value = 340]
    Expiatio,
    #[value = 341]
    PoisoningWeapon,
    #[value = 342]
    Toxin,
    #[value = 343]
    Paralyse,
    #[value = 344]
    VenomBleed,
    #[value = 345]
    MagicMushroom,
    #[value = 346]
    DeathHurt,
    #[value = 347]
    Pyrexia,
    #[value = 348]
    OblivionCurse,
    #[value = 349]
    LeechesEnd,
    #[value = 350]
    Duplelight,
    #[value = 351]
    FrostMisty,
    #[value = 352]
    FearBreeze,
    #[value = 353]
    ElectricShocker,
    #[value = 354]
    MarshOfAbyss,
    #[value = 355]
    RecognizedSpell,
    #[value = 356]
    Stasis,
    #[value = 358]
    Wugdash,
    #[value = 359]
    Wugbite,
    #[value = 360]
    Camouflage,
    #[value = 361]
    Acceleration,
    #[value = 362]
    Hovering,
    #[value = 363]
    Summon1,
    #[value = 364]
    Summon2,
    #[value = 365]
    Summon3,
    #[value = 366]
    Summon4,
    #[value = 367]
    Summon5,
    #[value = 372]
    OverheatLimitPoint,
    #[value = 373]
    Overheat,
    #[value = 374]
    ShapeShift,
    #[value = 375]
    InfraredScan,
    #[value = 376]
    MagneticField,
    #[value = 377]
    NeutralBarrier,
    #[value = 378]
    NeutralBarrierMaster,
    #[value = 379]
    StealthField,
    #[value = 380]
    StealthFieldMaster,
    #[value = 381]
    ManuAtk,
    #[value = 382]
    ManuDef,
    #[value = 383]
    SplAtk,
    #[value = 384]
    SplDef,
    #[value = 386]
    ManuMatk,
    #[value = 387]
    SplMatk,
    #[value = 390]
    LgReflectDamage,
    #[value = 391]
    ForceOfVanguard,
    #[value = 396]
    ShieldSpellDef,
    #[value = 397]
    ShieldSpellMdef,
    #[value = 398]
    ShieldSpellRef,
    #[value = 400]
    Exeedbreak,
    #[value = 401]
    Adoramus,
    #[value = 402]
    Prestige,
    #[value = 405]
    Banding,
    #[value = 406]
    EarthDrive,
    #[value = 407]
    Inspiration,
    #[value = 413]
    LightningWalk,
    #[value = 416]
    CursedCircleAtker,
    #[value = 417]
    CursedCircleTarget,
    #[value = 419]
    CrescentElbow,
    #[value = 429]
    Swing,
    #[value = 430]
    SymphonyLove,
    #[value = 431]
    PropertyWalk,
    #[value = 432]
    SpellFist,
    #[value = 433]
    NetherWorld,
    #[value = 434]
    Siren,
    #[value = 436]
    Sircleofnature,
    #[value = 437]
    Cold,
    #[value = 438]
    GloomyDay,
    #[value = 439]
    SongOfMana,
    #[value = 441]
    DanceWithWug,
    #[value = 442]
    RushWindmill,
    #[value = 443]
    EchoSong,
    #[value = 444]
    Harmonize,
    #[value = 445]
    Striking,
    #[value = 446]
    Warmer,
    #[value = 447]
    MoonlitSerenade,
    #[value = 448]
    SaturdayNightFever,
    #[value = 450]
    Analyze,
    #[value = 451]
    LeradsDew,
    #[value = 452]
    MelodyOfSink,
    #[value = 453]
    BeyondOfWarCry,
    #[value = 454]
    UnlimitedHummingVoice,
    #[value = 458]
    FreezeSp,
    #[value = 472]
    AbSecrament,
    #[value = 490]
    VacuumExtreme,
    #[value = 505]
    BandingDefence,
    #[value = 620]
    CrushStrike,
    #[value = 737]
    Burnt,
    #[value = 908]
    ResistPropertyWater,
    #[value = 182]
    ChaseWalk2,
    #[value = 249]
    FoodCriticalSuccessValue,
    #[value = 297]
    AtkerAspd,
    #[value = 303]
    ReuseLimitA,
    #[value = 306]
    ReuseLimitB,
    #[value = 307]
    ReuseLimitC,
    #[value = 308]
    ReuseLimitD,
    #[value = 309]
    ReuseLimitE,
    #[value = 310]
    ReuseLimitF,
    #[value = 313]
    PartyFlee,
    #[value = 314]
    AngelProtect,
    #[value = 325]
    ReuseCrushStrike,
    #[value = 385]
    Reproduce,
    #[value = 393]
    AutoShadowSpell,
    #[value = 394]
    ShadowForm,
    #[value = 399]
    BodyPaint,
    #[value = 403]
    Invisibility,
    #[value = 404]
    DeadlyInfect,
    #[value = 408]
    Enervation,
    #[value = 409]
    Groomy,
    #[value = 410]
    RaisingDragon,
    #[value = 411]
    Ignorance,
    #[value = 412]
    Laziness,
    #[value = 415]
    Unlucky,
    #[value = 418]
    Weakness,
    #[value = 421]
    StripAccessary,
    #[value = 422]
    Manhole,
    #[value = 425]
    GentleTouchEnergyGain,
    #[value = 426]
    GentleTouchChange,
    #[value = 427]
    GentleTouchRevitalize,
    #[value = 428]
    BloodyLust,
    #[value = 455]
    SpellBook1,
    #[value = 456]
    SpellBook2,
    #[value = 457]
    SpellBook3,
    #[value = 461]
    GnCartBoost,
    #[value = 463]
    ThornsTrap,
    #[value = 464]
    BloodSucker,
    #[value = 467]
    FireExpansionSmokePowder,
    #[value = 468]
    FireExpansionTearGas,
    #[value = 470]
    Mandragora,
    #[value = 476]
    Stomachache,
    #[value = 477]
    MysteriousPowder,
    #[value = 478]
    MelonBomb,
    #[value = 479]
    BananaBombSitDownPostDelay,
    #[value = 480]
    PromoteHealthReserch,
    #[value = 481]
    EnergyDrinkReserch,
    #[value = 482]
    ExtractWhitePotionZ,
    #[value = 483]
    Vitata500,
    #[value = 484]
    ExtractSalamineJuice,
    #[value = 485]
    Boost500,
    #[value = 486]
    FullSwingK,
    #[value = 487]
    ManaPlus,
    #[value = 488]
    MustleM,
    #[value = 489]
    LifeForceF,
    #[value = 491]
    SavageSteak,
    #[value = 492]
    CocktailWargBlood,
    #[value = 493]
    MinorBbq,
    #[value = 494]
    SiromaIceTea,
    #[value = 495]
    DroceraHerbSteamed,
    #[value = 496]
    PuttiTailsNoodles,
    #[value = 497]
    BananaBomb,
    #[value = 499]
    SpellBook4,
    #[value = 500]
    SpellBook5,
    #[value = 501]
    SpellBook6,
    #[value = 502]
    SpellBook7,
    #[value = 515]
    CircleOfFire,
    #[value = 516]
    CircleOfFireOption,
    #[value = 517]
    FireCloak,
    #[value = 518]
    FireCloakOption,
    #[value = 519]
    WaterScreen,
    #[value = 520]
    WaterScreenOption,
    #[value = 521]
    WaterDrop,
    #[value = 522]
    WaterDropOption,
    #[value = 523]
    WindStep,
    #[value = 524]
    WindStepOption,
    #[value = 525]
    WindCurtain,
    #[value = 526]
    WindCurtainOption,
    #[value = 527]
    WaterBarrier,
    #[value = 528]
    Zephyr,
    #[value = 529]
    SolidSkin,
    #[value = 530]
    SolidSkinOption,
    #[value = 531]
    StoneShield,
    #[value = 532]
    StoneShieldOption,
    #[value = 533]
    PowerOfGaia,
    #[value = 539]
    Pyrotechnic,
    #[value = 540]
    PyrotechnicOption,
    #[value = 541]
    Heater,
    #[value = 542]
    HeaterOption,
    #[value = 543]
    Tropic,
    #[value = 544]
    TropicOption,
    #[value = 545]
    AquaPlay,
    #[value = 546]
    AquaPlayOption,
    #[value = 547]
    Cooler,
    #[value = 548]
    CoolerOption,
    #[value = 549]
    ChillyAir,
    #[value = 550]
    ChillyAirOption,
    #[value = 551]
    Gust,
    #[value = 552]
    GustOption,
    #[value = 553]
    Blast,
    #[value = 554]
    BlastOption,
    #[value = 555]
    WildStorm,
    #[value = 556]
    WildStormOption,
    #[value = 557]
    Petrology,
    #[value = 558]
    PetrologyOption,
    #[value = 559]
    CursedSoil,
    #[value = 560]
    CursedSoilOption,
    #[value = 561]
    Upheaval,
    #[value = 562]
    UpheavalOption,
    #[value = 563]
    TidalWeapon,
    #[value = 564]
    TidalWeaponOption,
    #[value = 565]
    RockCrusher,
    #[value = 566]
    RockCrusherAtk,
    #[value = 567]
    FireInsignia,
    #[value = 568]
    WaterInsignia,
    #[value = 569]
    WindInsignia,
    #[value = 570]
    EarthInsignia,
    #[value = 574]
    ReuseLimitG,
    #[value = 575]
    ReuseLimitH,
    #[value = 576]
    NeedleOfParalyze,
    #[value = 577]
    PainKiller,
    #[value = 580]
    LightOfRegene,
    #[value = 581]
    OveredBoost,
    #[value = 583]
    OdinsPower,
    #[value = 598]
    GoldeneFerse,
    #[value = 599]
    AngriffsModus,
    #[value = 600]
    TinderBreaker,
    #[value = 601]
    TinderBreakerPostDelay,
    #[value = 602]
    Cbc,
    #[value = 604]
    Eqc,
    #[value = 605]
    MagmaFlow,
    #[value = 606]
    GraniticArmor,
    #[value = 607]
    Pyroclastic,
    #[value = 608]
    VolcanicAsh,
    #[value = 613]
    AllRiding,
    #[value = 614]
    AllRidingReuseLimit,
    #[value = 621]
    MonsterTransform,
    #[value = 624]
    MtfAspd,
    #[value = 625]
    MtfRangeatk,
    #[value = 626]
    MtfMatk,
    #[value = 627]
    MtfMleatked,
    #[value = 628]
    MtfCridamage,
    #[value = 629]
    ReuseLimitMtf,
    #[value = 622]
    Sit,
    #[value = 638]
    SetNumDef,
    #[value = 639]
    SetNumMdef,
    #[value = 645]
    KoJyumonjikiri,
    #[value = 646]
    Meikyousisui,
    #[value = 647]
    AtthasteCash,
    #[value = 651]
    Kyougaku,
    #[value = 652]
    Izayoi,
    #[value = 653]
    Zenkai,
    #[value = 654]
    KgKagehumi,
    #[value = 655]
    Kyomu,
    #[value = 656]
    Kagemusya,
    #[value = 657]
    Zangetsu,
    #[value = 659]
    Gensou,
    #[value = 660]
    Akaitsuki,
    #[value = 669]
    ReuseLimitEcl,
    #[value = 673]
    OnPushCart,
    #[value = 700]
    JpEvent04,
    #[value = 705]
    QuestBuff1,
    #[value = 706]
    QuestBuff2,
    #[value = 707]
    QuestBuff3,
    #[value = 708]
    ReuseLimitRecall,
    #[value = 712]
    ReuseLimitAspdPotion,
    #[value = 719]
    StrangeLights,
    #[value = 779]
    DecorationOfMusic,
    #[value = 793]
    MtfMhp,
    #[value = 794]
    MtfMsp,
    #[value = 795]
    MtfPumpkin,
    #[value = 796]
    MtfHitFlee,
    #[value = 818]
    MtfRangeatk2,
    #[value = 819]
    MtfAspd2,
    #[value = 820]
    MtfMatk2,
    #[value = 191]
    TarotCard,
    #[value = 299]
    AtkerMoveSpeed,
    #[value = 465]
    SporeExplosion,
    #[value = 637]
    HandicapStateNoRecover,
    #[value = 665]
    ActiveMonsterTransform,
    #[value = 668]
    EntryQueueApplyDelay,
    #[value = 671]
    EntryQueueNotifyAdmissionTimeOut,
    #[value = 674]
    HatEffect,
    #[value = 677]
    GlastheimAtk,
    #[value = 678]
    GlastheimDef,
    #[value = 679]
    GlastheimHeal,
    #[value = 680]
    GlastheimHidden,
    #[value = 681]
    GlastheimState,
    #[value = 682]
    GlastheimItemdef,
    #[value = 683]
    GlastheimHpSp,
    #[value = 686]
    GvgGiant,
    #[value = 687]
    GvgGolem,
    #[value = 688]
    GvgStun,
    #[value = 689]
    GvgStone,
    #[value = 690]
    GvgFreez,
    #[value = 691]
    GvgSleep,
    #[value = 692]
    GvgCurse,
    #[value = 693]
    GvgSilence,
    #[value = 694]
    GvgBlind,
    #[value = 696]
    ClanInfo,
    #[value = 702]
    GeffenMagic1,
    #[value = 703]
    GeffenMagic2,
    #[value = 704]
    GeffenMagic3,
    #[value = 713]
    MaxPain,
    #[value = 715]
    FriggSong,
    #[value = 716]
    Offertorium,
    #[value = 717]
    TelekinesisIntense,
    #[value = 718]
    MoonStar,
    #[value = 720]
    FullThrottle,
    #[value = 721]
    Rebound,
    #[value = 722]
    Unlimit,
    #[value = 723]
    KingsGrace,
    #[value = 728]
    SuperStar,
    #[value = 730]
    DarkCrow,
    #[value = 734]
    IllusionDoping,
    #[value = 740]
    FlashCombo,
    #[value = 752]
    BTrap,
    #[value = 753]
    EChain,
    #[value = 754]
    EQdShotReady,
    #[value = 755]
    CMarker,
    #[value = 756]
    HMine,
    #[value = 758]
    PAlter,
    #[value = 759]
    HeatBarrel,
    #[value = 760]
    AntiMBlast,
    #[value = 762]
    SwordClan,
    #[value = 763]
    ArcWandClan,
    #[value = 764]
    GoldenMaceClan,
    #[value = 765]
    CrossbowClan,
    #[value = 815]
    JumpingClan,
    #[value = 822]
    FlowerSmoke,
    #[value = 823]
    Fstone,
    #[value = 824]
    Dailysendmailcnt,
    #[value = 826]
    Ljosalfar,
    #[value = 849]
    HappinessStar,
    #[value = 856]
    DressUp,
    #[value = 857]
    MapleFalls,
    #[value = 863]
    MermaidLonging,
    #[value = 864]
    MagicalFeather,
    #[value = 872]
    TimeAccessory,
    #[value = 893]
    SuStoop,
    #[value = 894]
    CatnipPowder,
    #[value = 896]
    SvRootTwist,
    #[value = 909]
    ResistPropertyGround,
    #[value = 910]
    ResistPropertyFire,
    #[value = 911]
    ResistPropertyWind,
    #[value = 917]
    BiteScar,
    #[value = 918]
    ArcLouseDash,
    #[value = 919]
    TunaParty,
    #[value = 920]
    Shrimp,
    #[value = 921]
    FreshShrimp,
    #[value = 933]
    Suhide,
    #[value = 935]
    DoramBuf01,
    #[value = 936]
    DoramBuf02,
    #[value = 937]
    Spritemable,
    #[value = 950]
    Hiss,
    #[value = 952]
    Nyanggrass,
    #[value = 953]
    Chattering,
    #[value = 961]
    Grooming,
    #[value = 962]
    ProtectionOfShrimp,
    #[value = 963]
    Ep162BuffSs,
    #[value = 964]
    Ep162BuffSc,
    #[value = 965]
    Ep162BuffAc,
    #[value = 992]
    CheerUp,
    #[value = 1001]
    LhzDunN1,
    #[value = 1002]
    LhzDunN2,
    #[value = 1003]
    LhzDunN3,
    #[value = 1004]
    LhzDunN4,
    #[value = 1035]
    LightOfMoon,
    #[value = 1036]
    LightOfSun,
    #[value = 1037]
    LightOfStar,
    #[value = 1038]
    LunarStance,
    #[value = 1039]
    UniverseStance,
    #[value = 1040]
    SunStance,
    #[value = 1041]
    FlashKick,
    #[value = 1042]
    NewMoon,
    #[value = 1043]
    StarStance,
    #[value = 1044]
    Dimension,
    #[value = 1047]
    CreatingStar,
    #[value = 1048]
    FallingStar,
    #[value = 1049]
    Novaexplosing,
    #[value = 1050]
    GravityControl,
    #[value = 1053]
    SoulCollect,
    #[value = 1054]
    SoulReaper,
    #[value = 1055]
    SoulUnity,
    #[value = 1056]
    SoulShadow,
    #[value = 1057]
    SoulFairy,
    #[value = 1058]
    SoulFalcon,
    #[value = 1059]
    Soulgolem,
    #[value = 1060]
    SoulDivision,
    #[value = 1061]
    SoulEnergy,
    #[value = 1062]
    UseSkillSpSpa,
    #[value = 1063]
    UseSkillSpSha,
    #[value = 1064]
    SpSha,
    #[value = 1088]
    EnsembleFatigue,
    #[value = 1095]
    Ancilla,
    #[value = 1107]
    WeaponBlockOn,
    #[value = 1125]
    SoulCurse,
    #[value = 1126]
    SoundOfDestruction,
    #[value = 1141]
    MistyFrost,
    #[value = 1142]
    MagicPoison,
    #[value = 1154]
    Luxanima,
    #[value = 1165]
    HellsPlantArmor,
    #[value = 1169]
    RefTPotion,
    #[value = 1170]
    AddAtkDamage,
    #[value = 1171]
    AddMatkDamage,
}
