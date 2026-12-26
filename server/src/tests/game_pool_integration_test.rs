#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::time::{Duration, Instant};

    use sqlx::postgres::PgPoolOptions;

    use crate::repository::{CameraViewRepository, PgRepository, mark_game_thread};
    use crate::tests::common::integration_test::{before_all, on_server_runtime, pg_repository};

    const SHARED_POOL_SIZE: u32 = 3;

    #[tokio::test]
    async fn game_thread_query_is_not_blocked_by_shared_pool_saturation() {
        before_all().await;
        let base_options = pg_repository().pool.connect_options().as_ref().clone();
        let game_thread_elapsed = on_server_runtime(move |runtime| {
            let server_runtime = pg_repository().runtime.clone();
            let _guard = runtime.enter();
            let shared_pool = PgPoolOptions::new()
                .max_connections(SHARED_POOL_SIZE)
                .acquire_timeout(Duration::from_secs(5))
                .connect_lazy_with(base_options.clone());
            let game_pool = PgPoolOptions::new()
                .max_connections(2)
                .acquire_timeout(Duration::from_millis(500))
                .connect_lazy_with(PgRepository::game_connect_options(base_options, 2000));
            let repository = PgRepository::from_pools(shared_pool.clone(), game_pool.clone(), server_runtime);
            runtime.block_on(async {
                sqlx::query("SELECT 1").execute(&game_pool).await.unwrap();
                let hogs: Vec<_> = (0..SHARED_POOL_SIZE)
                    .map(|_| {
                        let pool = shared_pool.clone();
                        tokio::spawn(async move { sqlx::query("SELECT pg_sleep(3)").execute(&pool).await })
                    })
                    .collect();
                tokio::time::sleep(Duration::from_millis(300)).await;
                let elapsed = std::thread::spawn({
                    let runtime = repository.runtime.clone();
                    move || {
                        mark_game_thread(true);
                        let started = Instant::now();
                        runtime.block_on(repository.load_camera_view(910_002)).unwrap();
                        started.elapsed()
                    }
                })
                .join()
                .unwrap();
                for hog in hogs {
                    hog.await.unwrap().unwrap();
                }
                elapsed
            })
        });

        assert!(
            game_thread_elapsed < Duration::from_millis(200),
            "game thread query took {game_thread_elapsed:?} while the shared pool was saturated"
        );
    }

    #[tokio::test]
    async fn game_pool_enforces_statement_timeout() {
        before_all().await;
        let base_options = pg_repository().pool.connect_options().as_ref().clone();
        let (result, elapsed) = on_server_runtime(move |runtime| {
            let _guard = runtime.enter();
            let game_pool = PgPoolOptions::new()
                .max_connections(2)
                .acquire_timeout(Duration::from_millis(500))
                .connect_lazy_with(PgRepository::game_connect_options(base_options, 2000));
            runtime.block_on(async {
                sqlx::query("SELECT 1").execute(&game_pool).await.unwrap();
                let started = Instant::now();
                let result = sqlx::query("SELECT pg_sleep(3)").execute(&game_pool).await;
                (result.is_err(), started.elapsed())
            })
        });

        assert!(result, "pg_sleep(3) must be cancelled by the statement timeout");
        assert!(
            elapsed > Duration::from_millis(1500) && elapsed < Duration::from_millis(2800),
            "statement timeout fired after {elapsed:?}"
        );
    }
}
