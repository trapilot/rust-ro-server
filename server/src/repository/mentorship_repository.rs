use async_trait::async_trait;
use sqlx::Error;

use crate::repository::{MentorshipRepository, PgRepository};
use crate::server::model::mentorship::{DailyUsage, Mentorship};

#[async_trait]
impl MentorshipRepository for PgRepository {
    async fn load_mentorships(&self) -> Result<Vec<(u32, Mentorship)>, Error> {
        let rows = sqlx::query_as::<_, (i32, i32, String, String)>(
            r#"
            SELECT m.disciple_id, m.mentor_id, mentor.name, disciple.name
            FROM mentorship m
            JOIN "char" mentor ON mentor.char_id = m.mentor_id
            JOIN "char" disciple ON disciple.char_id = m.disciple_id
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(disciple_id, mentor_id, mentor_name, disciple_name)| {
                let relation = Mentorship {
                    mentor_id: mentor_id as u32,
                    mentor_name,
                    disciple_name,
                };
                (disciple_id as u32, relation)
            })
            .collect())
    }

    async fn load_mentorship_usages(&self) -> Result<Vec<(u32, DailyUsage)>, Error> {
        let rows = sqlx::query_as::<_, (i32, i32, i32)>("SELECT char_id, day, used_ticks FROM mentorship_usage")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(char_id, day, ticks)| (char_id as u32, DailyUsage { day, ticks: ticks as u32 }))
            .collect())
    }

    async fn save_mentorship(&self, disciple_id: u32, mentor_id: u32) -> Result<(), Error> {
        sqlx::query(
            r#"
            INSERT INTO mentorship (disciple_id, mentor_id) VALUES ($1, $2)
            ON CONFLICT (disciple_id) DO UPDATE SET mentor_id = EXCLUDED.mentor_id, created_at = now()
            "#,
        )
        .bind(disciple_id as i32)
        .bind(mentor_id as i32)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete_mentorship(&self, disciple_id: u32) -> Result<(), Error> {
        sqlx::query("DELETE FROM mentorship WHERE disciple_id = $1")
            .bind(disciple_id as i32)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn save_mentorship_usage(&self, char_id: u32, day: i32, used_ticks: u32) -> Result<(), Error> {
        sqlx::query(
            r#"
            INSERT INTO mentorship_usage (char_id, day, used_ticks) VALUES ($1, $2, $3)
            ON CONFLICT (char_id) DO UPDATE SET day = EXCLUDED.day, used_ticks = EXCLUDED.used_ticks
            "#,
        )
        .bind(char_id as i32)
        .bind(day)
        .bind(used_ticks as i32)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
