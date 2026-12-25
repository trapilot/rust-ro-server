#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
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
}
