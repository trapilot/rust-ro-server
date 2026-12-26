#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::LoginRepository;
    use crate::repository::login_repository::LoginAccount;
    use crate::tests::common::integration_test::{before_all, on_server_runtime, pg_repository, server};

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
        before_all().await;

        let (account, stored) = on_server_runtime(|runtime| {
            runtime.block_on(async {
                let repository = pg_repository();
                let account = repository.login("admin".to_string(), "qwertz".to_string()).await.unwrap();
                let stored: String = sqlx::query_scalar("SELECT user_pass FROM ragnarok.login WHERE account_id = 2000000")
                    .fetch_one(&repository.pool)
                    .await
                    .unwrap();
                (account, stored)
            })
        });

        assert_eq!(
            account,
            LoginAccount {
                account_id: 2000000,
                group_id: 99
            }
        );
        assert!(stored.starts_with("$argon2id$"));
        assert!(!stored.contains("qwertz"));
    }

    #[tokio::test]
    async fn login_verifies_hashed_password() {
        before_all().await;

        let (first, second, wrong) = on_server_runtime(|runtime| {
            runtime.block_on(async {
                let repository = pg_repository();
                let first = repository.login("admin".to_string(), "qwertz".to_string()).await;
                let second = repository.login("admin".to_string(), "qwertz".to_string()).await;
                let wrong = repository.login("admin".to_string(), "wrong".to_string()).await;
                (first, second, wrong)
            })
        });

        assert!(first.is_ok());
        assert!(second.is_ok());
        assert!(wrong.is_err());
    }

    #[tokio::test]
    async fn login_unknown_user_is_err() {
        before_all().await;

        let result = on_server_runtime(|runtime| runtime.block_on(server().repository.login("nobody".to_string(), "x".to_string())));

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn login_rejects_empty_password() {
        before_all().await;

        let result = on_server_runtime(|runtime| {
            runtime.block_on(async {
                let repository = pg_repository();
                sqlx::query(
                    "INSERT INTO ragnarok.login (account_id, userid, user_pass) VALUES (2000100, 'empty_pw', '') ON CONFLICT DO NOTHING",
                )
                .execute(&repository.pool)
                .await
                .unwrap();
                repository.login("empty_pw".to_string(), String::new()).await
            })
        });

        assert!(result.is_err());
    }
}
