use std::sync::Arc;
use std::sync::mpsc::Receiver;

use tokio::runtime::Runtime;

use crate::server::Server;
use crate::{Map, PersistenceEvent, Repository};

impl Server {
    pub(crate) fn persistence_thread(
        server_ref: Arc<Server>,
        persistence_event_receiver: Receiver<PersistenceEvent>,
        repository: Arc<dyn Repository>,
    ) {
        run_persistence_loop(
            server_ref.runtime.as_ref(),
            &persistence_event_receiver,
            repository.as_ref(),
            || server_ref.is_alive(),
        );
    }
}

pub(crate) fn run_persistence_loop(
    runtime: &Runtime,
    persistence_event_receiver: &Receiver<PersistenceEvent>,
    repository: &dyn Repository,
    is_alive: impl Fn() -> bool,
) {
    while let Ok(event) = persistence_event_receiver.recv() {
        runtime.block_on(handle_persistence_event(repository, event));
        if !is_alive() {
            break;
        }
    }
}

async fn handle_persistence_event(repository: &dyn Repository, event: PersistenceEvent) {
    match event {
        PersistenceEvent::SaveCharacterPosition(save_character_position) => {
            repository
                .character_save_position(
                    save_character_position.char_id,
                    Map::name_without_ext(&save_character_position.map_name),
                    save_character_position.x,
                    save_character_position.y,
                )
                .await
                .unwrap();
        }
        PersistenceEvent::UpdateCharacterStatusU32(status_update) => {
            repository
                .character_update_status(status_update.char_id, status_update.db_column, status_update.value)
                .await
                .unwrap();
        }
        PersistenceEvent::DeleteItemsFromInventory(delete_items) => {
            repository.character_inventory_delete(delete_items).await.unwrap();
        }
        PersistenceEvent::UpdateEquippedItems(items) => {
            repository.character_inventory_wearable_item_update(items).await.unwrap();
        }
        PersistenceEvent::ResetSkills(reset_skills) => {
            repository
                .character_reset_skills(reset_skills.char_id, reset_skills.skills)
                .await
                .unwrap();
        }
        PersistenceEvent::IncreaseSkillLevel(increase_skill_level) => {
            repository
                .character_allocate_skill_point(
                    increase_skill_level.char_id,
                    increase_skill_level.skill.id() as i32,
                    increase_skill_level.increment,
                )
                .await
                .unwrap();
        }
        PersistenceEvent::SaveMentorship(relation) => {
            repository
                .save_mentorship(relation.disciple_id, relation.mentor_id)
                .await
                .unwrap_or_else(|e| error!("Failed to save mentorship {relation:?}: {e}"));
        }
        PersistenceEvent::DeleteMentorship(disciple_id) => {
            repository
                .delete_mentorship(disciple_id)
                .await
                .unwrap_or_else(|e| error!("Failed to delete mentorship of {disciple_id}: {e}"));
        }
        PersistenceEvent::SaveMentorshipUsage(usage) => {
            repository
                .save_mentorship_usage(usage.char_id, usage.day, usage.used_ticks)
                .await
                .unwrap_or_else(|e| error!("Failed to save mentorship usage {usage:?}: {e}"));
        }
        PersistenceEvent::SaveCharacters(_) => todo!(),
        PersistenceEvent::Flush(_) => todo!(),
        PersistenceEvent::Shutdown => {}
    }
}
