#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose;
    use packets::packets::{Packet, PacketZcUseItemAck};

    use crate::server::model::events::game_event::{CharacterAddItems, CharacterUseItem};
    use crate::server::model::events::persistence_event::{DeleteItems, PersistenceEvent};
    use crate::server::model::session::Session;
    use crate::server::request_handler::action::npc::send_to_script;
    use crate::server::script::PlayerScriptHandler;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::item_service::decode_item_script;
    use crate::server::state::character::Character;
    use crate::tests::common::before_all;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::db_job_helper::add_items_now;
    use crate::tests::common::item_helper::create_inventory_item;
    use crate::tests::common::mocked_repository::{FIRST_MOCKED_INVENTORY_ROW_ID, MockedRepository};
    use crate::tests::common::server_helper::{TestServer, create_test_server};

    const ACCOUNT_ID: u32 = 2_000_157;
    const CHAR_ID: u32 = 150_157;
    const RED_POTION: i32 = 501;
    const CITRON: i32 = 12101;

    fn server_with_character() -> (TestServer, Character) {
        let server = create_test_server(MockedRepository::default());
        PlayerScriptHandler::init(GlobalConfigService::instance(), server.server.clone());
        server.add_session(Session::create_empty(ACCOUNT_ID, 0, 0, 0).recreate_with_character(CHAR_ID));
        let mut character = create_character();
        character.char_id = CHAR_ID;
        character.account_id = ACCOUNT_ID;
        (server, character)
    }

    fn pick_up(server: &TestServer, character: &mut Character, item_name: &str, amount: i16) {
        let mut item = create_inventory_item(item_name, amount);
        item.id = 0;
        item.unique_id = 0;
        let add_items = CharacterAddItems {
            char_id: CHAR_ID,
            should_perform_check: false,
            buy_cost: None,
            items: vec![item],
        };
        add_items_now(
            &server.server.inventory_service(),
            server.server.runtime(),
            add_items,
            character,
        )
        .unwrap();
    }

    fn inventory_index(character: &Character, item_id: i32) -> usize {
        character
            .inventory
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|item| item.item_id == item_id))
            .unwrap()
    }

    fn use_item(server: &TestServer, character: &mut Character, index: usize) {
        server.server.item_service().use_item(
            &server.server,
            server.server.runtime(),
            CharacterUseItem {
                char_id: CHAR_ID,
                target_char_id: CHAR_ID,
                index,
            },
            character,
        );
    }

    fn delete_event(item_inventory_id: i32, consumed: i16) -> PersistenceEvent {
        PersistenceEvent::DeleteItemsFromInventory(DeleteItems {
            char_id: CHAR_ID as i32,
            item_inventory_id,
            consumed,
        })
    }

    #[test]
    fn use_item_added_this_session_sends_db_id() {
        // Given
        let (server, mut character) = server_with_character();
        pick_up(&server, &mut character, "Red_Potion", 2);
        let index = inventory_index(&character, RED_POTION);
        let db_id = character.get_item_from_inventory(index).unwrap().id;
        assert!(db_id >= FIRST_MOCKED_INVENTORY_ROW_ID);
        // When
        use_item(&server, &mut character, index);
        use_item(&server, &mut character, index);
        // Then
        server.test_context.wait_for_persistence_event(&delete_event(db_id, 1));
        server.test_context.wait_for_persistence_event(&delete_event(db_id, 1));
        let acks = server.test_context.get_sent_packet(vec![PacketZcUseItemAck::PACKET_ID]);
        assert_eq!(acks.len(), 2);
        for ack in acks {
            assert!(ack.as_any().downcast_ref::<PacketZcUseItemAck>().unwrap().result);
        }
    }

    #[test]
    fn use_item_keeps_npc_dialog_channel() {
        // Given
        let (server, mut character) = server_with_character();
        let session = server.session(ACCOUNT_ID).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
        assert!(session.try_begin_script(tx));
        pick_up(&server, &mut character, "Red_Potion", 1);
        let index = inventory_index(&character, RED_POTION);
        // When
        use_item(&server, &mut character, index);
        // Then
        assert!(send_to_script(&session, vec![7]), "using an item closed the open NPC dialog");
        assert_eq!(rx.try_recv().unwrap(), vec![7]);
    }

    #[test]
    fn use_item_without_script_does_not_touch_repository() {
        // Given
        let (server, mut character) = server_with_character();
        pick_up(&server, &mut character, "Citron", 3);
        let index = inventory_index(&character, CITRON);
        // When
        for _ in 0..3 {
            use_item(&server, &mut character, index);
        }
        // Then
        assert_eq!(character.get_item_from_inventory(index).unwrap().amount, 3);
        assert!(server.test_context.received_persistence_events().lock().unwrap().is_empty());
        assert!(server.test_context.get_sent_packet(vec![PacketZcUseItemAck::PACKET_ID]).is_empty());
    }

    #[test]
    fn decode_item_script_rejects_corrupted_compilation() {
        // Given
        before_all();
        let red_potion_compilation = GlobalConfigService::instance()
            .get_item_safe(RED_POTION)
            .unwrap()
            .script_compilation
            .clone()
            .unwrap();
        // When / Then
        assert!(decode_item_script("!!!").is_none());
        assert!(decode_item_script(&general_purpose::STANDARD.encode([1u8, 2, 3])).is_none());
        assert!(decode_item_script(&red_potion_compilation).is_some());
    }
}
