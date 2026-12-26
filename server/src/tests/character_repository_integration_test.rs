#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::repository::model::char_model::CharInsertModel;
    use crate::server::model::events::persistence_event::{SavePositionUpdate, StatusUpdate};
    use crate::tests::common::db_job_helper::set_zeny_now;
    use crate::tests::common::integration_test::{before_all, character_from_model, on_server_runtime, server};
    use crate::util::tick::get_tick;

    #[tokio::test]
    async fn characters_update_saves_base_exp() {
        // Given
        before_all().await;
        // When
        let saved = on_server_runtime(move |runtime| {
            runtime.block_on(async {
                let server = server();
                let repository = &server.repository;
                let _ = repository.character_insert(&test_char(SAVE_EXP_CHAR_NUM, SAVE_EXP_CHAR_NAME)).await;
                let char_model = repository
                    .character_fetch(TEST_ACCOUNT_ID as u32, SAVE_EXP_CHAR_NUM as u8)
                    .await
                    .unwrap();
                let char_id = char_model.char_id as u32;
                let skills = repository.character_skills(char_id).await.unwrap();
                let mut character = character_from_model(&server, &char_model, skills);
                character.status.base_exp = 4321;
                character.status.job_exp = 17;
                let save = server.character_service().build_characters_save(&[&character], get_tick());
                server.character_service().write_characters_save(save).await.unwrap();
                let saved = repository.character_with_id_fetch(char_id).await.unwrap();
                repository.character_delete(char_id).await.unwrap();
                saved
            })
        });
        // Then
        assert_eq!((saved.base_exp, saved.job_exp), (4321, 17));
    }

    const TEST_ACCOUNT_ID: i32 = 2_000_000;
    const SAVE_EXP_CHAR_NUM: i16 = 8;
    const SAVE_EXP_CHAR_NAME: &str = "SaveExp";
    const BATCH_CHAR_NUM: i16 = 9;
    const BATCH_CHAR_NAME: &str = "BatchUpdate";

    fn test_char(char_num: i16, name: &str) -> CharInsertModel {
        CharInsertModel {
            account_id: TEST_ACCOUNT_ID,
            char_num,
            name: name.to_string(),
            class: 0,
            base_level: 1,
            job_level: 1,
            zeny: 0,
            status_point: 0,
            skill_point: 0,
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
        before_all().await;
        let (saved, rejected_is_err) = on_server_runtime(move |runtime| {
            runtime.block_on(async {
                let repository = &server().repository;
                let _ = repository.character_insert(&test_char(BATCH_CHAR_NUM, BATCH_CHAR_NAME)).await;
                let char_id = repository
                    .character_fetch(TEST_ACCOUNT_ID as u32, BATCH_CHAR_NUM as u8)
                    .await
                    .unwrap()
                    .char_id as u32;
                let position = |x: u16| SavePositionUpdate {
                    char_id,
                    account_id: TEST_ACCOUNT_ID as u32,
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
                let saved = repository.character_with_id_fetch(char_id).await.unwrap();
                repository.character_delete(char_id).await.unwrap();
                (saved, rejected.is_err())
            })
        });
        // Then
        assert!(rejected_is_err);
        assert_eq!(
            (saved.last_map.as_str(), saved.last_x, saved.last_y, saved.zeny),
            ("prt_fild08", 12, 34, 777)
        );
    }

    const SCRIPT_ZENY_CHAR_NUM: i16 = 10;

    #[tokio::test]
    async fn script_zeny_writes_delta() {
        // Given DB and memory zeny 1000
        before_all().await;
        let (db_zeny, memory_zeny) = on_server_runtime(move |runtime| {
            let server = server();
            let repository = &server.repository;
            let _ = runtime.block_on(repository.character_insert(&CharInsertModel {
                zeny: 1000,
                ..test_char(SCRIPT_ZENY_CHAR_NUM, "ScriptZeny")
            }));
            let char_model = runtime
                .block_on(repository.character_fetch(TEST_ACCOUNT_ID as u32, SCRIPT_ZENY_CHAR_NUM as u8))
                .unwrap();
            let char_id = char_model.char_id as u32;
            let skills = runtime.block_on(repository.character_skills(char_id)).unwrap();
            let mut character = character_from_model(&server, &char_model, skills);
            // When a script assigns 980
            set_zeny_now(&server.character_service(), runtime, &mut character, 980);
            let saved = runtime.block_on(repository.character_with_id_fetch(char_id)).unwrap();
            runtime.block_on(repository.character_delete(char_id)).unwrap();
            (saved.zeny, character.get_zeny())
        });
        // Then
        assert_eq!((db_zeny, memory_zeny), (980, 980));
    }

    const LEVELS_CHAR_NUM: i16 = 11;

    #[tokio::test]
    async fn character_insert_persists_levels_and_points() {
        // Given
        before_all().await;
        let saved = on_server_runtime(move |runtime| {
            runtime.block_on(async {
                let repository = &server().repository;
                // When
                let _ = repository
                    .character_insert(&CharInsertModel {
                        base_level: 50,
                        job_level: 7,
                        status_point: 420,
                        skill_point: 6,
                        ..test_char(LEVELS_CHAR_NUM, "LevelsChar")
                    })
                    .await;
                let saved = repository
                    .character_fetch(TEST_ACCOUNT_ID as u32, LEVELS_CHAR_NUM as u8)
                    .await
                    .unwrap();
                repository.character_delete(saved.char_id as u32).await.unwrap();
                saved
            })
        });
        // Then
        assert_eq!(
            (saved.base_level, saved.job_level, saved.status_point, saved.skill_point),
            (50, 7, 420, 6)
        );
    }
}
