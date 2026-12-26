use async_trait::async_trait;
use sqlx::{Error, Row};

use crate::repository::{CameraViewRepository, PgRepository};
use crate::server::model::camera_view::CameraView;

#[async_trait]
impl CameraViewRepository for PgRepository {
    async fn load_camera_view(&self, char_id: u32) -> Result<Option<CameraView>, Error> {
        let row = sqlx::query(
            r#"
            SELECT outdoor_yaw, outdoor_pitch, outdoor_distance, indoor_yaw, indoor_pitch, indoor_distance
            FROM char_camera
            WHERE char_id = $1
            "#,
        )
        .bind(char_id as i32)
        .fetch_optional(self.pool())
        .await?;

        Ok(row.map(|row| CameraView {
            outdoor_yaw: row.get("outdoor_yaw"),
            outdoor_pitch: row.get("outdoor_pitch"),
            outdoor_distance: row.get("outdoor_distance"),
            indoor_yaw: row.get("indoor_yaw"),
            indoor_pitch: row.get("indoor_pitch"),
            indoor_distance: row.get("indoor_distance"),
        }))
    }

    async fn save_camera_view(&self, char_id: u32, view: &CameraView) -> Result<(), Error> {
        sqlx::query(
            r#"
            INSERT INTO char_camera (char_id, outdoor_yaw, outdoor_pitch, outdoor_distance, indoor_yaw, indoor_pitch, indoor_distance)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (char_id) DO UPDATE SET
                outdoor_yaw = EXCLUDED.outdoor_yaw,
                outdoor_pitch = EXCLUDED.outdoor_pitch,
                outdoor_distance = EXCLUDED.outdoor_distance,
                indoor_yaw = EXCLUDED.indoor_yaw,
                indoor_pitch = EXCLUDED.indoor_pitch,
                indoor_distance = EXCLUDED.indoor_distance,
                updated_at = now()
            "#,
        )
        .bind(char_id as i32)
        .bind(view.outdoor_yaw)
        .bind(view.outdoor_pitch)
        .bind(view.outdoor_distance)
        .bind(view.indoor_yaw)
        .bind(view.indoor_pitch)
        .bind(view.indoor_distance)
        .execute(self.pool())
        .await?;

        Ok(())
    }
}
