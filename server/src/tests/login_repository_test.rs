#![cfg(feature = "integration_tests")]

use sqlx::Executor;

use crate::repository::LoginRepository;
use crate::server::request_handler::login::hash_password;
use crate::tests::common::integration_test::{before_all, pg_repository, server};

async fn on_server_runtime<F: std::future::Future<Output = ()> + Send + 'static>(future: F) {
    if let Err(e) = server().runtime().spawn(future).await {
        std::panic::resume_unwind(e.into_panic());
    }
}

fn run_id() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos()
        % 1_000_000
}

#[tokio::test]
async fn login_repository_roundtrip() {
    before_all().await;
    on_server_runtime(async move {
        let run = run_id();
        let account_id = 6_000_000 + run;
        let username = format!("lr{run}");
        let repository = pg_repository();
        repository
            .pool
            .execute(
                sqlx::query(
                    "INSERT INTO ragnarok.login (account_id, userid, user_pass, group_id, state, unban_time) VALUES ($1, $2, 'plain', 10, \
                     5, 77)",
                )
                .bind(account_id as i32)
                .bind(&username),
            )
            .await
            .unwrap();

        let row = repository.find_login(username.clone()).await.unwrap().unwrap();
        assert_eq!(
            (row.account_id, row.user_pass.as_str(), row.group_id, row.state, row.unban_time),
            (account_id, "plain", 10, 5, 77)
        );
        assert!(repository.find_login(format!("missing{run}")).await.unwrap().is_none());

        assert!(repository.verify_password(account_id, "plain".to_string()).await.unwrap());
        assert!(!repository.verify_password(account_id, "other".to_string()).await.unwrap());

        let hash = hash_password("plain", 4).unwrap();
        repository.update_password_hash(account_id, hash.clone()).await.unwrap();
        let row = repository.find_login(username).await.unwrap().unwrap();
        assert_eq!(row.user_pass, hash);
        assert!(repository.verify_password(account_id, "plain".to_string()).await.unwrap());
        assert!(!repository.verify_password(account_id, "other".to_string()).await.unwrap());
    })
    .await;
}
