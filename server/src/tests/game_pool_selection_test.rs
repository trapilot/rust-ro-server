use std::sync::Arc;

use configuration::configuration::DatabaseConfig;
use tokio::runtime::Runtime;

use crate::repository::{PgRepository, mark_game_thread, with_shared_pool};

fn pool_size(repository: &PgRepository) -> u32 {
    repository.pool().options().get_max_connections()
}

#[test]
fn pool_selection_follows_game_thread_flag() {
    let runtime = Arc::new(Runtime::new().unwrap());
    let _guard = runtime.enter();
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
    let repository = PgRepository::new_pg_lazy(&configuration, runtime.clone()).unwrap();

    assert_eq!(pool_size(&repository), 10);
    mark_game_thread(true);
    assert_eq!(pool_size(&repository), 2);
    with_shared_pool(|| assert_eq!(pool_size(&repository), 10));
    assert_eq!(pool_size(&repository), 2);
    mark_game_thread(false);
    assert_eq!(pool_size(&repository), 10);
}
