#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::server::model::camera_view::CameraView;
    use crate::tests::common::integration_test::{before_all, on_server_runtime, server};

    const CHAR_ID: u32 = 910_001;

    fn view(seed: i32) -> CameraView {
        CameraView {
            outdoor_yaw: -18000 + seed,
            outdoor_pitch: 3500 + seed,
            outdoor_distance: 34567 + seed,
            indoor_yaw: 9000 + seed,
            indoor_pitch: -2750 + seed,
            indoor_distance: 1500 + seed,
        }
    }

    #[tokio::test]
    async fn camera_view_repository_save_upsert_load_and_delete() {
        before_all().await;
        on_server_runtime(|runtime| {
            runtime.block_on(async {
                // Given
                let repository = server().repository.clone();
                repository.character_delete(CHAR_ID).await.unwrap();
                assert_eq!(repository.load_camera_view(CHAR_ID).await.unwrap(), None);
                // When
                repository.save_camera_view(CHAR_ID, &view(0)).await.unwrap();
                // Then
                assert_eq!(repository.load_camera_view(CHAR_ID).await.unwrap(), Some(view(0)));
                // When
                repository.save_camera_view(CHAR_ID, &view(7)).await.unwrap();
                // Then
                assert_eq!(repository.load_camera_view(CHAR_ID).await.unwrap(), Some(view(7)));
                // When
                repository.character_delete(CHAR_ID).await.unwrap();
                // Then
                assert_eq!(repository.load_camera_view(CHAR_ID).await.unwrap(), None);
            })
        });
    }
}
