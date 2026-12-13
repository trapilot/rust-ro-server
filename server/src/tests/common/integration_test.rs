use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Once, OnceLock};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use configuration::configuration::DatabaseConfig;
use models::status::KnownSkill;
use packets::packets::{Packet, PacketZcNotifyMove};
use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};
use testcontainers::RunnableImage;
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::clients::Cli;
use tokio::runtime::Runtime;

use crate::MAP_DIR;
use crate::repository::model::char_model::CharSelectModel;
use crate::repository::model::mob_model::{MobModel, MobModels};
use crate::repository::{CharacterRepository, PgRepository};
use crate::server::Server;
use crate::server::boot::map_loader::MapLoader;
use crate::server::boot::mob_spawn_loader::MobSpawnLoader;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent::CharacterJoinGame;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::MapItems;
use crate::server::model::status::StatusFromDb;
use crate::server::state::character::Character;
use crate::tests::common;
use crate::tests::common::{CONFIGS, create_mpsc};

static INIT: Once = Once::new();
pub static mut SERVER: Option<Arc<Server>> = None;
static SERVER_RUNTIME: OnceLock<Arc<Runtime>> = OnceLock::new();
static PG_REPOSITORY: OnceLock<Arc<PgRepository>> = OnceLock::new();
static MOB_MOVE_NOTIFICATIONS: AtomicUsize = AtomicUsize::new(0);
static SHARED_CHARACTER: OnceLock<(u32, Arc<MapInstance>)> = OnceLock::new();

/// Number of mob move packets sent so far for prt_fild09, the map characters
/// join.
pub fn mob_move_notification_count() -> usize {
    MOB_MOVE_NOTIFICATIONS.load(Ordering::Relaxed)
}

pub async fn before_all() -> Arc<Server> {
    INIT.call_once(|| unsafe {
        common::before_all();
        MAP_DIR = "../config/maps/pre-re";
        let runtime = Arc::new(Runtime::new().unwrap());
        SERVER_RUNTIME.set(runtime.clone()).ok();

        let npc_script_vm = Arc::new(Vm::new("../native_functions_list.txt", DebugFlag::None.value()));
        let item_script_vm = Arc::new(Vm::new("../native_functions_list.txt", DebugFlag::None.value()));

        let database_config = {
            let docker_cli = Some(Cli::with_reuse());
            let image = RunnableImage::from(Postgres::default())
                .with_tag("15-alpine")
                .with_volume((env::current_dir().unwrap().join("../db/pg.sql").to_str().unwrap(), "/db/pg.sql"))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join("../db/alter_itemdb_add_script_compilation_result_column.sql")
                        .to_str()
                        .unwrap(),
                    "/db/alter_itemdb_add_script_compilation_result_column.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join("../db/add_status_bonus_table.sql")
                        .to_str()
                        .unwrap(),
                    "/db/add_status_bonus_table.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join("../db/add_mentorship_tables.sql")
                        .to_str()
                        .unwrap(),
                    "/db/add_mentorship_tables.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join("../db/alter_login_widen_user_pass.sql")
                        .to_str()
                        .unwrap(),
                    "/db/alter_login_widen_user_pass.sql",
                ))
                .with_volume((
                    env::current_dir().unwrap().join("../db/test_account.sql").to_str().unwrap(),
                    "/db/test_account.sql",
                ))
                .with_volume((
                    env::current_dir()
                        .unwrap()
                        .join("../docker/volumes/create_role.sql")
                        .to_str()
                        .unwrap(),
                    "/create_role.sql",
                ))
                .with_volume((
                    env::current_dir().unwrap().join("../docker/volumes/init.sh").to_str().unwrap(),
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
                min_connections: 10,
                acquire_timeout_ms: 5000,
            }
        };
        let repository: PgRepository = {
            let _guard = runtime.enter();
            PgRepository::new_pg_lazy(&database_config, runtime.clone())
        };
        let repository_arc = Arc::new(repository);
        PG_REPOSITORY.set(repository_arc.clone()).ok();
        let mut map_item_ids = MapItems::default();

        let mob_models = serde_json::from_str::<MobModels>(&fs::read_to_string("../config/mobs.json").unwrap());
        let mobs: Vec<MobModel> = mob_models.unwrap().into();

        let mobs_map = mobs.clone().into_iter().map(|mob| (mob.id as u32, mob)).collect();
        let mob_spawns = unsafe {
            MobSpawnLoader::load_mob_spawns(CONFIGS.as_ref().unwrap(), mobs_map, "../config/npc", runtime.clone())
                .join()
                .unwrap()
        };
        let maps = MapLoader::load_maps(
            Default::default(),
            mob_spawns,
            Default::default(),
            &mut map_item_ids,
            "../config/maps/pre-re",
        );
        unsafe {
            crate::GlobalConfigService::instance_mut().maps = maps;
        }
        let (not_use_sender, not_use_receiver) = create_mpsc::<Notification>();
        let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
        let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
        let server = Server::new(
            CONFIGS.as_ref().unwrap(),
            repository_arc.clone(),
            map_item_ids,
            npc_script_vm,
            item_script_vm,
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            runtime,
        );
        SERVER = Some(Arc::new(server));
        // ServerState belongs to the game loop once the server runs, so the world the
        // tests share is set up before.
        SHARED_CHARACTER.set(join_shared_character(SERVER.clone().unwrap())).ok();
        thread::spawn(move || {
            info!("Starting server");
            Server::start(
                SERVER.clone().unwrap(),
                client_notification_sender,
                not_use_receiver,
                persistence_event_receiver,
                persistence_event_sender,
                false,
            );
        });
        let mut mob_move_packet = PacketZcNotifyMove::new(crate::GlobalConfigService::instance().packetver());
        mob_move_packet.fill_raw();
        let mob_move_packet_id = mob_move_packet.raw[..2].to_vec();
        thread::Builder::new()
            .name("client_notification_thread".to_string())
            .spawn(move || {
                for notification in client_notification_receiver.iter() {
                    // println!("Sent client notification {:?}", notification);
                    let Notification::Area(area) = &notification else { continue };
                    if area.map_name.starts_with("prt_fild09") && area.serialized_packet().starts_with(&mob_move_packet_id) {
                        MOB_MOVE_NOTIFICATIONS.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })
            .unwrap();
    });
    server()
}

pub fn pg_repository() -> Arc<PgRepository> {
    PG_REPOSITORY.get().unwrap().clone()
}

pub fn server() -> Arc<Server> {
    unsafe { SERVER.clone().unwrap() }
}

fn join_shared_character(server: Arc<Server>) -> (u32, Arc<MapInstance>) {
    let map_instance = server.server_service().create_map_instance(
        server.state_mut().as_mut(),
        crate::GlobalConfigService::instance().get_map("prt_fild09"),
        0,
    );
    let repository = server.repository.clone();
    let runtime = SERVER_RUNTIME.get().unwrap().clone();
    // A thread of its own: the caller is already inside the test's tokio runtime.
    let (char_model, skills): (CharSelectModel, Vec<KnownSkill>) = thread::spawn(move || {
        runtime.block_on(async move {
            let char_model = repository.character_fetch(2000000, 0).await.unwrap();
            let skills = repository.character_skills(char_model.char_id as u32).await.unwrap();
            (char_model, skills)
        })
    })
    .join()
    .unwrap();
    let char_id = char_model.char_id as u32;
    let status = StatusFromDb::from_char_model(&char_model, &server.configuration.game, skills);
    let mut character = Character::new(
        char_model.name.clone(),
        char_id,
        char_model.account_id as u32,
        status,
        char_model.last_x as u16,
        char_model.last_y as u16,
        0,
        "prt_fild09".to_string(),
        1,
        vec![],
    );
    character.loaded_from_client_side = true;
    let (x, y) = (character.x(), character.y());
    server.state_mut().insert_character(character);
    server.add_to_next_tick(CharacterJoinGame(char_id));
    server
        .server_service()
        .schedule_warp_to_walkable_cell(server.state_mut().as_mut(), "prt_fild09", x, y, char_id);
    (char_id, map_instance)
}

/// The character every test plays, once the game loop has put it on the map.
pub async fn character_join_game() -> (u32, Arc<MapInstance>) {
    let (char_id, map_instance) = SHARED_CHARACTER.get().expect("before_all must run first").clone();
    let deadline = Instant::now() + Duration::from_secs(10);
    while map_instance.view().get_map_item(char_id).is_none() {
        assert!(Instant::now() < deadline, "timed out waiting for the character on the map");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    (char_id, map_instance)
}
