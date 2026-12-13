use async_trait::async_trait;
use sqlx::{Error, Row};

use crate::repository::{LoginRepository, LoginRow, PgRepository};
use crate::server::request_handler::login::{PasswordCheck, verify_password};

#[async_trait]
impl LoginRepository for PgRepository {
    async fn find_login(&self, username: String) -> Result<Option<LoginRow>, Error> {
        sqlx::query("SELECT account_id, user_pass, group_id, state, unban_time FROM login WHERE userid = $1")
            .bind(username)
            .fetch_optional(&self.pool)
            .await
            .map(|row| {
                row.map(|row| LoginRow {
                    account_id: row.get::<i32, _>("account_id") as u32,
                    user_pass: row.get("user_pass"),
                    group_id: row.get("group_id"),
                    state: row.get("state"),
                    unban_time: row.get("unban_time"),
                })
            })
    }

    async fn update_password_hash(&self, account_id: u32, hash: String) -> Result<(), Error> {
        sqlx::query("UPDATE login SET user_pass = $1 WHERE account_id = $2")
            .bind(hash)
            .bind(account_id as i32)
            .execute(&self.pool)
            .await
            .map(|_| ())
    }

    async fn verify_password(&self, account_id: u32, password: String) -> Result<bool, Error> {
        sqlx::query("SELECT user_pass FROM login WHERE account_id = $1")
            .bind(account_id as i32)
            .fetch_optional(&self.pool)
            .await
            .map(|row| row.is_some_and(|row| verify_password(&row.get::<String, _>("user_pass"), &password) != PasswordCheck::Bad))
    }
}
