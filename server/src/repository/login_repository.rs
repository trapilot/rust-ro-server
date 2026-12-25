use async_trait::async_trait;
use sqlx::{Error, Row};

use crate::repository::{LoginRepository, PgRepository};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct LoginAccount {
    pub account_id: u32,
    pub group_id: i16,
}

pub(crate) fn hash_password(_password: &str) -> String {
    todo!()
}

pub(crate) fn password_matches(_stored: &str, _candidate: &str) -> bool {
    todo!()
}

#[async_trait]
impl LoginRepository for PgRepository {
    async fn login(&self, username: String, password: String) -> Result<LoginAccount, Error> {
        sqlx::query("SELECT account_id, group_id FROM login WHERE userid = $1 AND user_pass = $2") // TODO add bcrypt on user_pass column, but not supported by hercules
            .bind(username)
            .bind(password)
            .fetch_one(&self.pool)
            .await
            .map(|row| LoginAccount {
                account_id: row.get::<i32, _>("account_id") as u32,
                group_id: row.get::<i16, _>("group_id"),
            })
    }
}
