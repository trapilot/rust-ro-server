#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use std::sync::Arc;

    use crate::repository::{PgRepository, ScriptVariableRepository};
    use crate::tests::common::integration_test::before_all_with_pg_repository;

    const CHAR_ID: u32 = 150000;
    const ACCOUNT_ID: u32 = 2000159;
    const SEEDED_ACCOUNT_ID: u32 = 2000000;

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

    #[tokio::test]
    async fn account_num_variable_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_account_num_save(ACCOUNT_ID, "#t_acc_num".to_string(), 0, 42);
            repository.script_variable_account_num_fetch_one(ACCOUNT_ID, "#t_acc_num".to_string(), 0)
        });
        // Then
        assert_eq!(42, value);
    }

    #[tokio::test]
    async fn account_str_variable_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_account_str_save(ACCOUNT_ID, "#t_acc_str$".to_string(), 0, "hello".to_string());
            repository.script_variable_account_str_fetch_one(ACCOUNT_ID, "#t_acc_str$".to_string(), 0)
        });
        // Then
        assert_eq!("hello", value);
    }

    #[tokio::test]
    async fn account_num_array_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let mut rows = off_runtime(|| {
            repository.script_variable_account_num_save(ACCOUNT_ID, "t_acc_arr".to_string(), 0, 1);
            repository.script_variable_account_num_save(ACCOUNT_ID, "t_acc_arr".to_string(), 1, 2);
            repository.script_variable_account_num_fetch_all(ACCOUNT_ID, "t_acc_arr".to_string())
        });
        rows.sort();
        // Then
        assert_eq!(vec![(0, 1), (1, 2)], rows);
    }

    #[tokio::test]
    async fn account_str_array_round_trips() {
        // Given
        let repository = repository().await;
        // When
        let mut rows = off_runtime(|| {
            repository.script_variable_account_str_save(ACCOUNT_ID, "t_acc_sarr$".to_string(), 0, "a".to_string());
            repository.script_variable_account_str_save(ACCOUNT_ID, "t_acc_sarr$".to_string(), 2, "c".to_string());
            repository.script_variable_account_str_fetch_all(ACCOUNT_ID, "t_acc_sarr$".to_string())
        });
        rows.sort();
        // Then
        assert_eq!(vec![(0, "a".to_string()), (2, "c".to_string())], rows);
    }

    #[tokio::test]
    async fn account_variable_save_overwrites() {
        // Given
        let repository = repository().await;
        // When
        let value = off_runtime(|| {
            repository.script_variable_account_num_save(ACCOUNT_ID, "t_acc_over".to_string(), 0, 1);
            repository.script_variable_account_num_save(ACCOUNT_ID, "t_acc_over".to_string(), 0, 2);
            repository.script_variable_account_num_fetch_one(ACCOUNT_ID, "t_acc_over".to_string(), 0)
        });
        // Then
        assert_eq!(2, value);
    }

    #[tokio::test]
    async fn account_seed_rows_are_readable() {
        // Given
        let repository = repository().await;
        // When
        let rows = off_runtime(|| repository.script_variable_account_num_fetch_all(SEEDED_ACCOUNT_ID, "c".to_string()));
        // Then
        assert_eq!(4, rows.len());
    }

    #[tokio::test]
    async fn account_variable_isolated_by_account() {
        // Given
        let repository = repository().await;
        // When
        let (one, all) = off_runtime(|| {
            repository.script_variable_account_num_save(ACCOUNT_ID, "t_acc_iso".to_string(), 0, 7);
            (
                repository.script_variable_account_num_fetch_one(ACCOUNT_ID + 1, "t_acc_iso".to_string(), 0),
                repository.script_variable_account_num_fetch_all(ACCOUNT_ID + 1, "t_acc_iso".to_string()),
            )
        });
        // Then
        assert_eq!(0, one);
        assert!(all.is_empty());
    }
}
