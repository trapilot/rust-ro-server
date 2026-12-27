use std::sync::Arc;

use models::item::DroppedItem;
use movement::Movement;
use movement::position::Position;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{MapItem, MapItemType, MapItems, ToMapItem, ToMapItemSnapshot};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::state::map_instance_view::MobView;
use crate::server::state::server::ServerState;
use crate::tests::common::create_mpsc;
use crate::tests::common::map_instance_helper::{
    create_empty_map_instance_state, create_named_map_instance, create_named_map_instance_with_items,
};
use crate::tests::common::mob_helper::create_mob;
use crate::tests::common::server_helper::create_empty_server_state;

const PRESENT_MOB: u32 = 82322;
const REMOVED_MOB: u32 = 82323;
const CHARACTER_ITEM: u32 = 150000;
const DROPPED_ITEM: u32 = 82400;

fn dropped_item() -> DroppedItem {
    DroppedItem {
        map_item_id: DROPPED_ITEM,
        item_id: 512,
        location: Position { x: 50, y: 51, dir: 0 },
        sub_location: Position { x: 1, y: 2, dir: 0 },
        owner_id: Some(CHARACTER_ITEM),
        dropped_at: 1000,
        amount: 3,
        is_identified: true,
    }
}

mod view_content {
    use super::*;

    #[test]
    fn map_instance_view_snapshots_present_state() {
        crate::tests::common::before_all();
        let mut state = create_empty_map_instance_state();
        let mut present = create_mob(PRESENT_MOB, "PORING");
        present.set_x(12);
        present.set_y(13);
        let mut removed = create_mob(REMOVED_MOB, "PORING");
        removed.set_to_remove();
        let expected_name = present.name_english.clone();
        let expected_mob_id = present.mob_id;
        let expected_hp = present.status.hp();
        state.insert_mob(present);
        state.insert_mob(removed);
        state.insert_dropped_item(dropped_item());
        state.insert_item(MapItem::new(CHARACTER_ITEM, 0, MapItemType::Character));

        let view = state.to_view();

        let mob = view.get_mob(PRESENT_MOB).expect("present mob must be in the view");
        assert_eq!(mob.id, PRESENT_MOB);
        assert_eq!(mob.mob_id, expected_mob_id);
        assert_eq!(mob.name_english, expected_name);
        assert_eq!((mob.x(), mob.y()), (12, 13));
        assert_eq!(mob.status.hp(), expected_hp);
        assert!(view.get_mob(REMOVED_MOB).is_none());
        assert_eq!(view.get_dropped_item(DROPPED_ITEM).map(|item| item.item_id), Some(512));
        assert!(view.map_items().contains_key(&PRESENT_MOB));
        assert!(view.map_items().contains_key(&DROPPED_ITEM));
        assert!(view.map_items().contains_key(&CHARACTER_ITEM));
        assert!(!view.map_items().contains_key(&REMOVED_MOB));
    }

    #[test]
    fn mob_view_map_item_matches_mob() {
        crate::tests::common::before_all();
        let mob = create_mob(PRESENT_MOB, "PORING");

        let view = MobView::from(&mob);

        assert_eq!(view.to_map_item(), mob.to_map_item());
        assert_eq!(view.to_map_item_snapshot(), mob.to_map_item_snapshot());
    }

    #[test]
    fn map_instance_initial_view_before_loop() {
        crate::tests::common::before_all();
        let (sender, _receiver) = create_mpsc::<Notification>();
        let mut map_items = MapItems::new(0);
        map_items.insert(777, MapItem::new(777, 0, MapItemType::Npc));
        let instance = create_named_map_instance_with_items("initview", map_items, sender, Arc::new(TasksQueue::new()));

        let view = instance.view();

        assert!(view.map_items().contains_key(&777));
        assert!(view.get_mob(PRESENT_MOB).is_none());
    }

    #[test]
    fn published_view_is_immutable_for_readers() {
        crate::tests::common::before_all();
        let (sender, _receiver) = create_mpsc::<Notification>();
        let instance = create_named_map_instance("immview", sender, Arc::new(TasksQueue::new()));
        instance.state_mut().insert_mob(create_mob(PRESENT_MOB, "PORING"));
        instance.publish_view();
        let before = instance.view();

        instance.state_mut().mobs_mut().get_mut(&PRESENT_MOB).unwrap().set_x(95);
        instance.publish_view();
        let after = instance.view();

        assert_eq!(before.get_mob(PRESENT_MOB).unwrap().x(), 90);
        assert_eq!(after.get_mob(PRESENT_MOB).unwrap().x(), 95);
    }
}

mod arc_sharing {
    use super::*;

    const ATTACKER: u32 = 150000;

    #[test]
    fn to_view_shares_mob_status_and_name() {
        crate::tests::common::before_all();
        let mut state = create_empty_map_instance_state();
        state.insert_mob(create_mob(PRESENT_MOB, "PORING"));

        let first = state.to_view();
        let second = state.to_view();

        let (first_mob, second_mob) = (first.get_mob(PRESENT_MOB).unwrap(), second.get_mob(PRESENT_MOB).unwrap());
        let live_mob = state.get_mob(PRESENT_MOB).unwrap();
        assert!(Arc::ptr_eq(&first_mob.status, &second_mob.status));
        assert!(Arc::ptr_eq(&first_mob.name_english, &second_mob.name_english));
        assert!(Arc::ptr_eq(&first_mob.status, &live_mob.status));
        assert!(Arc::ptr_eq(&first_mob.name_english, &live_mob.name_english));
    }

    #[test]
    fn mob_hp_change_after_publish_keeps_old_view() {
        crate::tests::common::before_all();
        let mut state = create_empty_map_instance_state();
        state.insert_mob(create_mob(PRESENT_MOB, "PORING"));
        let first = state.to_view();
        let hp_before = first.get_mob(PRESENT_MOB).unwrap().status.hp();

        state.mobs_mut().get_mut(&PRESENT_MOB).unwrap().add_attack(ATTACKER, 10);
        let second = state.to_view();

        let (first_mob, second_mob) = (first.get_mob(PRESENT_MOB).unwrap(), second.get_mob(PRESENT_MOB).unwrap());
        assert_eq!(first_mob.status.hp(), hp_before);
        assert_eq!(second_mob.status.hp(), hp_before - 10);
        assert!(!Arc::ptr_eq(&first_mob.status, &second_mob.status));
    }

    #[test]
    fn only_changed_mob_status_is_copied() {
        crate::tests::common::before_all();
        let mut state = create_empty_map_instance_state();
        state.insert_mob(create_mob(PRESENT_MOB, "PORING"));
        state.insert_mob(create_mob(PRESENT_MOB + 1, "PORING"));
        let first = state.to_view();

        state.mobs_mut().get_mut(&PRESENT_MOB).unwrap().add_attack(ATTACKER, 10);
        let second = state.to_view();

        let status_of = |view: &crate::server::state::map_instance_view::MapInstanceView, id| view.get_mob(id).unwrap().status.clone();
        assert!(Arc::ptr_eq(
            &status_of(&first, PRESENT_MOB + 1),
            &status_of(&second, PRESENT_MOB + 1)
        ));
        assert!(!Arc::ptr_eq(&status_of(&first, PRESENT_MOB), &status_of(&second, PRESENT_MOB)));
    }

    #[test]
    fn mob_view_next_step_is_first_movement() {
        crate::tests::common::before_all();
        let mut moving = create_mob(PRESENT_MOB, "PORING");
        moving.movements = vec![Movement::new(91, 90, 0), Movement::new(92, 90, 0)];
        let idle = create_mob(PRESENT_MOB + 1, "PORING");

        let moving_view = MobView::from(&moving);
        let idle_view = MobView::from(&idle);

        assert_eq!(moving_view.next_step, Some(Position { x: 91, y: 90, dir: 0 }));
        assert!(moving_view.is_moving());
        assert_eq!(idle_view.next_step, None);
        assert!(!idle_view.is_moving());
    }
}

mod server_state_readers {
    use super::*;

    const MAP: &str = "readers";

    fn server_state_with_published_mob() -> (ServerState, Arc<MapInstance>) {
        crate::tests::common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        std::thread::spawn(move || for _ in receiver.iter() {});
        let instance = Arc::new(create_named_map_instance(MAP, sender, Arc::new(TasksQueue::new())));
        instance.state_mut().insert_mob(create_mob(PRESENT_MOB, "PORING"));
        instance.publish_view();
        let mut server_state = create_empty_server_state();
        server_state
            .map_instances_mut()
            .entry(MAP.to_string())
            .or_default()
            .push(instance.clone());
        (server_state, instance)
    }

    fn mob_item() -> MapItem {
        MapItem::new(PRESENT_MOB, 0, MapItemType::Mob)
    }

    #[test]
    fn server_state_mob_readers_use_published_view() {
        crate::tests::common::before_all();
        let (server_state, instance) = server_state_with_published_mob();
        let map_name = MAP.to_string();
        instance.state_mut().mobs_mut().get_mut(&PRESENT_MOB).unwrap().set_x(12);
        instance.state_mut().mobs_mut().get_mut(&PRESENT_MOB).unwrap().set_y(12);

        let stale_position = server_state.map_item_x_y(&mob_item(), &map_name, 0).unwrap();
        let stale_snapshot = server_state.map_item_snapshot(PRESENT_MOB, &map_name, 0).unwrap();
        instance.publish_view();
        let fresh_position = server_state.map_item_x_y(&mob_item(), &map_name, 0).unwrap();
        let fresh_snapshot = server_state.map_item_snapshot(PRESENT_MOB, &map_name, 0).unwrap();

        assert_eq!((stale_position.x, stale_position.y), (90, 90));
        assert_eq!((stale_snapshot.position.x, stale_snapshot.position.y), (90, 90));
        assert_eq!((fresh_position.x, fresh_position.y), (12, 12));
        assert_eq!((fresh_snapshot.position.x, fresh_snapshot.position.y), (12, 12));
    }

    #[test]
    fn server_state_mob_name_and_status_from_view() {
        crate::tests::common::before_all();
        let (server_state, instance) = server_state_with_published_mob();
        let map_name = MAP.to_string();
        let expected_name = create_mob(PRESENT_MOB, "PORING").name_english.to_string();
        let expected_hp = create_mob(PRESENT_MOB, "PORING").status.hp();

        assert_eq!(server_state.map_item_name(&mob_item(), &map_name, 0), Some(expected_name));
        assert_eq!(
            server_state
                .map_item_mob_status(&mob_item(), &map_name, 0)
                .map(|status| status.hp()),
            Some(expected_hp)
        );

        instance.state_mut().remove_mob(PRESENT_MOB);
        instance.publish_view();

        assert_eq!(server_state.map_item_name(&mob_item(), &map_name, 0), None);
        assert!(server_state.map_item_mob_status(&mob_item(), &map_name, 0).is_none());
    }

    #[test]
    fn server_state_map_item_from_view() {
        crate::tests::common::before_all();
        let (server_state, instance) = server_state_with_published_mob();
        let map_name = MAP.to_string();
        instance.state_mut().insert_dropped_item(dropped_item());
        instance.publish_view();

        let mob = server_state.map_item(PRESENT_MOB, &map_name, 0).expect("mob item");
        let dropped_position = server_state
            .map_item_x_y(&MapItem::new(DROPPED_ITEM, 0, MapItemType::DroppedItem), &map_name, 0)
            .expect("dropped item position");
        let dropped_name = server_state.map_item_name(&MapItem::new(DROPPED_ITEM, 0, MapItemType::DroppedItem), &map_name, 0);

        assert_eq!(mob, create_mob(PRESENT_MOB, "PORING").to_map_item());
        assert_eq!((dropped_position.x, dropped_position.y), (50, 51));
        assert_eq!(dropped_name, Some("512".to_string()));
        assert!(server_state.map_item(99999, &map_name, 0).is_none());
    }
}

mod loop_publication {
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::server::map_instance_loop::MapInstanceLoop;
    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;

    use crate::server::model::events::map_event::{MapEvent, MobDropItems};
    use crate::server::model::map::Map;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::map_instance_helper::{create_named_map_instance_with_cells, create_spawning_map_instance};
    use crate::util::coordinate;

    use super::*;

    const FIRST_MOB_GID: u32 = 600_000;
    const SPAWN_AMOUNT: i16 = 3;
    const REQUESTER: u32 = 150000;

    fn wait_until(condition: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    #[test]
    fn map_instance_loop_publishes_view() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let instance = create_spawning_map_instance("looppub", SPAWN_AMOUNT, FIRST_MOB_GID, sender.clone());
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );
        let loop_thread = MapInstanceLoop::start_map_instance_thread(instance.clone(), service);

        let spawned = wait_until(|| instance.view().mobs.len() == SPAWN_AMOUNT as usize);
        let first_generation: Vec<u32> = instance.view().mobs.keys().copied().collect();
        instance.add_to_next_tick(MapEvent::AdminKillAllMobs(REQUESTER));
        let killed_gone = wait_until(|| first_generation.iter().all(|gid| instance.view().get_mob(*gid).is_none()));
        let item_gone = first_generation.iter().all(|gid| !instance.view().map_items().contains_key(gid));
        instance.shutdown();
        loop_thread.join().expect("map instance loop thread must not panic");

        assert!(spawned, "spawned mobs never reached the published view");
        assert!(killed_gone, "killed mobs are still in the published view");
        assert!(item_gone, "killed mobs are still in the published map items");
    }

    fn start_loop_with_drain(instance: &Arc<MapInstance>, sender: std::sync::mpsc::SyncSender<Notification>) -> thread::JoinHandle<()> {
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );
        MapInstanceLoop::start_map_instance_thread(instance.clone(), service)
    }

    #[test]
    fn map_loop_keeps_publishing_after_panic() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let instance = create_spawning_map_instance("looppanic", SPAWN_AMOUNT, FIRST_MOB_GID + 1000, sender.clone());
        let loop_thread = start_loop_with_drain(&instance, sender);

        let spawned = wait_until(|| instance.view().mobs.len() == SPAWN_AMOUNT as usize);
        let first_generation: Vec<u32> = instance.view().mobs.keys().copied().collect();
        instance.add_to_next_tick(MapEvent::MobDropItems(MobDropItems {
            owner_id: REQUESTER,
            mob_id: i16::MAX,
            mob_x: 10,
            mob_y: 10,
        }));
        instance.add_to_next_tick(MapEvent::AdminKillAllMobs(REQUESTER));
        let killed_gone = wait_until(|| first_generation.iter().all(|gid| instance.view().get_mob(*gid).is_none()));
        let still_running = !loop_thread.is_finished();
        let panics = instance.panics();
        instance.shutdown();
        let joined = loop_thread.join();

        assert!(spawned, "spawned mobs never reached the published view");
        assert!(killed_gone, "kill after the panicking event never reached the published view");
        assert!(still_running, "map loop thread died after a panic");
        assert_eq!(panics, 1);
        assert!(joined.is_ok());
    }

    #[test]
    fn map_loop_keeps_running_after_drop_on_unwalkable_cell() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let mut cells = vec![CellType::Walkable.as_flag(); 100 * 100 + 1];
        for x in 49..=51u16 {
            for y in 49..=51u16 {
                cells[coordinate::get_cell_index_of(x, y, 100)] = 0;
            }
        }
        let instance = Arc::new(create_named_map_instance_with_cells(
            "loopdrop",
            100,
            100,
            cells,
            sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        let loop_thread = start_loop_with_drain(&instance, sender);

        instance.add_to_next_tick(MapEvent::MobDropItems(MobDropItems {
            owner_id: REQUESTER,
            mob_id: 1129,
            mob_x: 50,
            mob_y: 50,
        }));
        let dropped = wait_until(|| instance.view().dropped_items.values().any(|item| item.item_id == 1752));
        let location = instance
            .view()
            .dropped_items
            .values()
            .find(|item| item.item_id == 1752)
            .map(|item| item.location);
        instance.shutdown();
        let (joined_sender, joined_receiver) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = joined_sender.send(loop_thread.join());
        });
        let joined = joined_receiver.recv_timeout(Duration::from_secs(2));

        assert!(dropped, "dropped item never reached the published view");
        let location = location.expect("dropped item location");
        assert!(Map::is_walkable_cell(instance.cells(), 100, 100, location.x, location.y));
        assert!(matches!(joined, Ok(Ok(()))), "map loop thread did not shut down within 2 s");
    }
}

mod stress {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::map_instance_helper::create_spawning_map_instance;

    use super::*;

    const MAP: &str = "xreader";
    const ROUNDS: u32 = 20;
    const ROUND_PAUSE: Duration = Duration::from_millis(150);
    const SPAWN_AMOUNT: i16 = 5;
    const FIRST_MOB_GID: u32 = 700_000;
    const REQUESTER: u32 = 150000;

    #[derive(Default)]
    struct ReaderReport {
        views_read: u64,
        views_with_mobs: u64,
        mob_items_checked: u64,
    }

    fn read_until_stopped(server_state: &ServerState, instance: &MapInstance, stop: &AtomicBool) -> ReaderReport {
        let map_name = MAP.to_string();
        let mut report = ReaderReport::default();
        while !stop.load(Ordering::Relaxed) {
            let view = instance.view();
            report.views_read += 1;
            let mut saw_mob = false;
            for (id, item) in view.map_items().iter() {
                if !matches!(item.object_type(), MapItemType::Mob) {
                    continue;
                }
                saw_mob = true;
                report.mob_items_checked += 1;
                let mob = view.get_mob(*id).expect("every Mob map item of a view must have its MobView");
                let _name = mob.name_english.clone();
                let _status = mob.status.clone();
                let _position = (mob.x(), mob.y());
                let _ = server_state.map_item_name(item, &map_name, 0);
                let _ = server_state.map_item_x_y(item, &map_name, 0);
                let _ = server_state.map_item_mob_status(item, &map_name, 0);
                let _ = server_state.map_item_snapshot(*id, &map_name, 0);
            }
            if saw_mob {
                report.views_with_mobs += 1;
            }
            assert!(!instance.cells().is_empty());
        }
        report
    }

    #[test]
    fn stress_foreign_reader_during_kill_respawn() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let instance = create_spawning_map_instance(MAP, SPAWN_AMOUNT, FIRST_MOB_GID, sender.clone());
        let mut server_state = create_empty_server_state();
        server_state
            .map_instances_mut()
            .entry(MAP.to_string())
            .or_default()
            .push(instance.clone());
        let server_state = Arc::new(server_state);
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );
        let loop_thread = MapInstanceLoop::start_map_instance_thread(instance.clone(), service);
        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let (server_state, instance, stop) = (server_state.clone(), instance.clone(), stop.clone());
            thread::spawn(move || read_until_stopped(&server_state, &instance, &stop))
        };

        thread::sleep(Duration::from_millis(300));
        for _ in 0..ROUNDS {
            instance.add_to_next_tick(MapEvent::AdminKillAllMobs(REQUESTER));
            thread::sleep(ROUND_PAUSE);
        }
        stop.store(true, Ordering::Relaxed);
        let report = reader.join().expect("foreign reader thread must not panic");
        instance.shutdown();
        loop_thread.join().expect("map instance loop thread must not panic");

        assert!(report.views_read > 0);
        assert!(
            report.views_with_mobs > 0,
            "reader never saw a view with mobs ({} views read)",
            report.views_read
        );
        assert!(report.mob_items_checked > 0);
    }
}
