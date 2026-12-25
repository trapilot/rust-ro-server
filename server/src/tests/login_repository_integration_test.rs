#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::LoginRepository;
    use crate::repository::login_repository::LoginAccount;
    use crate::tests::common::integration_test::before_all_with_pg_repository;

    #[tokio::test]
    async fn login_repository_returns_group_id() {
        let repository = before_all_with_pg_repository().await;

        let account = repository.login("admin".to_string(), "qwertz".to_string()).await.unwrap();

        assert_eq!(
            account,
            LoginAccount {
                account_id: 2000000,
                group_id: 99
            }
        );
    }
}
