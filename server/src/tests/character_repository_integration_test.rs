#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::model::char_model::CharInsertModel;
    use crate::server::model::events::persistence_event::{SavePositionUpdate, StatusUpdate};
    use crate::tests::common::integration_test::{before_all, character_join_game};
    use crate::util::tick::get_tick;

    #[tokio::test]
    async fn characters_update_saves_base_exp() {
        // Given
        let server = before_all().await;
        let char_id = character_join_game().await;
        // When
        server
            .on_game_thread(move |server, state| {
                let character = state.characters_mut().get_mut(&char_id).unwrap();
                character.status.base_exp = 4321;
                character.status.job_exp = 17;
                server
                    .runtime()
                    .block_on(server.character_service().save_characters_state(vec![&*character], get_tick()));
            })
            .expect("game thread did not run the save");
        // Then
        let saved = server.repository.character_with_id_fetch(char_id).await.unwrap();
        assert_eq!((saved.base_exp, saved.job_exp), (4321, 17));
    }

    const BATCH_ACCOUNT_ID: i32 = 2_000_000;
    const BATCH_CHAR_NAME: &str = "BatchUpdate";

    fn batch_char() -> CharInsertModel {
        CharInsertModel {
            account_id: BATCH_ACCOUNT_ID,
            char_num: 9,
            name: BATCH_CHAR_NAME.to_string(),
            class: 0,
            zeny: 0,
            status_point: 0,
            str: 1,
            agi: 1,
            vit: 1,
            int: 1,
            dex: 1,
            luk: 1,
            max_hp: 40,
            hp: 40,
            max_sp: 11,
            sp: 11,
            hair: 1,
            hair_color: 0,
            last_map: "prontera".to_string(),
            last_x: 1,
            last_y: 2,
            save_map: "prontera".to_string(),
            save_x: 1,
            save_y: 2,
            sex: "M".to_string(),
            inventory_slots: 100,
        }
    }

    #[tokio::test]
    async fn characters_apply_updates_commits_all_or_nothing() {
        // Given
        let server = before_all().await;
        let repository = &server.repository;
        let _ = repository.character_insert(&batch_char()).await;
        let char_id = repository.character_fetch(BATCH_ACCOUNT_ID as u32, 9).await.unwrap().char_id as u32;
        let position = |x: u16| SavePositionUpdate {
            char_id,
            account_id: BATCH_ACCOUNT_ID as u32,
            map_name: "prt_fild08.gat".to_string(),
            x,
            y: 34,
        };
        let status = |column: &str, value: u32| StatusUpdate {
            char_id,
            db_column: column.to_string(),
            value,
        };
        // When
        repository
            .characters_apply_updates(&[position(12)], &[status("zeny", 777)])
            .await
            .unwrap();
        let rejected = repository
            .characters_apply_updates(&[position(99)], &[status("no_such_column", 1)])
            .await;
        // Then
        let saved = repository.character_with_id_fetch(char_id).await.unwrap();
        assert!(rejected.is_err());
        assert_eq!(
            (saved.last_map.as_str(), saved.last_x, saved.last_y, saved.zeny),
            ("prt_fild08", 12, 34, 777)
        );
        repository.character_delete(char_id).await.unwrap();
    }
}
