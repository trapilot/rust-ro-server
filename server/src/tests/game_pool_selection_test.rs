use std::sync::Arc;

use configuration::configuration::DatabaseConfig;
use tokio::runtime::Runtime;

use crate::repository::{PgRepository, in_game_context, mark_game_thread, with_shared_pool};

fn pool_size(repository: &PgRepository) -> u32 {
    repository.pool().options().get_max_connections()
}

fn lazy_repository(runtime: &Arc<Runtime>) -> PgRepository {
    let configuration = DatabaseConfig {
        db: "ragnarok".to_string(),
        host: "127.0.0.1".to_string(),
        port: 1,
        username: "ragnarok".to_string(),
        password: Some("ragnarok".to_string()),
        max_connections: 10,
        acquire_timeout_ms: 5000,
        game_max_connections: 2,
        game_acquire_timeout_ms: 500,
        game_statement_timeout_ms: 2000,
    };
    PgRepository::new_pg_lazy(&configuration, runtime.clone()).unwrap()
}

#[test]
fn pool_selection_follows_game_thread_flag() {
    let runtime = Arc::new(Runtime::new().unwrap());
    let _guard = runtime.enter();
    let repository = lazy_repository(&runtime);

    assert_eq!(pool_size(&repository), 10);
    mark_game_thread(true);
    assert_eq!(pool_size(&repository), 2);
    with_shared_pool(|| assert_eq!(pool_size(&repository), 10));
    assert_eq!(pool_size(&repository), 2);
    mark_game_thread(false);
    assert_eq!(pool_size(&repository), 10);
}

#[test]
fn db_job_scope_uses_game_pool() {
    let runtime = Arc::new(Runtime::new().unwrap());
    let _guard = runtime.enter();
    let repository = Arc::new(lazy_repository(&runtime));
    assert_eq!(pool_size(&repository), 10);

    let inside = {
        let repository = repository.clone();
        runtime.block_on(async move {
            let spawned = tokio::spawn(in_game_context(async move {
                let before_yield = pool_size(&repository);
                tokio::task::yield_now().await;
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                (before_yield, pool_size(&repository))
            }));
            spawned.await.unwrap()
        })
    };

    assert_eq!(inside, (2, 2));
    assert_eq!(pool_size(&repository), 10);
}
