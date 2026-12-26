use std::sync::LazyLock;

use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use async_trait::async_trait;
use sqlx::{Error, Row};

use crate::repository::{LoginRepository, PgRepository};

const ARGON2_PREFIX: &str = "$argon2";

static UNKNOWN_USER_HASH: LazyLock<String> = LazyLock::new(|| hash_password("unknown-user-timing-padding"));

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct LoginAccount {
    pub account_id: u32,
    pub group_id: i16,
}

pub(crate) fn hash_password(password: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2 default parameters accept any short password")
        .to_string()
}

pub(crate) fn password_matches(stored: &str, candidate: &str) -> bool {
    if candidate.is_empty() {
        return false;
    }
    if stored.starts_with(ARGON2_PREFIX) {
        return match PasswordHash::new(stored) {
            Ok(parsed) => Argon2::default().verify_password(candidate.as_bytes(), &parsed).is_ok(),
            Err(error) => {
                error!("Corrupt password hash in login table: {error}");
                false
            }
        };
    }
    constant_time_eq(stored.as_bytes(), candidate.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut diff = left.len() ^ right.len();
    for i in 0..left.len().max(right.len()) {
        diff |= usize::from(left.get(i).copied().unwrap_or(0) ^ right.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

#[async_trait]
impl LoginRepository for PgRepository {
    async fn login(&self, username: String, password: String) -> Result<LoginAccount, Error> {
        if password.is_empty() {
            return Err(Error::RowNotFound);
        }
        let row = sqlx::query("SELECT account_id, group_id, user_pass FROM login WHERE userid = $1")
            .bind(&username)
            .fetch_optional(self.pool())
            .await?;
        let Some(row) = row else {
            password_matches(&UNKNOWN_USER_HASH, &password);
            return Err(Error::RowNotFound);
        };
        let account = LoginAccount {
            account_id: row.get::<i32, _>("account_id") as u32,
            group_id: row.get::<i16, _>("group_id"),
        };
        let stored = row.get::<String, _>("user_pass");
        if !password_matches(&stored, &password) {
            return Err(Error::RowNotFound);
        }
        if !stored.starts_with(ARGON2_PREFIX) {
            let rehash = sqlx::query("UPDATE login SET user_pass = $1 WHERE account_id = $2 AND user_pass = $3")
                .bind(hash_password(&password))
                .bind(account.account_id as i32)
                .bind(&stored)
                .execute(self.pool())
                .await;
            if let Err(error) = rehash {
                warn!("Could not store hashed password for account {}: {error}", account.account_id);
            }
        }
        Ok(account)
    }
}
