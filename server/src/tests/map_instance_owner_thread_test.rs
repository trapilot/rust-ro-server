use std::sync::Arc;
use std::thread;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::tasks_queue::TasksQueue;
use crate::tests::common::map_instance_helper::create_empty_map_instance;
use crate::tests::common::create_mpsc;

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
    assert!(message.contains("outside its owner thread"), "unexpected panic message: {message}");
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
    use crate::tests::common::map_instance_helper::create_empty_map_instance;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::common::create_mpsc;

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
        let state = instance.state();
        let mob = state.get_mob(MOB_GID).unwrap();
        assert_eq!((mob.x, mob.y), (91, 90), "mob movement must run on the owner thread");
    }
}
