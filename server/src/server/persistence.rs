use std::sync::Arc;
use std::sync::mpsc::Receiver;

use tokio::runtime::Runtime;

use crate::repository::InventoryRepository;
use crate::server::Server;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::inventory_tx::{InventoryTx, InventoryTxDone, InventoryTxOutcome};
use crate::server::model::events::persistence_event::CharacterSaveSnapshot;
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
            &|event| server_ref.add_to_next_tick(event),
        );
    }
}

pub(crate) fn run_persistence_loop(
    runtime: &Runtime,
    persistence_event_receiver: &Receiver<PersistenceEvent>,
    repository: &dyn Repository,
    completions: &dyn Fn(GameEvent),
) {
    while let Ok(event) = persistence_event_receiver.recv() {
        let shutdown = matches!(event, PersistenceEvent::Shutdown);
        runtime.block_on(handle_persistence_event(repository, completions, event));
        if shutdown {
            break;
        }
    }
}

async fn handle_persistence_event(repository: &dyn Repository, completions: &dyn Fn(GameEvent), event: PersistenceEvent) {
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
                .unwrap_or_else(|e| error!("Failed to save position of character {}: {e}", save_character_position.char_id));
        }
        PersistenceEvent::UpdateCharacterStatusU32(status_update) => {
            repository
                .character_update_status(status_update.char_id, status_update.db_column, status_update.value)
                .await
                .unwrap_or_else(|e| error!("Failed to update status of character {}: {e}", status_update.char_id));
        }
        PersistenceEvent::DeleteItemsFromInventory(delete_items) => {
            if let Err(e) = repository.character_inventory_delete(delete_items).await {
                error!("Failed to delete inventory items: {e}");
            }
        }
        PersistenceEvent::InventoryTx(tx) => {
            let result = execute_inventory_tx(repository, &tx).await.map_err(|e| e.to_string());
            if let Err(error) = &result {
                error!("Inventory transaction of character {} failed: {error}", tx.char_id());
            }
            completions(GameEvent::InventoryTxDone(InventoryTxDone { tx, result }));
        }
        PersistenceEvent::UpdateEquippedItems(items) => {
            if let Err(e) = repository.character_inventory_wearable_item_update(items).await {
                error!("Failed to update equipped items: {e}");
            }
        }
        PersistenceEvent::ResetSkills(reset_skills) => {
            repository
                .character_reset_skills(reset_skills.char_id, reset_skills.skills)
                .await
                .unwrap_or_else(|e| error!("Failed to reset skills of character {}: {e}", reset_skills.char_id));
        }
        PersistenceEvent::IncreaseSkillLevel(increase_skill_level) => {
            repository
                .character_allocate_skill_point(
                    increase_skill_level.char_id,
                    increase_skill_level.skill.id() as i32,
                    increase_skill_level.increment,
                )
                .await
                .unwrap_or_else(|e| {
                    error!(
                        "Failed to increase skill level of character {}: {e}",
                        increase_skill_level.char_id
                    )
                });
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
        PersistenceEvent::SaveCharacters(snapshots) => save_character_snapshots(repository, snapshots).await,
        PersistenceEvent::Flush(flush) => flush.acknowledge(),
        PersistenceEvent::Shutdown => {}
    }
}

pub(crate) async fn execute_inventory_tx(
    repository: &(dyn InventoryRepository + Sync),
    tx: &InventoryTx,
) -> Result<InventoryTxOutcome, sqlx::Error> {
    match tx {
        InventoryTx::Add {
            char_id,
            items,
            zeny_after,
            ..
        } => {
            let updates = InventoryTx::inventory_item_updates(items, *char_id);
            let rows = repository
                .character_inventory_update_add(&updates, zeny_after.map(|zeny| (zeny, *char_id as i32)))
                .await?;
            Ok(InventoryTxOutcome::Added(rows))
        }
        InventoryTx::Remove {
            char_id,
            removals,
            zeny_after,
            ..
        } => {
            repository
                .character_inventory_update_remove(removals, zeny_after.map(|zeny| (zeny, *char_id as i32)))
                .await?;
            Ok(InventoryTxOutcome::Removed)
        }
        InventoryTx::SlotCard {
            char_id, card, equipment, ..
        } => {
            let slot_index = repository.character_slot_card(*char_id as i32, card, equipment).await?;
            Ok(InventoryTxOutcome::CardSlotted { slot_index })
        }
    }
}

async fn save_character_snapshots(repository: &dyn Repository, snapshots: Vec<CharacterSaveSnapshot>) {
    if let Err(e) = repository
        .characters_update(
            snapshots.iter().map(|s| &s.status).collect(),
            snapshots.iter().map(|s| s.status_snapshot.clone()).collect(),
            snapshots.iter().map(|s| s.char_id as i32).collect(),
            snapshots.iter().map(|s| s.x).collect(),
            snapshots.iter().map(|s| s.y).collect(),
            snapshots.iter().map(|s| s.map_name.clone()).collect(),
        )
        .await
    {
        error!("Failed to save {} characters: {e}", snapshots.len());
    }
    for snapshot in &snapshots {
        repository
            .character_save_temporary_bonus(snapshot.char_id, snapshot.account_id, &snapshot.temporary_bonuses)
            .await
            .unwrap_or_else(|e| error!("Failed to save temporary bonuses of character {}: {e}", snapshot.char_id));
        repository
            .save_hotkeys(snapshot.char_id, &snapshot.hotkeys)
            .await
            .unwrap_or_else(|e| error!("Failed to save hotkeys of character {}: {e}", snapshot.char_id));
    }
}
