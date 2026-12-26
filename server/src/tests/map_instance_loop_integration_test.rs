#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::time::{Duration, Instant};

    use movement::position::Position;

    use crate::server::model::events::game_event::{CharacterChangeMap, GameEvent};
    use crate::server::model::events::map_event::MapEvent;
    use crate::tests::common::integration_test::{before_all, character_join_game, on_server_runtime, pg_repository, server};

    #[tokio::test]
    async fn concurrency_testKillMonsterWhileMoving() {
        // Given
        let server = before_all().await;
        // When
        println!("test1");
        let char_id = character_join_game().await;
        let map_instance = server
            .on_game_thread(move |_, state| {
                let character = state.get_character_unsafe(char_id);
                state.get_map_instance_from_character(character).clone().unwrap()
            })
            .unwrap();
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
        character_join_game().await;
        println!("test2");
        // Then
    }

    #[tokio::test]
    async fn test_changemap() {
        // Given
        let server = before_all().await;
        // When
        let char_id = character_join_game().await;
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

    #[tokio::test]
    async fn before_all_returns_after_game_thread_bound() {
        let server = before_all().await;
        assert!(
            !server.is_game_thread_or_unbound(),
            "before_all returned before the game thread was bound"
        );
    }

    #[tokio::test]
    async fn game_thread_does_not_wait_for_a_locked_persistence_write() {
        // Given
        before_all().await;
        let char_id = character_join_game().await;
        // When
        let (answered_in_time, waited) = on_server_runtime(move |runtime| {
            runtime.block_on(async move {
                let mut row_lock = pg_repository().pool.begin().await.unwrap();
                sqlx::query("SELECT char_id FROM ragnarok.char WHERE char_id = $1 FOR UPDATE")
                    .bind(char_id as i32)
                    .execute(&mut *row_lock)
                    .await
                    .unwrap();
                // Once a job has started, on_game_thread waits for it without limit, so call it off the test thread.
                let (answered_sender, answered) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let reply = server().on_game_thread(move |server, state| {
                        let character = state.characters_mut().get_mut(&char_id).unwrap();
                        for _ in 0..3 {
                            server.character_service().gain_base_exp(character, 0);
                        }
                    });
                    let _ = answered_sender.send(reply.is_some());
                });
                let started = Instant::now();
                let answered_in_time = answered.recv_timeout(Duration::from_secs(5));
                let waited = started.elapsed();
                row_lock.rollback().await.unwrap();
                (answered_in_time, waited)
            })
        });
        // Then
        assert_eq!(
            answered_in_time,
            Ok(true),
            "game thread waited on a persistence write held by a row lock ({waited:?})"
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod published_view_ordering_tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use models::item::DroppedItem;
    use movement::position::Position;

    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::game_event::GameEvent;
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::create_mpsc;
    use crate::tests::common::map_instance_helper::create_empty_map_instance;

    const DROPPED_ITEMS: u32 = 2000;

    #[test]
    fn map_instance_loop_should_publish_view_before_item_removed_notification() {
        // Given
        common::before_all();
        let (client_notification_sender, client_notification_receiver) = create_mpsc();
        std::thread::spawn(move || while client_notification_receiver.recv().is_ok() {});
        let server_task_queue = Arc::new(TasksQueue::<GameEvent>::new());
        let map_instance = Arc::new(create_empty_map_instance(
            client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        let map_instance_service = MapInstanceService::new(
            client_notification_sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(client_notification_sender, GlobalConfigService::instance()),
            server_task_queue.clone(),
        );
        let clover = GlobalConfigService::instance().get_item_id_from_name("Clover") as i32;
        for map_item_id in 1..=DROPPED_ITEMS {
            map_instance.state_mut().insert_dropped_item(DroppedItem {
                map_item_id,
                item_id: clover,
                location: Position { x: 50, y: 50, dir: 0 },
                sub_location: Position { x: 3, y: 3, dir: 0 },
                owner_id: None,
                dropped_at: 0,
                amount: 1,
                is_identified: true,
            });
            map_instance.add_to_next_tick(MapEvent::RemoveDroppedItemFromMap(map_item_id));
        }
        map_instance.publish_view();
        // When
        let loop_thread = MapInstanceLoop::start_map_instance_thread(map_instance.clone(), map_instance_service);
        // Then
        let mut notified = 0;
        let deadline = Instant::now() + Duration::from_secs(10);
        while notified < DROPPED_ITEMS && Instant::now() < deadline {
            let Some(events) = server_task_queue.pop() else {
                std::thread::yield_now();
                continue;
            };
            for event in events {
                let GameEvent::MapNotifyItemRemoved(map_item_id) = event else {
                    continue;
                };
                notified += 1;
                assert!(
                    map_instance.view().get_dropped_item(map_item_id).is_none(),
                    "item {map_item_id} notified as removed while the published view still holds it"
                );
            }
        }
        map_instance.shutdown();
        loop_thread.join().unwrap();
        assert_eq!(notified, DROPPED_ITEMS);
    }
}
