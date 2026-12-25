#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::LoginRepository;
    use crate::repository::login_repository::LoginAccount;
    use crate::tests::common::integration_test::{before_all, on_server_runtime, server};

    #[tokio::test]
    async fn login_repository_returns_group_id() {
        before_all().await;

        let account =
            on_server_runtime(|runtime| runtime.block_on(server().repository.login("admin".to_string(), "qwertz".to_string()))).unwrap();

        assert_eq!(
            account,
            LoginAccount {
                account_id: 2000000,
                group_id: 99
            }
        );
    }

    #[tokio::test]
    async fn login_rehashes_plaintext_password() {
        let repository = before_all_with_pg_repository().await;

        let account = repository.login("admin".to_string(), "qwertz".to_string()).await.unwrap();

        assert_eq!(
            account,
            LoginAccount {
                account_id: 2000000,
                group_id: 99
            }
        );
        let stored: String = sqlx::query_scalar("SELECT user_pass FROM ragnarok.login WHERE account_id = 2000000")
            .fetch_one(&repository.pool)
            .await
            .unwrap();
        assert!(stored.starts_with("$argon2id$"));
        assert!(!stored.contains("qwertz"));
    }

    #[tokio::test]
    async fn login_verifies_hashed_password() {
        let repository = before_all_with_pg_repository().await;

        repository.login("admin".to_string(), "qwertz".to_string()).await.unwrap();

        assert!(repository.login("admin".to_string(), "qwertz".to_string()).await.is_ok());
        assert!(repository.login("admin".to_string(), "wrong".to_string()).await.is_err());
    }

    #[tokio::test]
    async fn login_unknown_user_is_err() {
        let repository = before_all_with_pg_repository().await;

        assert!(repository.login("nobody".to_string(), "x".to_string()).await.is_err());
    }

    #[tokio::test]
    async fn login_rejects_empty_password() {
        let repository = before_all_with_pg_repository().await;
        sqlx::query("INSERT INTO ragnarok.login (account_id, userid, user_pass) VALUES (2000100, 'empty_pw', '') ON CONFLICT DO NOTHING")
            .execute(&repository.pool)
            .await
            .unwrap();

        assert!(repository.login("empty_pw".to_string(), String::new()).await.is_err());
    }
}
