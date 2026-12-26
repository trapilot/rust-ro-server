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
}
