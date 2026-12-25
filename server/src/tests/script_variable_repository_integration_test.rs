#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::sync::Arc;

    use crate::repository::{PgRepository, ScriptVariableRepository};
    use crate::tests::common::integration_test::before_all_with_pg_repository;

    const CHAR_ID: u32 = 150000;

    async fn repository() -> Arc<PgRepository> {
        before_all_with_pg_repository().await
    }

    // The repository blocks on its own runtime, which is not allowed on a #[tokio::test] thread.
    fn off_runtime<T: Send>(work: impl FnOnce() -> T + Send) -> T {
        std::thread::scope(|scope| scope.spawn(work).join().unwrap())
    }

    #[tokio::test]
    async fn server_num_variable_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_server_num_save("$t_num".to_string(), 0, 42);
            repository.script_variable_server_num_fetch_one("$t_num".to_string(), 0)
        });
        // Then
        assert_eq!(42, value);
    }

    #[tokio::test]
    async fn server_str_variable_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_server_str_save("$t_str$".to_string(), 0, "hello".to_string());
            repository.script_variable_server_str_fetch_one("$t_str$".to_string(), 0)
        });
        // Then
        assert_eq!("hello", value);
    }

    #[tokio::test]
    async fn char_str_save_truncates_long_value() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_char_str_save(CHAR_ID, "t_long$".to_string(), 0, "x".repeat(300));
            repository.script_variable_char_str_fetch_one(CHAR_ID, "t_long$".to_string(), 0)
        });
        // Then
        assert_eq!(254, value.chars().count());
    }

    #[tokio::test]
    async fn script_variable_save_rejects_long_key() {
        // Given
        let repository = repository().await;
        let long_key = "t_".to_string() + &"k".repeat(38);
        assert_eq!(40, long_key.chars().count());
        // When
        let rows = off_runtime(|| {
            repository.script_variable_char_num_save(CHAR_ID, long_key.clone(), 0, 7);
            repository.script_variable_char_num_fetch_all(CHAR_ID, long_key.clone())
        });
        // Then
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn server_num_fetch_non_numeric_is_zero() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_server_str_save("$t_nan".to_string(), 0, "abc".to_string());
            repository.script_variable_server_num_fetch_one("$t_nan".to_string(), 0)
        });
        // Then
        assert_eq!(0, value);
    }
}
