#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};

    use movement::position::Position;

    use crate::server::model::events::game_event::{CharacterChangeMap, GameEvent};
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::map_instance::MapInstance;
    use crate::tests::common::integration_test::{before_all, character_join_game, mob_move_notification_count, server};

    async fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    // PL-52 S14: the tests run in parallel and must all play on the same single
    // prt_fild09 instance.
    async fn join_the_shared_instance() -> (u32, Arc<MapInstance>) {
        static FIRST_JOINED: OnceLock<Arc<MapInstance>> = OnceLock::new();
        let (char_id, map_instance) = character_join_game().await;
        let first = FIRST_JOINED.get_or_init(|| map_instance.clone());
        assert!(Arc::ptr_eq(first, &map_instance), "tests joined different map instances");
        assert_eq!(server().state().map_instances_count().load(Ordering::Relaxed), 1);
        (char_id, map_instance)
    }

    // Observes the map only through notifications and the published view.
    #[tokio::test]
    async fn s16_map_survives_mass_kill_while_mobs_move() {
        // Given
        before_all().await;
        let (char_id, map_instance) = join_the_shared_instance().await;
        wait_until("mobs to move", || mob_move_notification_count() > 0).await;
        // When
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            map_instance.add_to_next_tick(MapEvent::AdminKillAllMobs(char_id));
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        // Then
        let moves_after_spam = mob_move_notification_count();
        wait_until("respawned mobs to move", || mob_move_notification_count() > moves_after_spam).await;
        let paused = map_instance.view().mob_movement_paused();
        map_instance.add_to_next_tick(MapEvent::AdminTogglePauseMobMovement);
        wait_until("pause toggle", || map_instance.view().mob_movement_paused() != paused).await;
        map_instance.add_to_next_tick(MapEvent::AdminTogglePauseMobMovement);
        wait_until("pause restore", || map_instance.view().mob_movement_paused() == paused).await;
    }

    #[tokio::test]
    async fn concurrency_testKillMonsterWhileMoving() {
        // Given
        before_all().await;
        // When
        println!("test1");
        let (char_id, map_instance) = join_the_shared_instance().await;
        for _ in 0..60 {
            map_instance.add_to_delayed_tick(MapEvent::AdminKillAllMobs(char_id), 26);
            // Then
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        println!("test1 done");
    }

    #[tokio::test]
    async fn test_server2() {
        // Given
        before_all().await;
        // When
        join_the_shared_instance().await;
        println!("test2");
        // Then
    }

    #[tokio::test]
    async fn test_changemap() {
        // Given
        let server = before_all().await;
        // When
        let (char_id, _) = join_the_shared_instance().await;
        for _ in 0..60 {
            server.add_to_next_tick(GameEvent::CharacterChangeMap(CharacterChangeMap {
                char_id,
                new_map_name: "prt_fild09".to_string(),
                new_instance_id: 0,
                new_position: Some(Position { x: 100, y: 100, dir: 0 }),
            }));
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        // Then
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod loop_thread_tests {
    use std::collections::HashSet;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};
    use std::{env, fs, thread};

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;
    use models::item::DroppedItem;
    use movement::position::Position;
    use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};

    use crate::repository::model::item_model::InventoryItemModel;
    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{CharacterRemoveItem, GameEvent};
    use crate::server::model::events::map_event::{CharacterDropItems, MapEvent};
    use crate::server::model::map::Map;
    use crate::server::model::map_instance::MapInstance;
    use crate::server::model::map_instance_view::{MapInstanceView, MobView};
    use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems, ToMapItem, ToMapItemSnapshot};
    use crate::server::model::mob_spawn::MobSpawn;
    use crate::server::model::movement::{Movable, Movement};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::server::state::mob::Mob;
    use crate::tests::common;
    use crate::tests::common::create_mpsc;
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;

    const TIMEOUT: Duration = Duration::from_secs(5);

    // Linux truncates `comm` to 15 bytes, which keeps only 2 characters of the map
    // name after "map_instance_". Every test therefore needs its own 2
    // character prefix.
    fn thread_count(map_name: &str) -> usize {
        let full_name = format!("map_instance_{map_name}_loop_thread");
        let comm = &full_name[..15];
        fs::read_dir("/proc/self/task")
            .unwrap()
            .filter_map(|task| fs::read_to_string(task.ok()?.path().join("comm")).ok())
            .filter(|name| name.trim_end() == comm)
            .count()
    }

    fn wait_until(what: &str, timeout: Duration, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + timeout;
        while !condition() {
            assert!(Instant::now() < deadline, "timed out after {timeout:?} waiting for {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn walkable_cells() -> Vec<u16> {
        vec![CellType::Walkable.as_flag(); 100 * 100 + 1]
    }

    fn empty_map_instance(name: &str) -> Arc<MapInstance> {
        map_instance_with(name, walkable_cells(), MapItems::new(0), Default::default())
    }

    fn map_instance_with(name: &str, cells: Vec<u16>, map_items: MapItems, mob_spawns: Vec<MobSpawn>) -> Arc<MapInstance> {
        common::before_all();
        let map: &'static Map = Box::leak(Box::new(Map::new(
            100,
            100,
            100 * 100,
            name.to_string(),
            format!("{name}.gat"),
            Default::default(),
            mob_spawns,
            Default::default(),
        )));
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || receiver.iter().for_each(drop));
        Arc::new(MapInstance::from_map(
            Arc::new(Vm::new("../native_functions_list.txt", DebugFlag::None.value())),
            map,
            0,
            cells,
            sender,
            map_items,
            Arc::new(TasksQueue::new()),
        ))
    }

    /// Shuts the map thread down on drop, so a failed assertion does not leak
    /// it into other tests.
    struct RunningMapInstance(Arc<MapInstance>);

    impl Drop for RunningMapInstance {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }

    impl RunningMapInstance {
        fn start(map_instance: Arc<MapInstance>) -> Self {
            let sender = map_instance.client_notification_channel().clone();
            let service = MapInstanceService::new(
                sender.clone(),
                GlobalConfigService::instance(),
                MobService::new(sender, GlobalConfigService::instance()),
                Arc::new(TasksQueue::new()),
            );
            MapInstanceLoop::start_map_instance_thread(map_instance.clone(), service);
            Self(map_instance)
        }

        fn paused(&self) -> bool {
            self.0.view().mob_movement_paused()
        }

        fn toggle_pause_and_wait(&self) {
            let paused = self.paused();
            self.0.add_to_next_tick(MapEvent::AdminTogglePauseMobMovement);
            wait_until("pause toggle", TIMEOUT, || self.paused() != paused);
        }

        /// Measures how long a delayed toggle takes to be applied by a loop
        /// already running.
        fn time_delayed_toggle(&self, delay: u128) -> Duration {
            self.toggle_pause_and_wait();
            self.toggle_pause_and_wait();
            let start = Instant::now();
            self.0.add_to_delayed_tick(MapEvent::AdminTogglePauseMobMovement, delay);
            wait_until("delayed pause toggle", TIMEOUT, || self.paused());
            start.elapsed()
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn s1_map_instance_runs_on_a_single_thread() {
        // Given
        let map_instance = empty_map_instance("q1_s1");
        assert_eq!(thread_count("q1_s1"), 0);
        // When
        let running = RunningMapInstance::start(map_instance);
        running.toggle_pause_and_wait();
        // Then
        // A thread names itself after spawning, so keep the highest count seen over a
        // window.
        let mut highest = 0;
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            highest = highest.max(thread_count("q1_s1"));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(highest, 1, "expected exactly one thread for the map instance");
    }

    #[test]
    fn s9_delayed_event_does_not_run_early() {
        // Given
        let running = RunningMapInstance::start(empty_map_instance("d9_s9"));
        // When
        let elapsed = running.time_delayed_toggle(400);
        // Then
        // Lower bound is the criterion: delay minus one 40 ms queue tick.
        assert!(elapsed >= Duration::from_millis(360), "ran early, after {elapsed:?}");
        // Upper bound only leaves room for scheduler jitter.
        assert!(elapsed <= Duration::from_millis(600), "ran late, after {elapsed:?}");
    }

    #[test]
    fn s10_event_under_half_a_tick_runs_on_next_pop() {
        // Given
        let running = RunningMapInstance::start(empty_map_instance("e0_s10"));
        // When
        let elapsed = running.time_delayed_toggle(10);
        // Then
        assert!(elapsed <= Duration::from_millis(200), "stuck for {elapsed:?}");
    }

    #[test]
    fn s13_pause_stops_mob_ai_but_not_current_path() {
        const IDLE: u32 = 83001;
        const WALKER: u32 = 83002;
        const TARGET: u32 = 150000;
        // Given
        let map_instance = empty_map_instance("p3_s13");
        let mut idle: Mob = create_mob(IDLE, "PORING");
        // A passive mob with a target in chase range gets a path on the next AI run,
        // with no randomness.
        idle.target_id = Some(TARGET);
        let mut walker = create_mob(WALKER, "PORING");
        walker.x = 10;
        walker.y = 10;
        walker.status.set_speed(100);
        walker.movements = (11..=15).rev().map(|x| Movement::new(x, 10, 0)).collect();
        assert!(walker.transition_to_moving());
        {
            let mut state = map_instance.state_mut();
            state.insert_mob(idle);
            state.insert_mob(walker);
            state.update_characters(vec![MapItemSnapshot {
                map_item: MapItem::new(TARGET, 0, MapItemType::Character),
                position: Position { x: 85, y: 90, dir: 0 },
            }]);
        }
        map_instance.publish_view();
        // Queued before the thread starts, so the pause applies before the first AI run
        // is due.
        map_instance.add_to_next_tick(MapEvent::AdminTogglePauseMobMovement);
        // When
        let running = RunningMapInstance::start(map_instance.clone());
        let mob = |id: u32| map_instance.view().get_mob(id).cloned().unwrap();
        wait_until("walker to finish its path", TIMEOUT, || !mob(WALKER).is_moving());
        // Several periods of mob_action_refresh_frequency (0.2 s in the test config).
        thread::sleep(Duration::from_millis(800));
        // Then
        assert!(running.paused());
        assert_eq!((mob(WALKER).x, mob(WALKER).y), (15, 10));
        assert!(mob(WALKER).is_idle());
        assert!(mob(IDLE).is_idle());
        assert!(!mob(IDLE).is_moving());
        assert_eq!((mob(IDLE).x, mob(IDLE).y), (90, 90));
        // When
        running.toggle_pause_and_wait();
        // Then
        wait_until("AI to resume", TIMEOUT, || mob(IDLE).is_chasing());
    }

    const S14_CHILD: &str = "RO_S14_CHILD";

    // The log goes to the process stdout through the global subscriber, so the
    // scenario runs in a child test process whose output can be read.
    #[test]
    #[cfg(target_os = "linux")]
    fn s14_shutdown_stops_the_thread_and_logs_once() {
        if env::var_os(S14_CHILD).is_some() {
            // Given
            let running = RunningMapInstance::start(empty_map_instance("z4_s14"));
            running.toggle_pause_and_wait();
            assert!(thread_count("z4_s14") > 0);
            // When
            running.0.shutdown();
            // Then
            wait_until("map threads to exit", Duration::from_secs(1), || thread_count("z4_s14") == 0);
            return;
        }
        let module = module_path!().split_once("::").unwrap().1;
        let output = Command::new(env::current_exe().unwrap())
            .args([
                &format!("{module}::s14_shutdown_stops_the_thread_and_logs_once"),
                "--exact",
                "--nocapture",
            ])
            .env(S14_CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "child failed:\n{stdout}"
        );
        assert_eq!(
            stdout.matches("Shutdown map_instance_z4_s14_loop_thread").count(),
            1,
            "{stdout}"
        );
        assert!(!stdout.contains("mob_movement_thread"), "{stdout}");
    }

    // PL-52 S1
    #[test]
    fn cells_are_readable_off_the_loop_and_shared_with_the_state() {
        // Given
        let mut cells = walkable_cells();
        cells[4 * 100 + 3] |= CellType::Warp.as_flag();
        // When
        let map_instance = map_instance_with("s1_cells", cells.clone(), MapItems::new(0), Default::default());
        // Then
        assert_eq!(map_instance.cells(), cells.as_slice());
        assert!(map_instance.is_warp_cell(3, 4));
        assert!(!map_instance.is_warp_cell(0, 0));
        assert!(!map_instance.is_warp_cell(map_instance.x_size() + 5, 0));
        assert!(!map_instance.is_warp_cell(0, map_instance.y_size() + 5));
        assert!(Arc::ptr_eq(&map_instance.cells_arc(), &map_instance.state().cells_arc()));
    }

    // PL-52 S2
    #[test]
    fn map_without_cells_has_no_warp_cell() {
        // Given
        let map_instance = map_instance_with("s2_cells", vec![], MapItems::new(0), Default::default());
        // When
        let is_warp = map_instance.is_warp_cell(1, 1);
        // Then
        assert!(!is_warp);
        assert!(map_instance.cells().is_empty());
    }

    const WARP_ITEM: u32 = 400001;

    // PL-52 S3
    #[test]
    fn view_is_published_when_the_instance_is_created() {
        // Given
        let mut map_items = MapItems::new(0);
        map_items.insert(WARP_ITEM, MapItem::new(WARP_ITEM, 45, MapItemType::Warp));
        // When
        let map_instance = map_instance_with("s3_view", walkable_cells(), map_items, Default::default());
        let view = map_instance.view();
        // Then
        assert_eq!(view.map_items().len(), 1);
        let warp = view.get_map_item(WARP_ITEM).unwrap();
        assert_eq!(*warp.object_type(), MapItemType::Warp);
        assert_eq!(warp.client_item_class(), 45);
        assert!(view.mobs().is_empty());
        assert!(view.dropped_items().is_empty());
        assert!(!view.mob_movement_paused());
    }

    // PL-52 S4
    #[test]
    fn view_follows_items_dropped_by_the_running_loop() {
        // Given
        let running = RunningMapInstance::start(empty_map_instance("v4_s4"));
        let item = InventoryItemModel::from_item_model(GlobalConfigService::instance().get_item(501), 3, true);
        // When
        running.0.add_to_next_tick(MapEvent::CharDropItems(CharacterDropItems {
            owner_id: 150000,
            char_x: 50,
            char_y: 50,
            item_removal_info: vec![(
                item,
                CharacterRemoveItem {
                    char_id: 150000,
                    index: 0,
                    amount: 3,
                    price: 0,
                },
            )],
        }));
        // Then
        wait_until("dropped item in the view", Duration::from_secs(10), || {
            !running.0.view().dropped_items().is_empty()
        });
        let view = running.0.view();
        assert_eq!(view.dropped_items().len(), 1);
        let id = view.dropped_items().keys().next().unwrap();
        let dropped = view.get_dropped_item(*id).unwrap();
        assert_eq!(dropped.map_item_id, *id);
        assert_eq!(dropped.item_id, 501);
        assert_eq!(dropped.amount, 3);
        assert_eq!(dropped.owner_id, Some(150000));
        // The loop drops on a cell next to the character, towards the origin.
        assert!((49..=50).contains(&dropped.location.x), "x: {}", dropped.location.x);
        assert!((49..=50).contains(&dropped.location.y), "y: {}", dropped.location.y);
        let map_item = view.get_map_item(*id).unwrap();
        assert_eq!(*map_item.object_type(), MapItemType::DroppedItem);
    }

    fn assert_view_matches_mob(view: &MobView, mob: &Mob) {
        assert_eq!(view.id, mob.id);
        assert_eq!(view.mob_id, mob.mob_id);
        assert_eq!(view.name_english, mob.name_english);
        assert_eq!((view.x, view.y), (mob.x, mob.y));
        assert_eq!(view.position(), mob.position());
        assert_eq!(view.is_moving(), mob.is_moving());
        assert_eq!(view.is_idle(), mob.is_idle());
        assert_eq!(view.is_chasing(), mob.is_chasing());
        assert_eq!(view.next_step, mob.movements.first().map(|movement| *movement.position()));
        assert_eq!(view.status.hp(), mob.status.hp());
        assert_eq!(view.status.speed(), mob.status.speed());
        let (view_item, mob_item) = (view.to_map_item(), mob.to_map_item());
        assert_eq!(view_item.id(), mob_item.id());
        assert_eq!(view_item.client_item_class(), mob_item.client_item_class());
        assert_eq!(view_item.object_type(), mob_item.object_type());
        assert_eq!(view.to_map_item_snapshot(), mob.to_map_item_snapshot());
    }

    // PL-52 S5
    #[test]
    fn mob_view_reports_what_the_mob_reports() {
        const WALKER: u32 = 84001;
        const IDLE: u32 = 84002;
        const CHASER: u32 = 84003;
        // Given
        common::before_all();
        let mut state = create_empty_map_instance_state();
        let mut walker = create_mob(WALKER, "PORING");
        walker.x = 10;
        walker.y = 11;
        walker.status.set_speed(123);
        walker.status.set_hp(7);
        walker.movements = vec![Movement::new(12, 11, 0), Movement::new(11, 11, 0)];
        assert!(walker.transition_to_moving());
        let mut chaser = create_mob(CHASER, "PORING");
        assert!(chaser.transition_to_chasing(150000));
        state.insert_mob(walker.clone());
        state.insert_mob(create_mob(IDLE, "PORING"));
        state.insert_mob(chaser.clone());
        // When
        let view = MapInstanceView::from_state(&state);
        // Then
        assert_eq!(view.mobs().len(), 3);
        assert_view_matches_mob(view.get_mob(WALKER).unwrap(), &walker);
        assert_view_matches_mob(view.get_mob(IDLE).unwrap(), state.get_mob(IDLE).unwrap());
        assert_view_matches_mob(view.get_mob(CHASER).unwrap(), &chaser);
        assert!(view.get_mob(WALKER).unwrap().is_moving());
        assert!(view.get_mob(IDLE).unwrap().is_idle());
        assert!(view.get_mob(CHASER).unwrap().is_chasing());
    }

    fn poring_spawn(amount: i16) -> MobSpawn {
        common::before_all();
        let mut spawn = MobSpawn::default();
        spawn.id = 1;
        spawn.mob_id = 1002;
        spawn.to_spawn_amount = amount;
        spawn.info = GlobalConfigService::instance().get_mob(1002).clone();
        spawn
    }

    // PL-52 S13
    #[test]
    fn view_snapshots_stay_consistent_while_mobs_are_killed_and_respawned() {
        const MOBS: usize = 50;
        // Given
        let map_instance = map_instance_with("w3_s13", walkable_cells(), MapItems::new(0), vec![poring_spawn(MOBS as i16)]);
        {
            let mut state = map_instance.state_mut();
            for id in 85000..85000 + MOBS as u32 {
                let mut mob = create_mob(id, "PORING");
                mob.movements = (91..=99).rev().map(|x| Movement::new(x, 90, 0)).collect();
                assert!(mob.transition_to_moving());
                state.insert_mob(mob);
            }
        }
        map_instance.publish_view();
        let running = RunningMapInstance::start(map_instance.clone());
        let stop = Arc::new(AtomicBool::new(false));
        // When
        let readers: Vec<_> = (0..2)
            .map(|_| {
                let map_instance = map_instance.clone();
                let stop = stop.clone();
                thread::spawn(move || {
                    let mut seen = HashSet::new();
                    let mut orphans = 0;
                    while !stop.load(Ordering::Relaxed) {
                        let view = map_instance.view();
                        for (id, item) in view.map_items().iter() {
                            if *item.object_type() == MapItemType::Mob {
                                seen.insert(*id);
                                if view.get_mob(*id).is_none() {
                                    orphans += 1;
                                }
                            }
                        }
                        thread::yield_now();
                    }
                    (seen, orphans)
                })
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            running.0.add_to_next_tick(MapEvent::AdminKillAllMobs(150000));
            thread::sleep(Duration::from_millis(20));
        }
        stop.store(true, Ordering::Relaxed);
        // Then
        for reader in readers {
            let (seen, orphans) = reader.join().expect("reader thread panicked");
            assert_eq!(orphans, 0, "map items of kind Mob without a mob in the same snapshot");
            assert!(seen.len() > MOBS, "mobs were not killed and respawned, saw only {}", seen.len());
        }
        // The loop thread survived the load.
        running.toggle_pause_and_wait();
    }

    struct RemovalSetup {
        map_instance: Arc<MapInstance>,
        service: MapInstanceService,
        server_task_queue: Arc<TasksQueue<GameEvent>>,
        notifications: Receiver<Notification>,
        dropped_item_id: u32,
    }

    /// A published dropped item, on an instance whose loop is not running so
    /// events can be handled from the test thread.
    fn instance_with_published_item(name: &str) -> RemovalSetup {
        let map_instance = empty_map_instance(name);
        let dropped_item_id = 86001;
        map_instance.state_mut().insert_dropped_item(DroppedItem {
            map_item_id: dropped_item_id,
            item_id: 501,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 1,
            is_identified: true,
        });
        map_instance.publish_view();
        let (sender, notifications) = create_mpsc::<Notification>();
        let server_task_queue = Arc::new(TasksQueue::new());
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            server_task_queue.clone(),
        );
        RemovalSetup {
            map_instance,
            service,
            server_task_queue,
            notifications,
            dropped_item_id,
        }
    }

    // PL-52 S6
    #[test]
    fn removing_a_dropped_item_updates_the_view_and_notifies_the_game_loop() {
        // Given
        let setup = instance_with_published_item("r6_s6");
        assert!(setup.map_instance.view().get_dropped_item(setup.dropped_item_id).is_some());
        assert!(setup.server_task_queue.is_empty());
        let notifications = setup.notifications;
        thread::spawn(move || notifications.iter().for_each(drop));
        // When
        MapInstanceLoop::handle_event(
            &setup.map_instance,
            &setup.service,
            MapEvent::RemoveDroppedItemFromMap(setup.dropped_item_id),
            0,
        );
        // Then
        assert!(setup.map_instance.view().get_dropped_item(setup.dropped_item_id).is_none());
        assert!(setup.map_instance.view().get_map_item(setup.dropped_item_id).is_none());
        assert_eq!(
            setup.server_task_queue.pop(),
            Some(vec![GameEvent::MapNotifyItemRemoved(setup.dropped_item_id)])
        );
        assert!(setup.server_task_queue.pop().is_none());
    }

    // PL-52 S6, ordering: the game loop unlocks the item when notified, so the view
    // has to be up to date by then.
    #[test]
    fn game_loop_is_not_notified_before_the_view_is_published() {
        // Given
        let setup = instance_with_published_item("o6_s6");
        thread::scope(|scope| {
            // A reader holding the view lock keeps the publication pending.
            let reader = setup.map_instance.view_lock().read().unwrap();
            // When
            scope.spawn(|| {
                MapInstanceLoop::handle_event(
                    &setup.map_instance,
                    &setup.service,
                    MapEvent::RemoveDroppedItemFromMap(setup.dropped_item_id),
                    0,
                )
            });
            // The disappear packet is sent right before the publication.
            setup.notifications.recv_timeout(TIMEOUT).expect("item disappear packet");
            thread::sleep(Duration::from_millis(200));
            // Then
            assert!(setup.server_task_queue.is_empty(), "notified while the view is still stale");
            drop(reader);
        });
        assert_eq!(
            setup.server_task_queue.pop(),
            Some(vec![GameEvent::MapNotifyItemRemoved(setup.dropped_item_id)])
        );
    }

    fn panic_message_off_the_loop_thread(access: impl FnOnce() + Send + 'static) -> String {
        let payload = thread::spawn(access).join().expect_err("access off the loop thread did not panic");
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|message| message.to_string()))
            .expect("panic payload is not a message")
    }

    // PL-52 S10. The guard only exists in debug builds.
    #[test]
    #[cfg(debug_assertions)]
    fn state_is_only_accessible_from_the_loop_thread_once_it_runs() {
        // Given
        let map_instance = empty_map_instance("g1_s10");
        map_instance.state_mut().insert_mob(create_mob(88001, "PORING"));
        assert!(map_instance.state().get_mob(88001).is_some());
        let running = RunningMapInstance::start(map_instance.clone());
        running.toggle_pause_and_wait();
        // When
        let shared = map_instance.clone();
        let read = panic_message_off_the_loop_thread(move || {
            shared.state();
        });
        let shared = map_instance.clone();
        let write = panic_message_off_the_loop_thread(move || {
            shared.state_mut();
        });
        // Then
        assert!(read.contains("accessed off its loop thread"), "{read}");
        assert!(write.contains("accessed off its loop thread"), "{write}");
        assert!(read.contains("g1_s10"), "{read}");
        // The loop thread itself still has access.
        running.toggle_pause_and_wait();
    }
}
