# Graph Report - rust-ro-server  (2026-12-04)

## Corpus Check
- 244 files · ~190,038 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 15 file(s) not represented in the graph (top: (none) 6, .toml 3, .puml 3)

## Summary
- 5508 nodes · 13666 edges · 184 communities (147 shown, 37 thin omitted)
- Extraction: 92% EXTRACTED · 8% INFERRED · 0% AMBIGUOUS · INFERRED: 1057 edges (avg confidence: 0.85)
- Token cost: 196,609 total tokens for one docs pass shared by the server and client graphs (code is AST-only, free)

## Main crates and modules

Derived from graph.json (Rust sources only). "Hubs" are the most connected types.

| Crate / dir | Files | Nodes | Hubs |
|---|---|---|---|
| `server` | 142 | 2613 | `Character`, `Server`, `GameEvent`, `GlobalConfigService`, `Notification` |
| `lib/models` | 22 | 1298 | `StatusTypes`, `BonusType`, `StatusSnapshot`, `StatusEffect`, `JobName` |
| `tools` | 9 | 178 | `StructDefinition`, `StructField`, `PacketStructDefinition`, `Condition`, `PacketId` |
| `lib/skills` | 1 | 125 | `SkillBase`, `Skill`, `SkillRequirementResult`, `OffensiveSkill`, `OffensiveSkillBase` |
| `lib/configuration` | 4 | 99 | `SkillConfig`, `Config`, `StatusEffectWuxiaConfig`, `BonusTypeWrapper`, `JobSkillTree` |
| `lib/movement` | 3 | 66 | `Position`, `Movement`, `Movable`, `PathNode`, `PositionPacket` |
| `lib/map-cache` | 1 | 43 | `MapCacheError`, `MapCells`, `Corrupt`, `Io`, `MapCacheSource` |
| `lib/enum_macro` | 8 | 25 |  |
| `lib/packets` | 2 | 23 | `PrettyOutput` |
| `lib/accessor` | 1 | 5 |  |
| `lib/sql` | 1 | 4 |  |
| `lib/metrics` | 1 | 2 |  |

Snapshot scope. Excluded: `config/`, `db/pg.sql`, test fixture data, generated packet and skill sources, the `client_messages`, `effect_id`, `client_effect_icon` and `skill_enums` ID tables, `tools/stat-calc`, `docs/progress`, bonus work-in-progress notes, `.claude/`, license, images and HTML. SQL is not parsed. Community names after the first 30 are derived from their main source file.

## Community Hubs (Navigation)
- models status types
- server status effects
- status effect client tests
- server map notifications
- char request handler tests
- tools packet struct generator
- server GameEvent model
- character service tests
- models job classes
- status effect tests
- server test context and persistence events
- status effect source tests
- server request handler dispatch
- server map instance service
- models bonus types
- models bonus deserialization
- server state and map items
- server mob state and service
- server map and warp loading
- server session and atcommands
- models skill item validation
- server character state
- skills crate base traits
- movement pathfinding
- tools skill code generator
- enum_macro and derive crates
- server map instance events
- status service tests
- server visual debugger
- status effect debuff tests
- configuration
- server character_service
- server char
- server skill_service_test
- server battle_service_test
- server character_repository
- models element
- server repository
- server inventory_service
- models trigger
- notes skills_schema
- models skill
- server map_instance_loop_integration_test
- server inventory_service_test
- server multi_player_simulator
- notes skills_schema
- server server_service_test
- server shop
- server map_instance_view
- server cell
- models weapon
- server mocked_repository
- server global_config_service
- models mob
- server map_instance_service_test
- server map_item
- .github rust
- server assert_helper
- server item_model
- models item
- server status_service
- server mob_model
- server
- skills src
- server packet
- notes skills_schema
- models class
- models item
- models skill
- server script
- server world_loop_test
- server char
- server map_item
- server character_service
- server repository
- server mob_spawn
- server battle_service
- README
- models status
- server item_repository
- server bonus
- server battle_fixture
- notes dbclean
- map-cache src
- models mob
- server request_handler_map_test
- map-cache
- models status_bonus
- configuration bonus_type_wrapper
- map-cache src
- models item
- models item
- server sync_helper
- notes skills_schema
- packets print
- server mob_service_test
- server item_service
- models skill
- skills src
- models mob
- models status_bonus
- server login
- models look
- server script_variable_repository
- models class
- models item
- server client_notification
- notes skills_schema
- models status_bonus
- models unit
- skills src
- server map_instance_view
- server script
- models action
- server proxy
- server test_context_tests
- server warps_loader
- server persistence_error
- models skill
- server request
- server src
- server integration_test
- docker docker-compose
- models cell
- models skill
- notes skills_schema
- models map
- server item_script_handler
- models bonus
- models effect
- models skill
- models weapon
- accessor Cargo
- server global_variable_handler
- account-setup
- configuration serde_helper
- notes monster-attack-implementation-plan
- notes skills_schema
- notes sync-issue
- design status-effects-wuxia
- flat-map
- skills
- models class
- server tasks_queue
- server character
- server debug
- server string
- notes skills_schema
- models item
- models skill
- models skill
- server macro_util
- server packet
- job-config
- models enums
- server character
- notes Skills
- models skill
- models vanish
- server character
- server response
- notes skills_schema
- models enums
- models status_bonus
- server assert_helper
- skills
- notes skills_schema
- scripts test-check-fmt
- docker init
- enum_macro enum_with_mask
- run
- packets

## God Nodes (most connected - your core abstractions)
1. `StatusTypes` - 251 edges
2. `Character` - 232 edges
3. `BonusType` - 217 edges
4. `create_character()` - 166 edges
5. `Server` - 148 edges
6. `GameEvent` - 140 edges
7. `GlobalConfigService` - 118 edges
8. `StatusSnapshot` - 106 edges
9. `Notification` - 106 edges
10. `StatusEffect` - 104 edges

## Surprising Connections (you probably didn't know these)
- `Per-tick status snapshot` --references--> `StatusSnapshot`  [INFERRED]
  docs/status-and-bonus.md → lib/models/src/status.rs
- `CharacterAction enum design` --references--> `CharacterAction`  [INFERRED]
  docs/state-machine-design.md → server/src/server/state/character.rs
- `character_slot_card transaction` --references--> `InventoryRepository`  [INFERRED]
  docs/tasks/handle_slot_card.md → server/src/repository/mod.rs
- `Client notification thread` --references--> `Notification`  [INFERRED]
  docs/Architecture.md → server/src/server/model/events/client_notification.rs
- `MobAttackCharacter map event` --references--> `MapEvent`  [EXTRACTED]
  docs/notes/monster-attack-implementation-plan.md → server/src/server/model/events/map_event.rs

## Import Cycles
- 1-file cycle: `lib/configuration/src/configuration.rs -> lib/configuration/src/configuration.rs`
- 1-file cycle: `tools/generated_fmt.rs -> tools/generated_fmt.rs`
- 1-file cycle: `tools/skills/main.rs -> tools/skills/main.rs`
- 1-file cycle: `lib/models/src/enums/bonus.rs -> lib/models/src/enums/bonus.rs`
- 1-file cycle: `lib/models/src/status_bonus.rs -> lib/models/src/status_bonus.rs`
- 1-file cycle: `server/src/server/script/bonus.rs -> server/src/server/script/bonus.rs`
- 1-file cycle: `server/src/server/service/item_service.rs -> server/src/server/service/item_service.rs`
- 1-file cycle: `server/src/server/service/status_service.rs -> server/src/server/service/status_service.rs`
- 1-file cycle: `server/src/tests/server_service_test.rs -> server/src/tests/server_service_test.rs`
- 1-file cycle: `lib/models/src/enums/item.rs -> lib/models/src/enums/item.rs`
- 1-file cycle: `server/src/server/script/mod.rs -> server/src/server/script/mod.rs`
- 1-file cycle: `server/src/tests/common/sync_helper.rs -> server/src/tests/common/sync_helper.rs`
- 2-file cycle: `tools/packets/main.rs -> tools/packets/packet_db_parser.rs -> tools/packets/main.rs`
- 2-file cycle: `tools/packets/main.rs -> tools/packets/packet_struct_generator.rs -> tools/packets/main.rs`
- 2-file cycle: `lib/models/src/enums/bonus.rs -> lib/models/src/status.rs -> lib/models/src/enums/bonus.rs`
- 2-file cycle: `server/src/server/mod.rs -> server/src/server/script/skill.rs -> server/src/server/mod.rs`
- 2-file cycle: `server/src/server/mod.rs -> server/src/server/service/character/character_service.rs -> server/src/server/mod.rs`
- 2-file cycle: `server/src/server/mod.rs -> server/src/server/service/item_service.rs -> server/src/server/mod.rs`
- 2-file cycle: `lib/movement/src/lib.rs -> lib/movement/src/path.rs -> lib/movement/src/lib.rs`
- 2-file cycle: `server/src/server/game_loop.rs -> server/src/server/mod.rs -> server/src/server/game_loop.rs`

## Hyperedges (group relationships)
- **Event-driven server threads** — docs_architecture_game_loop_thread, claude_map_instance_loop_threads, docs_architecture_persistence_thread, docs_architecture_client_notification_thread [EXTRACTED 1.00]
- **Wuxia status effect pipeline** — docs_design_status_effects_wuxia_status_effect_wuxia_json_config_schema, docs_design_status_effects_wuxia_status_infliction_chance_formula, docs_design_status_effects_wuxia_status_duration_and_dot_formula, docs_design_status_effects_wuxia_skill_statusonhit_config_sources, docs_design_status_effects_wuxia_knockback_with_zc_stopmove [INFERRED 0.85]
- **Combat movement sync fix** — docs_notes_sync_issue_no_stop_packet_on_mob_flinch, docs_state_machine_design_atomic_canmove_tick_timing, docs_state_machine_design_characteraction_enum_design, docs_state_machine_design_mobaction_enum_design, docs_state_machine_design_20_ms_base_tick_alignment [INFERRED 0.85]

## Communities (184 total, 37 thin omitted)

### Community 0 - "models status types"
Cohesion: 0.01
Nodes (244): StatusTypes, Addclassdropitem, Adddamageclass, Adddefclass, Addeff, Addeff2, Addeffonskill, Addeffwhenhit (+236 more)

### Community 1 - "server status effects"
Cohesion: 0.04
Nodes (90): StatusEffectWuxiaConfig, StatusEffectWuxiaEntry, StatusEffect, AllStatusEffect, ArmorBreak, Bleeding, Blind, Burning (+82 more)

### Community 2 - "status effect client tests"
Cohesion: 0.05
Nodes (92): confused_destination(), efst_vals(), knockback_destination(), knockback_dir(), offset_cell(), create_empty_map(), act(), acts() (+84 more)

### Community 3 - "server map notifications"
Cohesion: 0.04
Nodes (47): GAME_TICK_RATE, MAP_LOOP_TICK_RATE, Damage, CharacterUseSkill, CharacterDropItems, MobApplyStatusEffect, MobKnockback, MobLocation (+39 more)

### Community 4 - "char request handler tests"
Cohesion: 0.05
Nodes (78): CityConfig, MapConfig, can_select_character(), delete_cancel_ack(), delete_char_replies(), delete_reserve_ack(), DeleteCancelAck, DeleteCharReplies (+70 more)

### Community 5 - "tools packet struct generator"
Cohesion: 0.07
Nodes (77): path, edition_entry(), EditionEntry, InheritedFromWorkspace, Value, FALLBACK_EDITION, falls_back_to_2021_when_edition_is_missing(), falls_back_to_2021_when_manifest_is_unreadable() (+69 more)

### Community 6 - "server GameEvent model"
Cohesion: 0.03
Nodes (56): New packet handling recipe, Service layer, Client notification thread, CharacterApplyStatusEffect, CharacterAttack, CharacterChangeJobLevel, CharacterChangeLevel, CharacterEnterServer (+48 more)

### Community 7 - "character service tests"
Cohesion: 0.09
Nodes (79): before_each(), before_each_with_latch(), character_hp_regen(), character_increase_stat_point_should_send_ack_packet(), character_kill_monster_should_trigger_map_mob_drop_items_when_autoloot_disabled_and_reward_attacker_with_exp(), character_sp_regen(), CharacterServiceTestContext, FAR_MOB (+71 more)

### Community 8 - "models job classes"
Cohesion: 0.03
Nodes (72): JobName, Acolyte, AcolyteHigh, Alchemist, Archer, ArcherHigh, Assassin, AssassinCross (+64 more)

### Community 9 - "status effect tests"
Cohesion: 0.07
Nodes (56): effect_duration(), create_mob_with_mode(), aggressive_mob(), application(), casting_world(), CHAR_ID, dispelled_units(), finish_cast() (+48 more)

### Community 10 - "server test context and persistence events"
Cohesion: 0.05
Nodes (30): Server, WorldClock, Notification, Area, Char, IncreaseSkillLevel, PersistenceEvent, DeleteItemsFromInventory (+22 more)

### Community 11 - "status effect source tests"
Cohesion: 0.07
Nodes (61): MapInspection, MobAttackCharacter, before_all(), brawler(), brute(), burning(), certain(), character_with() (+53 more)

### Community 12 - "server request handler dispatch"
Cohesion: 0.08
Nodes (48): Server, CharacterSkillUpgrade, CharacterTakeoffEquipItem, CharacterJoinGame, Request, handle_action(), handle_pickup_item(), handle_player_skill_allocation() (+40 more)

### Community 13 - "server map instance service"
Cohesion: 0.06
Nodes (8): DroppedItem, MobDropItems, MapInstanceKey, TasksQueue, MapInstanceService, MapInstanceState, MobSpawnTrack, delayed_tick()

### Community 14 - "models bonus types"
Cohesion: 0.03
Nodes (73): BonusType, AccuracyPercentage, AfterCastDelayPercentage, Agi, AllStats, Atk, AtkBaneAgainstRace, AtkPercentage (+65 more)

### Community 15 - "models bonus deserialization"
Cohesion: 0.03
Nodes (73): Aspd, AspdPercentage, AutospellSkillIdChancePercentage, BreakArmorPercentage, BreakSelfWeaponPercentage, ChanceToInflictStatusComaOnAttackOnClassPercentage, ChanceToInflictStatusOnAttackPercentage, DamageUsingElementPercentage (+65 more)

### Community 16 - "server state and map items"
Cohesion: 0.05
Nodes (6): Position, PositionPacket, CharacterChangeMap, MapItem, MapItemSnapshot, ServerState

### Community 17 - "server mob state and service"
Cohesion: 0.05
Nodes (8): manhattan_distance(), MobAIAction, Attack, Move, MobService, Mob, MobMovement, MobTiming

### Community 18 - "server map and warp loading"
Cohesion: 0.04
Nodes (14): MAPS, Header, MAPCACHE_EXT, MapLoader, Map, MAP_EXT, RANDOM_CELL, Script (+6 more)

### Community 19 - "server session and atcommands"
Cohesion: 0.06
Nodes (32): ReplaySession, HashMap<u32, Arc<Session>>, PACKET_TO_RECORDS, Position, Session, SessionRecord, SessionRecordEntry, SessionsIter (+24 more)

### Community 20 - "models skill item validation"
Cohesion: 0.03
Nodes (67): UseSkillFailure, Ancilla, AncillaNumover, ApInsufficient, BlueGemstone, Canonball, Cart, ChorusSpInsufficient (+59 more)

### Community 21 - "server character state"
Cohesion: 0.04
Nodes (5): Attack, PendingSkill, SkillInUse, Character, InventoryIter

### Community 23 - "movement pathfinding"
Cohesion: 0.06
Nodes (32): Movable, Movement, allowed_dirs(), assert_valid_path(), backs_out_of_dead_end(), block(), BLOCKED, client_side_heuristic() (+24 more)

### Community 24 - "tools skill code generator"
Cohesion: 0.11
Nodes (55): BonusPerLevel, SkillConfig, ASC_METEORASSAULT, generate_as_any(), generate_as_ground_skill(), generate_as_interactive_skill(), generate_as_offensive_skill(), generate_as_passive_skill() (+47 more)

### Community 25 - "enum_macro and derive crates"
Cohesion: 0.08
Nodes (24): getters_all_fields(), is_a_number(), setters(), setters_all_fields(), with_eq(), with_hash(), with_number_value(), stackable_enum() (+16 more)

### Community 26 - "server map instance events"
Cohesion: 0.05
Nodes (18): MapInstanceLoop, MapEvent, AdminKillAllMobs, AdminTogglePauseMobMovement, CharDropItems, InsertCharToMap, Inspect, MobApplyStatusEffect (+10 more)

### Community 27 - "status service tests"
Cohesion: 0.07
Nodes (47): test_attack_element(), test_damage_character_attack_mob_melee(), test_size_modifier(), equip_item(), equip_item_from_id_with_cards(), equip_item_from_name(), equip_item_from_name_with_cards(), equip_item_with_cards_and_refinement() (+39 more)

### Community 28 - "server visual debugger"
Cohesion: 0.06
Nodes (7): FrameHistory, View, Window, CharacterTabState, ReplaySelectionResponse, ReplaySessionPanel, VisualDebugger

### Community 29 - "status effect debuff tests"
Cohesion: 0.10
Nodes (54): SkillStatusOnHit, StatusEffectApplication, publish(), apply_stat_down_hit_flee_def(), aspd_stat_down(), assert_close(), chance(), char_snapshot_stat_down_speed() (+46 more)

### Community 30 - "configuration"
Cohesion: 0.05
Nodes (40): BaseLevelRequirement, DEFAULT_LOG_LEVEL, deserialize_ammo_flags(), deserialize_bonus_flags(), deserialize_copy_flags(), deserialize_damage_flags(), deserialize_flags(), deserialize_skill_cast_time_delay_flags() (+32 more)

### Community 31 - "server character_service"
Cohesion: 0.07
Nodes (4): CharacterKillMonster, CharacterUpdateStat, CharacterService, chain_packets()

### Community 32 - "server char"
Cohesion: 0.04
Nodes (15): build_starting_maps_packet(), CHAR_DELETE_DELAY_SECONDS, DELETE_CANCEL_RESULT_FAILURE, DELETE_CANCEL_RESULT_SUCCESS, DELETE_RESERVE_RESULT_DB_ERROR, DELETE_RESERVE_RESULT_DISABLED, DELETE_RESERVE_RESULT_SUCCESS, ENTER_SERVER_ACK_TIMEOUT (+7 more)

### Community 33 - "server skill_service_test"
Cohesion: 0.06
Nodes (17): SkillCasted, SkillService, equip_item_from_id(), takeoff_weapon(), create_mob(), before_each(), before_each_with_latch(), offensive_skill_calculate_damage() (+9 more)

### Community 34 - "server battle_service_test"
Cohesion: 0.06
Nodes (17): battle_test_cases(), BattleServiceTestContext, before_each(), before_each_with_latch(), test_attack_element_modifiers(), test_attack_should_not_attack_if_there_is_delay(), test_attack_when_repeat_attack_is_false_should_clear_attack(), test_attack_when_repeat_attack_is_true_should_not_clear_attack() (+9 more)

### Community 35 - "server character_repository"
Cohesion: 0.06
Nodes (5): PgRepository, CharacterRepository, CharacterInfoNeoUnionWrapped, CharInsertModel, CharSelectModel

### Community 36 - "models element"
Cohesion: 0.06
Nodes (34): Element, AllElement, Ammo, Dark, Earth, Endowed, Fire, Ghost (+26 more)

### Community 37 - "server repository"
Cohesion: 0.09
Nodes (12): DatabaseConfig, PgRepository, PgRepository, HotKeyRepository, LoginRepository, MobRepository, PgRepository, Repository (+4 more)

### Community 38 - "server inventory_service"
Cohesion: 0.08
Nodes (9): CharacterAddItems, CharacterEquipItem, CharacterRemoveItem, CharacterRemoveItems, CharacterSlotCard, CharacterUpdateWeight, CharacterUpdateZeny, InventoryService (+1 more)

### Community 39 - "models trigger"
Cohesion: 0.06
Nodes (20): Bitflag derive macros, MobClass, All, Boss, Guardian, Normal, EnumWithNumberValue, EnumWithStringValue (+12 more)

### Community 40 - "notes skills_schema"
Cohesion: 0.05
Nodes (43): properties, required, type, allowOnMado, allowOnWarg, allowWhenHidden, allowWhenPerforming, alterRangeRadius (+35 more)

### Community 41 - "models skill"
Cohesion: 0.05
Nodes (42): SkillFlags, AllowOnMado, AllowOnWarg, Allowwhenhidden, Allowwhenperforming, AlterRangeRadius, AlterRangeResearchTrap, AlterRangeShadowJump (+34 more)

### Community 42 - "server map_instance_loop_integration_test"
Cohesion: 0.11
Nodes (33): character_join_game(), mob_move_notification_count(), cells_are_readable_off_the_loop_and_shared_with_the_state(), concurrency_testKillMonsterWhileMoving(), empty_map_instance(), game_loop_is_not_notified_before_the_view_is_published(), instance_with_published_item(), join_the_shared_instance() (+25 more)

### Community 43 - "server inventory_service_test"
Cohesion: 0.14
Nodes (37): add_item_in_inventory(), add_items_in_inventory(), create_inventory_item(), before_each(), before_each_with_latch(), InventoryServiceTestContext, test_add_items_in_inventory_should_add_items_in_memory_save_added_item_in_database(), test_add_items_in_inventory_should_trigger_update_weight() (+29 more)

### Community 44 - "server multi_player_simulator"
Cohesion: 0.07
Nodes (12): Map instance loop threads, Server state and map instance state, MultiPlayerSimulator, SimlatorEvent, AddSession, SessionReplay, SessionReplayStop, SimulatedSession (+4 more)

### Community 45 - "notes skills_schema"
Cohesion: 0.05
Nodes (40): type, type, items, type, type, type, type, type (+32 more)

### Community 46 - "server server_service_test"
Cohesion: 0.16
Nodes (36): create_empty_map_instance(), create_empty_server_state(), ATTACK_TICK, attack_view_character_attack_reads_view_once(), attack_view_missing_instance_clears_attack(), attack_view_missing_mob_clears_attack(), attack_view_out_of_range_moves_toward_mob(), attack_view_stress_mob_removed_concurrently() (+28 more)

### Community 47 - "server shop"
Cohesion: 0.08
Nodes (3): PlayerInteractionScriptHandler, VM_THREAD_CONSTANT_INDEX_NPC_ID, PlayerInteractionScriptHandler

### Community 48 - "server map_instance_view"
Cohesion: 0.08
Nodes (12): MapInstanceView, MobView, ToMapItemSnapshot, MobAction, Attacking, Chasing, Flinching, Idle (+4 more)

### Community 49 - "server cell"
Cohesion: 0.09
Nodes (12): MyBorrowRef, MyBorrowRef<'b>, MyBorrowRefMut, MyBorrowRefMut<'b>, MyRef, MyRef<'b, T>, MyRef<'_, T>, MyRefMut (+4 more)

### Community 50 - "models weapon"
Cohesion: 0.06
Nodes (35): WeaponType, AllWeaponType, Axe1H, Axe2H, Book, Bow, Dagger, DoubleAa (+27 more)

### Community 51 - "server mocked_repository"
Cohesion: 0.08
Nodes (5): PgRepository, InventoryRepository, InventoryItemModel, InventoryItemUpdate, MockedRepository

### Community 52 - "server global_config_service"
Cohesion: 0.08
Nodes (8): Config, JobConfig, RangeTuple, ServerConfig, CONFIGS, GlobalConfigService, SERVICE_INSTANCE, SERVICE_INSTANCE_INIT

### Community 53 - "models mob"
Cohesion: 0.06
Nodes (18): MobMode, Aggressive, Angry, Assist, Boss, CanAttack, CanMove, CastSensorChase (+10 more)

### Community 54 - "server map_instance_service_test"
Cohesion: 0.16
Nodes (33): create_empty_map_instance_state(), mob_view_reports_what_the_mob_reports(), before_each(), before_each_with_latch(), cell_of(), MapInstanceServiceTestContext, MOB_A, mob_at() (+25 more)

### Community 55 - "server map_item"
Cohesion: 0.06
Nodes (15): LoadedScripts, Script, SCRIPT_CONF_FILE, SCRIPT_ROOT_PATH, ScriptLoader, DroppedItem, MapItemType, Character (+7 more)

### Community 56 - ".github rust"
Cohesion: 0.08
Nodes (30): pipeline.sh script, runs-on, steps, runs-on, steps, env, CARGO_TERM_COLOR, runs-on (+22 more)

### Community 57 - "server assert_helper"
Cohesion: 0.09
Nodes (26): assert_vecs_equal(), contains_packet(), get_sent_notification(), has_sent_notification(), assert_eq_with_variance!, assert_not_sent_packet_in_current_packetver!, assert_sent_packet_in_current_packetver!, assert_sent_persistence_event! (+18 more)

### Community 58 - "server item_model"
Cohesion: 0.09
Nodes (5): DBItemType, DBWeaponType, ItemModel, ItemModels, Vec<ItemModel>

### Community 59 - "models item"
Cohesion: 0.09
Nodes (11): Wearable, WearAmmo, WearAmmoSnapshot, WearGearSnapshot, WearWeapon, WearWeaponSnapshot, Look, debug_in_game_chat() (+3 more)

### Community 60 - "server status_service"
Cohesion: 0.11
Nodes (4): SERVICE_INSTANCE, SERVICE_INSTANCE_INIT, StatusService, test_snapshot_bonuses_have_temporary_bonuses()

### Community 61 - "server mob_model"
Cohesion: 0.09
Nodes (7): KnownSkill, PgRepository, Drop, MobModel, MobModels, Vec<MobModel>, StatusFromDb

### Community 64 - "server packet"
Cohesion: 0.11
Nodes (21): ack_req_name_all_keeps_gid_and_name_before_title_packet(), ack_req_name_all_packet_id_by_packetver(), ack_req_name_all_switches_exactly_at_cutoff(), ACK_REQ_NAME_ALL_WITH_TITLE_SINCE, build_ack_req_name_all(), build_notify_act(), build_notify_map_property(), notify_act_is_parsed_back_with_same_fields() (+13 more)

### Community 65 - "notes skills_schema"
Cohesion: 0.09
Nodes (29): items, type, items, type, items, type, items, type (+21 more)

### Community 66 - "models class"
Cohesion: 0.07
Nodes (28): EquipClassFlag, Acolyte, Alchemist, All, Archer, Assassin, Bard, Blacksmith (+20 more)

### Community 67 - "models item"
Cohesion: 0.07
Nodes (29): ItemGroup, Accesory, Bluebox, Box, Candy, Cardalbum, Cookiebag, Findingore (+21 more)

### Community 68 - "models skill"
Cohesion: 0.07
Nodes (29): SkillState, Cart, CartBoost, ElementalSpirit, ElementalSpirit2, ExplosionSpirits, Falcon, Hidding (+21 more)

### Community 69 - "server script"
Cohesion: 0.15
Nodes (10): CharacterChangeJob, CharacterUpdateLook, MapScriptHandler, PlayerInteractionScriptHandler, PlayerScriptHandler, SERVICE_INSTANCE, SERVICE_INSTANCE_INIT, Value (+2 more)

### Community 70 - "server world_loop_test"
Cohesion: 0.19
Nodes (25): loop_barrier_ack_without_receiver_does_not_panic(), select_char_loads_after_pending_leave_save(), CHAR_ID, character_move(), claim_state_owner_twice_from_other_thread_panics(), count_player_moves(), duplicate_destination_move_still_cancels_attack(), duplicate_moves_do_not_stall_walk() (+17 more)

### Community 71 - "server char"
Cohesion: 0.12
Nodes (5): ProxyConfig, CharProxy, MapProxy, PacketHandler, Proxy

### Community 72 - "server map_item"
Cohesion: 0.09
Nodes (7): CHARACTER_MAX_MAP_ITEM_ID, MAP_INSTANCE_MAX_MAP_ITEM_ID, MapItems, UNKNOWN_MAP_ITEM, ServerBuilder, dir_with_only(), load_maps_registers_the_tanthu_login_map()

### Community 73 - "server character_service"
Cohesion: 0.08
Nodes (3): CharacterZeny, SaveCharacterPosition, EFST_MIN_REMAIN_MS

### Community 74 - "server repository"
Cohesion: 0.09
Nodes (6): ScriptVariableRepository, AccountRegNum, AccountRegStr, CharRegNum, CharRegStr, ServerRegStr

### Community 75 - "server mob_spawn"
Cohesion: 0.10
Nodes (9): MOB_CONF_FILE, MobSpawnLoader, PARALLEL_EXECUTIONS, NpcLoaderTrait, MobSpawn, MobType, Miniboss, Monster (+1 more)

### Community 76 - "server battle_service"
Cohesion: 0.14
Nodes (7): BattleResultMode, Normal, TestMax, TestMin, BattleService, SERVICE_INSTANCE, SERVICE_INSTANCE_INIT

### Community 77 - "README"
Cohesion: 0.08
Nodes (16): Repository pattern with sqlx raw SQL, Contribution design requirement, Packet database file, rAthena script interpreter, Game loop thread, Persistence thread, purchaseitems script command, Card slotting packet task (+8 more)

### Community 79 - "server item_repository"
Cohesion: 0.11
Nodes (5): PgRepository, ItemRepository, GetItemModel, ItemBuySellModel, ScriptService

### Community 81 - "server battle_fixture"
Cohesion: 0.13
Nodes (8): BonusTypeWrapper, BattleFixture, Card, deserialize_equipments(), Equipment, Equipments, EquipmentVisitor, SkillLevel

### Community 82 - "notes dbclean"
Cohesion: 0.08
Nodes (16): entries, fs, ids, input, keysWithIssue, original, uniqueKey, aliases (+8 more)

### Community 83 - "map-cache src"
Cohesion: 0.12
Nodes (18): bordered_cells(), compress(), decode_cells(), MapCacheEntry, mcache_bytes(), MCACHE_EXT, MCACHE_HEADER_LEN, MCACHE_VERSION (+10 more)

### Community 84 - "models mob"
Cohesion: 0.08
Nodes (24): MobGroup, Battlefield, BioLab, Clocktower, Faceworm, Goblin, Golem, Guardian (+16 more)

### Community 85 - "server request_handler_map_test"
Cohesion: 0.14
Nodes (18): name_request_lookup_id(), create_mpsc(), ACCOUNT_ID, CHAR_ID, MOB_ID, mob_sharing_an_id_with_another_account_stays_a_mob(), name_for_request(), name_request_for_mob_id_is_unchanged() (+10 more)

### Community 86 - "map-cache"
Cohesion: 0.11
Nodes (7): Counter, decode_hex(), GRF_DATA_PATH, main(), MAP_CACHE_PATH, NO_WATER, PARALLEL_EXECUTIONS

### Community 87 - "models status_bonus"
Cohesion: 0.11
Nodes (13): Restore temporary bonuses on login, sc_data table, Temporary bonus persistence task, BonusExpiry, Counter, Never, Time, StatusBonusState (+5 more)

### Community 88 - "configuration bonus_type_wrapper"
Cohesion: 0.13
Nodes (9): BonusTypeWrapperVisitor, parse(), sc_value(), wide_pct_all_widened_variants_kept(), wide_pct_atk_300_kept(), wide_pct_i16_overflow_rejected(), wide_pct_i8_bounds_accepted(), wide_pct_i8_overflow_rejected() (+1 more)

### Community 89 - "map-cache src"
Cohesion: 0.20
Nodes (20): assert_payload(), committed_tanthu_map_is_a_walkable_64x64_field_with_a_blocked_border(), cross_validates_real_containers_when_paths_are_set(), inflate_cells(), list_rathena_cache(), MapCacheError, ChecksumMismatch, Corrupt (+12 more)

### Community 90 - "models item"
Cohesion: 0.09
Nodes (23): EquipmentLocation, Accessory, AccessoryLeft, AccessoryRight, Ammo, Armor, CostumeGarment, CostumeHeadLow (+15 more)

### Community 91 - "models item"
Cohesion: 0.09
Nodes (14): ItemType, Ammo, Armor, Card, Cash, Etc, Healing, Max (+6 more)

### Community 92 - "server sync_helper"
Cohesion: 0.17
Nodes (8): CountDownLatch, IncrementLatch, LATCH_TIMEOUT, test_countdown_should_wait_until_timeout_if_condition_not_satisfied(), test_countdown_should_wait_when_condition_is_satisfied_before_timeout(), test_increment_should_return_immediately_when_count_exceeds_expected(), test_increment_should_wait_until_timeout_if_condition_not_satisfied(), test_increment_should_wait_when_condition_is_satisfied_before_timeout()

### Community 93 - "notes skills_schema"
Cohesion: 0.09
Nodes (22): ammoAmount, ammoFlags, ammoFlagsamount, hpcost, hpcostPerLevel, hpRateCost, hpratePerLevel, itemcost (+14 more)

### Community 94 - "packets print"
Cohesion: 0.12
Nodes (10): [char], [i16], [i32], [i8], pretty_output_primitive_array(), PrettyOutput, [u16], [u32] (+2 more)

### Community 95 - "server mob_service_test"
Cohesion: 0.33
Nodes (21): create_test_mob_status(), aggressive_mode(), before_each(), create_character_snapshot(), create_mob_with_mode_at(), MobServiceTestContext, passive_mode(), test_aggressive_mob_attacks_player_in_attack_range() (+13 more)

### Community 96 - "server item_service"
Cohesion: 0.15
Nodes (3): CharacterUseItem, ItemService, test_initialize_items_with_static_bonus()

### Community 97 - "models skill"
Cohesion: 0.10
Nodes (21): SkillUnitType, CrazyWeedImmune, Dance, Dualmode, Ensemble, HiddenTrap, KnockbackGroup, Max (+13 more)

### Community 98 - "skills src"
Cohesion: 0.13
Nodes (10): GroundSkill, GroundSkillBase, InteractiveSkill, InteractiveSkillBase, PassiveSkill, PassiveSkillBase, PerformanceSkill, PerformanceSkillBase (+2 more)

### Community 99 - "models mob"
Cohesion: 0.10
Nodes (19): MobRace, All, Angel, Brute, DemiHuman, Demon, Dragon, Fish (+11 more)

### Community 100 - "models status_bonus"
Cohesion: 0.30
Nodes (12): StatusBonusSource, Item, PassiveSkill, Skill, test_merge_empty_collections(), test_merge_from_empty(), test_merge_into_empty(), test_merge_mixed_scenarios() (+4 more)

### Community 102 - "models look"
Cohesion: 0.11
Nodes (14): LookType, Body, ClothesColor, Hair, HairColor, HeadBottom, HeadMid, HeadTop (+6 more)

### Community 104 - "models class"
Cohesion: 0.11
Nodes (16): JobFamily, Acolyte, Archer, Assassin, Bard, Dancer, Gunslinger, Mage (+8 more)

### Community 105 - "models item"
Cohesion: 0.11
Nodes (17): ItemClass, All, Baby, Normal, Upper, ItemTradeFlag, NoAuction, NoCart (+9 more)

### Community 106 - "server client_notification"
Cohesion: 0.12
Nodes (5): AreaNotification, AreaNotificationRangeType, Fov, Map, CharNotification

### Community 107 - "notes skills_schema"
Cohesion: 0.12
Nodes (17): type, alternateId, flag, id, interval, layout, layoutPerLevel, range (+9 more)

### Community 108 - "models status_bonus"
Cohesion: 0.15
Nodes (4): size_of_status_bonus(), StatusBonus, StatusBonuses, Vec<StatusBonus>

### Community 109 - "models unit"
Cohesion: 0.12
Nodes (17): SkillUnit, UnitTargetType, All, Ally, Enemy, Friend, Guild, Guildally (+9 more)

### Community 112 - "server script"
Cohesion: 0.20
Nodes (7): GlobalVariableEntry, GlobalVariableScope, AccountTemporary, CharTemporary, ScriptGlobalVariableStore, VM_THREAD_CONSTANT_INDEX_ACCOUNT_ID, VM_THREAD_CONSTANT_INDEX_CHAR_ID

### Community 113 - "models action"
Cohesion: 0.12
Nodes (16): ActionType, Attack, AttackCritical, AttackLucky, AttackMultiple, AttackMultipleCritical, AttackMultipleNomotion, AttackNomotion (+8 more)

### Community 115 - "server test_context_tests"
Cohesion: 0.34
Nodes (13): item_composition_raw(), packetver(), save_position(), sprite_change_raw(), test_context(), test_wait_for_persistence_event_should_accept_event_arriving_after_previous_200ms_latch(), test_wait_for_persistence_event_should_accept_event_received_before_waiting(), test_wait_for_persistence_event_should_fail_when_only_a_different_event_is_received() (+5 more)

### Community 116 - "server warps_loader"
Cohesion: 0.15
Nodes (5): NpcLoader, PARALLEL_EXECUTIONS, WARP_CONF_FILE, WARP_ROOT_PATH, WarpLoader

### Community 118 - "models skill"
Cohesion: 0.13
Nodes (15): SkillDamageType, Critical, Endure, LucyDodge, MultiHit, MultiHitCritical, MultiHitEndure, Normal (+7 more)

### Community 120 - "server src"
Cohesion: 0.23
Nodes (9): compile_item_scripts(), configs(), create_script_vm(), load_scripts(), main(), MAP_DIR, MOB_ROOT_PATH, setup_logger() (+1 more)

### Community 121 - "server integration_test"
Cohesion: 0.20
Nodes (5): INIT, MOB_MOVE_NOTIFICATIONS, SERVER, SERVER_RUNTIME, SHARED_CHARACTER

### Community 122 - "docker docker-compose"
Cohesion: 0.14
Nodes (13): PGDATA, POSTGRES_PASSWORD, POSTGRES_USER, name, container_name, environment, image, ports (+5 more)

### Community 123 - "models cell"
Cohesion: 0.14
Nodes (14): CellType, Basilica, Boot, Icewall, LandProtector, Mob, NoChat, NoIceWall (+6 more)

### Community 124 - "models skill"
Cohesion: 0.14
Nodes (14): SkillDamageFlags, Critical, Ignoreatkcard, Ignoredefcard, Ignoredefense, Ignoreelement, Ignoreflee, Ignorelongcard (+6 more)

### Community 125 - "notes skills_schema"
Cohesion: 0.15
Nodes (13): properties, required, type, critical, damageflags, ignoreAtkCard, ignoreDefCard, ignoreDefense (+5 more)

### Community 126 - "models map"
Cohesion: 0.15
Nodes (13): MapPropertyFlags, CountPk, IsBattleground, IsGuild, IsNoCostum, IsNoLockOn, IsParty, IsSiege (+5 more)

### Community 127 - "server item_script_handler"
Cohesion: 0.23
Nodes (3): load_constant(), DynamicItemScriptHandler, DynamicItemScriptHandler<'character>

### Community 128 - "models bonus"
Cohesion: 0.24
Nodes (8): PhysicalDamageAgainstElementPercentage, Str, round_trip(), test_get_bonus(), test_merge_bonus(), wide_pct_sc_data_round_trip_atk_vitdef_item_regen(), wide_pct_sc_data_round_trip_negative(), wide_pct_sc_data_round_trip_speed()

### Community 129 - "models effect"
Cohesion: 0.17
Nodes (11): Effect, BaseLevelUp, GameOver, JobLevelUp, PharmacyFailure, PharmacySuccess, RefineFailure, RefineSuccess (+3 more)

### Community 130 - "models skill"
Cohesion: 0.20
Nodes (8): SkillTargetType, Friend, Ground, MySelf, Party, Passive, Target, Trap

### Community 131 - "models weapon"
Cohesion: 0.17
Nodes (12): AmmoType, Arrow, Bullet, Cannonball, Dagger, Grenade, Kunai, MaxType (+4 more)

### Community 132 - "accessor Cargo"
Cohesion: 0.30
Nodes (12): accessor, configuration, enum_macro, map-cache, metrics, models, movement, packets (+4 more)

### Community 134 - "account-setup"
Cohesion: 0.25
Nodes (6): Character, Equipment, generate_placeholder(), generate_player_name(), main(), Skill

### Community 135 - "configuration serde_helper"
Cohesion: 0.31
Nodes (5): deserialize_number_enum(), deserialize_optional_string_enum(), deserialize_string_enum(), serialize_optional_string_enum(), serialize_string_enum()

### Community 136 - "notes monster-attack-implementation-plan"
Cohesion: 0.22
Nodes (11): Mob attack timing and damage, Monster AI state machine, Monster AI type presets, Monster detection and targeting, Monster mode bitflags, Assist mob behavior, CharacterDamage game loop handler, MobAttackCharacter map event (+3 more)

### Community 137 - "notes skills_schema"
Cohesion: 0.22
Nodes (11): properties, required, type, properties, required, type, castdelayflags, casttimeflags (+3 more)

### Community 138 - "notes sync-issue"
Cohesion: 0.22
Nodes (9): Attack queue versus movement race, Attack tick initialization bug, Combat movement sync issues, Tick rate mismatch 16 20 40 ms, Walk delay formula, 20 ms base tick alignment, CharacterAction enum design, MobAction enum design (+1 more)

### Community 139 - "design status-effects-wuxia"
Cohesion: 0.22
Nodes (9): Five element counter cycle, Wuxia status effect design, Knockback with ZC_STOPMOVE, Skill statusOnHit config sources, Status duration and DoT formula, Status effect implementation task list, Status effect inventory gap on server, status_effect_wuxia.json config schema (+1 more)

### Community 140 - "flat-map"
Cohesion: 0.27
Nodes (6): border_is_blocked_and_interior_walkable(), flat_cells(), GAT_BLOCKED, GAT_WALKABLE, main(), run()

### Community 141 - "skills"
Cohesion: 0.31
Nodes (10): JobSkillTree, class_name(), generate_skills_enum(), generate_skills_enum_to_object(), load_skill_tree_sorted_by_name(), main(), skill_tree_is_sorted_by_job_name(), to_enum_name() (+2 more)

### Community 142 - "models class"
Cohesion: 0.20
Nodes (9): JOB_2_1_MASK, JOB_2_2_MASK, JOB_BABY_MASK, JOB_BASE_MASK, JOB_OTHER, JOB_TRANS_2_1_MASK, JOB_TRANS_2_2_MASK, JOB_TRANS_MASK (+1 more)

### Community 145 - "server debug"
Cohesion: 0.20
Nodes (3): WearAmmoForDisplay<'a>, WearGearForDisplay<'a>, WearWeaponForDisplay<'a>

### Community 146 - "server string"
Cohesion: 0.20
Nodes (3): &str, String, StringUtil

### Community 147 - "notes skills_schema"
Cohesion: 0.22
Nodes (8): properties, skills, required, $schema, items, type, title, type

### Community 148 - "models item"
Cohesion: 0.22
Nodes (9): ItemFlag, BindOnEquip, BuyingStore, Container, DeadBranch, DropAnnounce, DropEffect, NoConsume (+1 more)

### Community 149 - "models skill"
Cohesion: 0.22
Nodes (7): SkillCastTimeDelayType, IgnoreDex, IgnoreItemBonus, IgnoreStatus, SkillCopyType, Plagiarism, Reproduce

### Community 150 - "models skill"
Cohesion: 0.22
Nodes (9): UseSkillFailureClientSideType, NoAlligning, NoChat, NoEmotion, NoParty, NoPking, NoShout, NoSit (+1 more)

### Community 151 - "server macro_util"
Cohesion: 0.22
Nodes (8): cast!, elapsed!, mutex_lock!, read_lock!, socket_send!, socket_send_deprecated!, socket_send_raw!, write_lock!

### Community 152 - "server packet"
Cohesion: 0.33
Nodes (6): debug_packets(), debug_packets_from_vec(), PacketDirection, Backward, Forward, print_packet()

### Community 153 - "job-config"
Cohesion: 0.39
Nodes (6): InternalJobConfig, InternalJobsConfig, JobLevel, generate_base_hp(), generate_base_sp(), main()

### Community 155 - "server character"
Cohesion: 0.25
Nodes (7): CharacterAction, Attacking, Dead, Idle, Moving, Sitting, UsingSkill

### Community 156 - "notes Skills"
Cohesion: 0.29
Nodes (6): Five skill categories, Skill bonus db structure, Skill modifiers from skills items and cards, Bonus sources items passive supportive skills, Pre-re item script bonus frequency survey, Character status sources

### Community 157 - "models skill"
Cohesion: 0.29
Nodes (6): SkillType, Interactive, Offensive, Passive, Performance, Support

### Community 158 - "models vanish"
Cohesion: 0.29
Nodes (6): VanishType, Die, Loggout, OutOfSight, Teleport, TrickDead

### Community 161 - "notes skills_schema"
Cohesion: 0.33
Nodes (6): properties, required, type, copyflags, plagiarism, reproduce

### Community 163 - "models status_bonus"
Cohesion: 0.40
Nodes (5): StatusBonusFlag, Default, Icon, Persist, Unique

### Community 166 - "skills"
Cohesion: 0.60
Nodes (3): ItemModel, ItemModels, Vec<ItemModel>

### Community 167 - "notes skills_schema"
Cohesion: 0.67
Nodes (3): items, type, hitCountPerLevel

## Ambiguous Edges - Review These
- `Bitflag derive macros` → `MobMode bitflags plan`  [AMBIGUOUS]
  docs/notes/monster-attack-implementation-plan.md · relation: conceptually_related_to

## Knowledge Gaps
- **1064 isolated node(s):** `enum_macro`, `SizeMismatch`, `Rathena`, `metrics`, `Attack` (+1059 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1985 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **37 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `BonusType` connect `models bonus types` to `models bonus`, `server status effects`, `status effect client tests`, `server map notifications`, `status effect source tests`, `models bonus deserialization`, `tools skill code generator`, `status service tests`, `status effect debuff tests`, `server skill_service_test`, `models element`, `models trigger`, `server server_service_test`, `models weapon`, `server item_model`, `models item`, `server status_service`, `skills src`, `server battle_service`, `server bonus`, `server battle_fixture`, `models mob`, `models status_bonus`, `configuration bonus_type_wrapper`, `server item_service`, `models mob`, `models status_bonus`, `models status_bonus`, `server item_script_handler`?**
  _High betweenness centrality (0.081) - this node is a cross-community bridge._
- **Are the 153 inferred relationships involving `create_character()` (e.g. with `battle_test_cases()` and `test_attack_element()`) actually correct?**
  _`create_character()` has 153 INFERRED edges - model-reasoned connections that need verification._
- **What connects `enum_macro`, `SizeMismatch`, `Rathena` to the rest of the system?**
  _1064 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `models status types` be split into smaller, more focused modules?**
  _Cohesion score 0.00816326530612245 - nodes in this community are weakly interconnected._
- **Why does `EnumWithNumberValue` connect `models trigger` to `models bonus`, `server status effects`, `status effect client tests`, `server map notifications`, `server GameEvent model`, `configuration serde_helper`, `character service tests`, `status effect tests`, `server test context and persistence events`, `status effect source tests`, `account-setup`, `server session and atcommands`, `models skill`, `tools skill code generator`, `models enums`, `status service tests`, `server visual debugger`, `status effect debuff tests`, `configuration`, `server skill_service_test`, `server battle_service_test`, `server inventory_service`, `server inventory_service_test`, `server shop`, `server status_service`, `server script`, `server character_service`, `server battle_service`, `server bonus`, `configuration bonus_type_wrapper`, `skills src`, `models status_bonus`?**
  _High betweenness centrality (0.081) - this node is a cross-community bridge._
- **Should `server status effects` be split into smaller, more focused modules?**
  _Cohesion score 0.03722842043452731 - nodes in this community are weakly interconnected._

### Low-confidence Hints
_AMBIGUOUS edges — the extractor was unsure. Verify before acting on these._

- **What is the exact relationship between `Bitflag derive macros` and `MobMode bitflags plan`?**
  _Edge tagged AMBIGUOUS (relation: conceptually_related_to) - confidence is low._