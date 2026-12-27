use std::collections::{HashMap, HashSet};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use configuration::configuration::DatabaseConfig;
use models::status::KnownSkill;
use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};
use testcontainers::{RunnableImage, clients::Cli, images::postgres::Postgres};
use tokio::runtime::{Handle, Runtime, RuntimeFlavor};

use crate::repository::model::char_model::CharSelectModel;
use crate::repository::model::mob_model::{MobModel, MobModels};
use crate::repository::{CharacterRepository, PgRepository};
use crate::server::Server;
use crate::server::boot::map_loader::MapLoader;
use crate::server::boot::mob_spawn_loader::MobSpawnLoader;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent::CharacterJoinGame;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::MapItems;
use crate::server::model::status::StatusFromDb;
use crate::server::script::ScriptGlobalVariableStore;
use crate::server::state::character::{Character, CharacterAction, CharacterTiming};
use crate::tests::common;
use crate::tests::common::{CONFIGS, create_mpsc};
use crate::{MAP_DIR, THREAD_CHANNEL_CAPACITY};

static INIT: Once = Once::new();
pub static SERVER: OnceLock<Arc<Server>> = OnceLock::new();
static PG_REPOSITORY: OnceLock<Arc<PgRepository>> = OnceLock::new();
static BOOT: Mutex<Option<(MapItems, Arc<Runtime>)>> = Mutex::new(None);

pub fn load_full_map_set() -> HashMap<String, Map> {
    let runtime = Arc::new(Runtime::new().unwrap());
    let mut map_item_ids = MapItems::default();
    let mob_models = serde_json::from_str::<MobModels>(&fs::read_to_string(file_paths::at_str("..", file_paths::config::MOBS)).unwrap());
    let mobs: Vec<MobModel> = mob_models.unwrap().into();
    let mobs_map = mobs.into_iter().map(|mob| (mob.id as u32, mob)).collect();
    let npc_dir: &'static str = Box::leak(file_paths::at_str("..", file_paths::script::NPC_DIR).into_boxed_str());
    let mob_spawns = MobSpawnLoader::load_mob_spawns(CONFIGS.get().unwrap(), mobs_map, npc_dir, runtime.clone())
        .join()
        .unwrap();
    let maps = MapLoader::load_maps(Default::default(), mob_spawns, Default::default(), &mut map_item_ids, unsafe {
        MAP_DIR
    })
    .unwrap();
    *BOOT.lock().unwrap() = Some((map_item_ids, runtime));
    maps
}

pub async fn before_all_with_pg_repository() -> Arc<PgRepository> {
    before_all().await;
    pg_repository()
}

pub async fn before_all() -> Arc<Server> {
    INIT.call_once(|| unsafe {
        common::before_all();
        let (map_item_ids, runtime) = BOOT
            .lock()
            .unwrap()
            .take()
            .expect("common::before_all loads the integration map set");

        let npc_script_vm = Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        ));
        let item_script_vm = Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        ));

        let database_config = {
            let docker_cli = Some(Cli::with_reuse());
            let image = RunnableImage::from(Postgres::default())
                .with_tag("15-alpine")
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", file_paths::db::PG_SCHEMA))
                        .to_str()
                        .unwrap(),
                    "/db/pg.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", file_paths::db::ALTER_ITEMDB_SCRIPT))
                        .to_str()
                        .unwrap(),
                    "/db/alter_itemdb_add_script_compilation_result_column.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", "db/add_char_camera.sql"))
                        .to_str()
                        .unwrap(),
                    "/db/add_char_camera.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", "db/add_char_temporary_bonus_table.sql"))
                        .to_str()
                        .unwrap(),
                    "/db/add_char_temporary_bonus_table.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", "db/alter_login_user_pass_length.sql"))
                        .to_str()
                        .unwrap(),
                    "/db/alter_login_user_pass_length.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", file_paths::db::TEST_ACCOUNT))
                        .to_str()
                        .unwrap(),
                    "/db/test_account.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", file_paths::db::DOCKER_CREATE_ROLE))
                        .to_str()
                        .unwrap(),
                    "/create_role.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join(file_paths::at_str("..", file_paths::db::DOCKER_INIT))
                        .to_str()
                        .unwrap(),
                    "/docker-entrypoint-initdb.d/init.sh",
                ));
            let node = docker_cli.as_ref().unwrap().run(image);
            DatabaseConfig {
                db: "ragnarok".to_string(),
                host: "127.0.0.1".to_string(),
                port: node.get_host_port_ipv4(5432),
                username: "ragnarok".to_string(),
                password: Some("ragnarok".to_string()),
                max_connections: 10,
                acquire_timeout_ms: 5000,
                game_max_connections: 2,
                game_acquire_timeout_ms: 500,
                game_statement_timeout_ms: 2000,
            }
        };
        let repository = connect_when_ready(&database_config, &runtime);
        let repository_arc = Arc::new(repository);
        let _ = PG_REPOSITORY.set(repository_arc.clone());
        let (not_use_sender, not_use_receiver) = create_mpsc::<Notification>();
        // Production capacity: a rendezvous channel makes the game thread wait on every DB write.
        let (client_notification_sender, client_notification_receiver) = sync_channel::<Notification>(THREAD_CHANNEL_CAPACITY);
        let (persistence_event_sender, persistence_event_receiver) = sync_channel::<PersistenceEvent>(THREAD_CHANNEL_CAPACITY);
        let server = Server::new(
            CONFIGS.get().unwrap(),
            repository_arc.clone(),
            map_item_ids,
            npc_script_vm,
            item_script_vm,
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            runtime,
        );
        let _ = SERVER.set(Arc::new(server));
        thread::spawn(move || {
            info!("Starting server");
            Server::start(
                SERVER.get().unwrap().clone(),
                client_notification_sender,
                not_use_receiver,
                persistence_event_receiver,
                persistence_event_sender,
                false,
            );
        });
        thread::Builder::new()
            .name("client_notification_thread".to_string())
            .spawn(move || {
                for _notification in client_notification_receiver.iter() {
                    // println!("Sent client notification {:?}", notification);
                }
            })
            .unwrap();
        wait_for_game_thread(SERVER.get().unwrap());
    });
    server()
}

const GAME_THREAD_BIND_DEADLINE: Duration = Duration::from_secs(30);

// Until the game thread binds, on_game_thread runs jobs inline on the caller and races the starting loop.
fn wait_for_game_thread(server: &Server) {
    let started = Instant::now();
    while server.is_game_thread_or_unbound() {
        assert!(
            started.elapsed() < GAME_THREAD_BIND_DEADLINE,
            "game thread not bound after {GAME_THREAD_BIND_DEADLINE:?}"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

const DB_READY_DEADLINE: Duration = Duration::from_secs(60);

fn connect_when_ready(database_config: &DatabaseConfig, runtime: &Arc<Runtime>) -> PgRepository {
    // The pool must live on the server runtime, not on the first #[tokio::test] runtime that gets dropped.
    thread::scope(|scope| {
        scope
            .spawn(|| {
                runtime.block_on(async {
                    let pool = PgRepository::pool_options(database_config)
                        .after_connect(|_, _| {
                            Box::pin(async {
                                assert_server_runtime();
                                Ok(())
                            })
                        })
                        .before_acquire(|_, _| {
                            Box::pin(async {
                                assert_server_runtime();
                                Ok(true)
                            })
                        })
                        .connect_lazy(&PgRepository::connection_url(database_config).unwrap())
                        .unwrap();
                    let repository = PgRepository::from_pools(pool.clone(), pool, runtime.clone());
                    let started = Instant::now();
                    loop {
                        let seeded = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ragnarok.skill")
                            .fetch_one(&repository.pool)
                            .await;
                        match seeded {
                            Ok(count) if count > 0 => {
                                open_all_pool_connections(&repository).await;
                                return repository;
                            }
                            other if started.elapsed() > DB_READY_DEADLINE => {
                                panic!("test database not ready after {DB_READY_DEADLINE:?}, last result: {other:?}")
                            }
                            _ => tokio::time::sleep(Duration::from_millis(250)).await,
                        }
                    }
                })
            })
            .join()
            .unwrap()
    })
}

fn assert_server_runtime() {
    assert_eq!(
        Handle::current().runtime_flavor(),
        RuntimeFlavor::MultiThread,
        "shared pool used on a #[tokio::test] runtime: wrap the call in on_server_runtime"
    );
}

async fn open_all_pool_connections(repository: &PgRepository) {
    let pool = &repository.pool;
    let mut connections = Vec::new();
    for _ in 0..pool.options().get_max_connections() {
        connections.push(pool.acquire().await.unwrap());
    }
    drop(connections);
    let started = Instant::now();
    while pool.num_idle() < pool.options().get_max_connections() as usize {
        assert!(started.elapsed() < DB_READY_DEADLINE, "pool connections not returned");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub fn pg_repository() -> Arc<PgRepository> {
    PG_REPOSITORY.get().unwrap().clone()
}

pub fn server() -> Arc<Server> {
    SERVER.get().unwrap().clone()
}

// Pool connections must only be driven by the server runtime: a #[tokio::test] runtime is dropped after each test.
pub fn on_server_runtime<R: Send + 'static>(body: impl FnOnce(&Runtime) -> R + Send + 'static) -> R {
    let server = server();
    thread::spawn(move || body(server.runtime()))
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

pub fn character_from_model(server: &Server, char_model: &CharSelectModel, skills: Vec<KnownSkill>) -> Character {
    Character {
        name: char_model.name.clone(),
        char_id: char_model.char_id as u32,
        status: StatusFromDb::from_char_model(char_model, &server.configuration.game, skills),
        loaded_from_client_side: true,
        x: char_model.last_x as u16,
        y: char_model.last_y as u16,
        dir: 0,
        movements: vec![],
        attack: None,
        skill_in_use: None,
        pending_skill: None,
        inventory: vec![],
        map_view: HashSet::new(),
        fov_stamp: None,
        script_variable_store: Mutex::new(ScriptGlobalVariableStore::default()),
        account_id: char_model.account_id as u32,
        map_instance_key: MapInstanceKey::new("prt_fild09".to_string(), 0),
        last_moved_at: 0,
        last_regen_hp_at: 0,
        last_regen_sp_at: 0,
        hotkeys: vec![],
        camera_view: None,
        sex: 1,
        timing: CharacterTiming::new(),
        action: CharacterAction::Idle,
        chat_flood: Default::default(),
    }
}

pub async fn character_join_game() -> u32 {
    let (char_model, skills) = on_server_runtime(|runtime| {
        runtime.block_on(async {
            let repository = &server().repository;
            let char_model: CharSelectModel = repository.character_fetch(2000000, 0).await.unwrap();
            let skills: Vec<KnownSkill> = repository.character_skills(char_model.char_id as u32).await.unwrap();
            (char_model, skills)
        })
    });
    let char_id = char_model.char_id as u32;
    server()
        .on_game_thread(move |server, state| {
            state.remove_character(char_id);
            state
                .insert_character(character_from_model(server, &char_model, skills))
                .unwrap_or_else(|_| panic!("character inserted"));
            let character = state.get_character_unsafe(char_id);
            server.add_to_next_tick(CharacterJoinGame(character.char_id));
            server.server_service().schedule_warp_to_walkable_cell(
                state,
                &Map::name_without_ext(character.current_map_name()),
                character.x(),
                character.y(),
                char_id,
            );
        })
        .expect("game thread did not run character join");
    char_id
}

#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use super::before_all_with_pg_repository;

    #[tokio::test]
    #[should_panic(expected = "on_server_runtime")]
    async fn harness_pool_panics_outside_server_runtime() {
        let repository = before_all_with_pg_repository().await;
        let _ = repository.pool.acquire().await;
    }
}
