use std::sync::Arc;
use std::thread;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::tasks_queue::TasksQueue;
use crate::tests::common::create_mpsc;
use crate::tests::common::map_instance_helper::create_empty_map_instance;

fn empty_instance() -> Arc<MapInstance> {
    let (sender, _receiver) = create_mpsc::<Notification>();
    Arc::new(create_empty_map_instance(sender, Arc::new(TasksQueue::new())))
}

#[test]
fn map_instance_state_mut_on_owner_thread_ok() {
    let instance = empty_instance();
    instance.bind_owner_thread();

    let _state = instance.state_mut();

    assert!(instance.is_owner_thread());
}

#[test]
fn map_instance_state_mut_unbound_ok() {
    let instance = empty_instance();
    let foreign = instance.clone();

    let result = thread::spawn(move || {
        let _state = foreign.state_mut();
    })
    .join();

    assert!(result.is_ok());
    assert!(!instance.is_owner_thread());
}

#[test]
fn map_instance_cells_readable_from_any_thread() {
    let instance = empty_instance();
    instance.bind_owner_thread();
    let expected = instance.state().cells().clone();
    let foreign = instance.clone();

    let from_foreign = thread::spawn(move || foreign.cells().clone())
        .join()
        .expect("cells() must not panic off the owner thread");

    assert!(!expected.is_empty());
    assert_eq!(from_foreign, expected);
}

#[test]
fn map_instance_state_read_on_owner_or_unbound_ok() {
    let unbound = empty_instance();
    let _unbound_state = unbound.state();

    let bound = empty_instance();
    bound.bind_owner_thread();
    let _bound_state = bound.state();

    assert!(bound.is_owner_thread());
}

#[cfg(debug_assertions)]
#[test]
fn map_instance_state_mut_from_foreign_thread_panics() {
    let instance = empty_instance();
    instance.bind_owner_thread();
    let foreign = instance.clone();

    let result = thread::spawn(move || {
        let _state = foreign.state_mut();
    })
    .join();

    let payload = result.expect_err("state_mut from a foreign thread must panic");
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|message| message.to_string()))
        .unwrap_or_default();
    assert!(
        message.contains("outside its owner thread"),
        "unexpected panic message: {message}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn publish_view_from_foreign_thread_panics() {
    let instance = empty_instance();
    instance.bind_owner_thread();
    let foreign = instance.clone();

    let result = thread::spawn(move || foreign.publish_view()).join();

    let payload = result.expect_err("publish_view from a foreign thread must panic");
    let message = panic_message(payload);
    assert!(
        message.contains("outside its owner thread"),
        "unexpected panic message: {message}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn map_instance_state_read_from_foreign_thread_panics() {
    let instance = empty_instance();
    instance.bind_owner_thread();
    let foreign = instance.clone();

    let result = thread::spawn(move || {
        let _state = foreign.state();
    })
    .join();

    let payload = result.expect_err("state read from a foreign thread must panic");
    let message = panic_message(payload);
    assert!(
        message.contains("state read outside its owner thread"),
        "unexpected panic message: {message}"
    );
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|message| message.to_string()))
        .unwrap_or_default()
}

mod loop_binding {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use movement::{Movable, Movement};

    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::map_item::{MapItem, MapItemType};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::create_mpsc;
    use crate::tests::common::map_instance_helper::create_empty_map_instance;
    use crate::tests::common::mob_helper::create_mob;

    const MOB_GID: u32 = 82322;

    #[test]
    fn map_instance_loop_binds_single_owner_thread() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let instance = Arc::new(create_empty_map_instance(sender.clone(), Arc::new(TasksQueue::new())));
        {
            let mut state = instance.state_mut();
            state.set_mob_movement_paused(true);
            let mut mob = create_mob(MOB_GID, "PORING");
            assert!(mob.transition_to_moving());
            mob.set_movement(vec![Movement::new(91, 90, 0)]);
            state.insert_item(MapItem::new(MOB_GID, mob.mob_id, MapItemType::Mob));
            state.mobs_mut().insert(MOB_GID, mob);
        }
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );

        let loop_thread = MapInstanceLoop::start_map_instance_thread(instance.clone(), service);

        let deadline = Instant::now() + Duration::from_secs(2);
        while instance.owner_thread_id().is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(200));
        let loop_thread_id = loop_thread.thread().id();
        instance.shutdown();
        loop_thread.join().expect("map instance loop thread must not panic");
        assert_eq!(instance.owner_thread_id(), Some(loop_thread_id));
        let view = instance.view();
        let mob = view.get_mob(MOB_GID).unwrap();
        assert_eq!((mob.x, mob.y), (91, 90), "mob movement must run on the owner thread");
    }
}

mod stress {
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;
    use packets::packets::PacketZcMobStatus;
    use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};

    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::map_event::{MapEvent, MobStatusRequest};
    use crate::server::model::map::Map;
    use crate::server::model::map_instance::MapInstance;
    use crate::server::model::map_item::MapItems;
    use crate::server::model::mob_spawn::{MobSpawn, MobType};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::create_mpsc;

    const ROUNDS: u32 = 20;
    const REQUESTS_PER_BATCH: u32 = 25;
    const SPAWN_AMOUNT: i16 = 5;
    const FIRST_MOB_GID: u32 = 500_000;
    const REQUESTER: u32 = 150000;

    fn instance_with_spawn(sender: std::sync::mpsc::SyncSender<Notification>) -> Arc<MapInstance> {
        let info = GlobalConfigService::instance().get_mob_by_name("PORING").clone();
        let spawn = MobSpawn {
            map_name: "stress".to_string(),
            name: info.name.clone(),
            mob_id: info.id as i16,
            to_spawn_amount: SPAWN_AMOUNT,
            id: 1,
            x: 90,
            y: 90,
            x_size: 0,
            y_size: 0,
            mob_type: MobType::Monster,
            fixed_delay_in_ms: 0,
            random_variance_delay_in_ms: 0,
            level: 1,
            info,
        };
        let map: &'static Map = Box::leak(Box::new(Map::new(
            100,
            100,
            100 * 100,
            "stress".to_string(),
            "stress.gat".to_string(),
            Default::default(),
            vec![spawn],
            Default::default(),
        )));
        Arc::new(MapInstance::from_map(
            Arc::new(Vm::new(
                &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
                DebugFlag::None.value(),
            )),
            map,
            0,
            vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
            sender,
            MapItems::new(FIRST_MOB_GID),
            Arc::new(TasksQueue::new()),
        ))
    }

    fn enqueue_requests(instance: &MapInstance, requests: &mut u32, last_gid: u32) {
        for _ in 0..REQUESTS_PER_BATCH {
            let mob_id = FIRST_MOB_GID + *requests % (last_gid - FIRST_MOB_GID);
            instance.add_to_next_tick(MapEvent::MobStatusRequest(MobStatusRequest {
                char_id: REQUESTER,
                mob_id,
            }));
            *requests += 1;
        }
    }

    #[test]
    fn stress_kill_respawn_with_status_requests() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        let status_replies = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let recorded = status_replies.clone();
        thread::spawn(move || {
            for notification in receiver.iter() {
                if let Notification::Char(char_notification) = notification {
                    recorded.lock().unwrap().push(char_notification.serialized_packet().clone());
                }
            }
        });
        let instance = instance_with_spawn(sender.clone());
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );
        let loop_thread = MapInstanceLoop::start_map_instance_thread(instance.clone(), service);
        let last_gid = FIRST_MOB_GID + SPAWN_AMOUNT as u32 * (ROUNDS + 2);

        thread::sleep(Duration::from_millis(300));
        let mut requests = 0;
        for _ in 0..ROUNDS {
            enqueue_requests(&instance, &mut requests, last_gid);
            instance.add_to_next_tick(MapEvent::AdminKillAllMobs(REQUESTER));
            enqueue_requests(&instance, &mut requests, last_gid);
            thread::sleep(Duration::from_millis(250));
        }
        let loop_thread_id = loop_thread.thread().id();
        instance.shutdown();
        loop_thread.join().expect("map instance loop thread must not panic");

        assert_eq!(instance.owner_thread_id(), Some(loop_thread_id));
        let replies = status_replies.lock().unwrap();
        assert!(!replies.is_empty(), "no status reply for {requests} requests");
        assert!(
            replies.len() as u32 <= requests,
            "{} replies for {requests} requests",
            replies.len()
        );
        for raw in replies.iter() {
            let packet = packets::parse_server_packet(raw).unwrap();
            let status = packet
                .as_any()
                .downcast_ref::<PacketZcMobStatus>()
                .expect("every Char notification must be a PacketZcMobStatus");
            assert!(
                status.gid >= FIRST_MOB_GID && status.gid < last_gid,
                "unexpected gid {}",
                status.gid
            );
            assert!(status.hp <= status.max_hp, "hp {} above max_hp {}", status.hp, status.max_hp);
        }
    }

    #[test]
    fn view_reader_sees_monotonic_mob_hp_during_attacks() {
        common::before_all();
        const MOB: u32 = 900_000;
        const START_HP: u32 = 20_000;
        const ATTACKER: u32 = 150000;
        const READS: u32 = 10_000;
        let (sender, _receiver) = create_mpsc::<Notification>();
        let instance = Arc::new(crate::tests::common::map_instance_helper::create_named_map_instance(
            "hpmonotonic",
            sender,
            Arc::new(TasksQueue::new()),
        ));
        let mut mob = crate::tests::common::mob_helper::create_mob(MOB, "PORING");
        mob.status_mut().set_max_hp(START_HP);
        mob.set_hp(START_HP);
        instance.state_mut().insert_mob(mob);
        instance.publish_view();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = {
            let (instance, stop) = (instance.clone(), stop.clone());
            thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let hp = instance.state_mut().get_mob(MOB).unwrap().hp();
                    if hp <= 1 {
                        break;
                    }
                    instance.state_mut().mobs_mut().get_mut(&MOB).unwrap().add_attack(ATTACKER, 1);
                    instance.publish_view();
                }
            })
        };

        let mut last_hp = START_HP;
        for _ in 0..READS {
            let view = instance.view();
            let hp = view.get_mob(MOB).expect("mob stays in the view").status.hp();
            assert!(hp <= last_hp, "hp went up from {last_hp} to {hp}");
            last_hp = hp;
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().expect("writer thread must not panic");
    }
}
