use std::sync::Arc;

use packets::packets::{
    PacketBiPing, PacketCaLogin, PacketChDeleteChar, PacketChDeleteCharCancel, PacketChDeleteCharReserved, PacketChEnter, PacketChMakeChar,
    PacketChMakeCharNoStats, PacketChMakeCharWithClass, PacketChSelectAccessibleMapName, PacketChSelectChar, PacketCzAckSelectDealType,
    PacketCzBlockingPlayCancel, PacketCzChooseMenu, PacketCzContactNpc, PacketCzEnter, PacketCzInputEditDlg, PacketCzInputEditDlgStr,
    PacketCzItemPickup, PacketCzItemThrow, PacketCzJxMount, PacketCzJxPkMode, PacketCzMentorship, PacketCzMentorshipReply,
    PacketCzNotifyActorInit, PacketCzPcPurchaseItemList, PacketCzPcSellItemList, PacketCzPlayerChat, PacketCzPosture,
    PacketCzReqDisconnect, PacketCzReqItemComposition, PacketCzReqItemCompositionList, PacketCzReqName, PacketCzReqNextScript,
    PacketCzReqTakeoffEquip, PacketCzReqWearEquip, PacketCzRequestAct, PacketCzRequestMove, PacketCzRequestTime, PacketCzRestart,
    PacketCzShortcutKeyChange, PacketCzStatusChange, PacketCzUpgradeSkillLevel, PacketCzUseItem, PacketCzUseSkill, PacketUnknown,
    PacketZcNotifyTime,
};

use crate::packets::packets::Packet;
use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::request_handler::action::action::{handle_action, handle_pickup_item};
use crate::server::request_handler::action::character::{handle_player_skill_allocation, handle_player_status_change};
use crate::server::request_handler::action::hotkey::handle_shortcut_change;
use crate::server::request_handler::action::item::{
    handle_player_card_composition_list, handle_player_drop_item, handle_player_equip_item, handle_player_slot_card,
    handle_player_takeoff_equip_item, handle_player_use_item,
};
use crate::server::request_handler::action::npc::{
    handle_contact_npc, handle_player_choose_menu, handle_player_input_number, handle_player_input_string, handle_player_next,
    handle_player_purchase_items, handle_player_select_deal_type, handle_player_sell_items,
};
use crate::server::request_handler::action::skill::handle_use_skill;
use crate::server::request_handler::char::{
    handle_blocking_play_cancel, handle_char_enter, handle_delete_char, handle_delete_char_cancel, handle_delete_reserved_char,
    handle_disconnect, handle_enter_game, handle_make_char, handle_restart, handle_select_accessible_map, handle_select_char,
};
use crate::server::request_handler::chat::handle_chat;
use crate::server::request_handler::login::handle_login;
use crate::server::request_handler::map::{handle_char_loaded_client_side, handle_map_item_name};
use crate::server::request_handler::mentorship::{handle_mentorship, handle_mentorship_reply};
use crate::server::request_handler::movement::{handle_char_move, handle_jx_mount, handle_jx_pk_mode, handle_posture};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::util::tick::{get_tick, get_tick_client};

pub mod action;
pub mod atcommand;
/**
 * This module implement client requests handler.
 */
pub mod char;
pub mod chat;
pub mod login;
pub mod map;
pub mod mentorship;
pub mod movement;

pub fn handle(server: Arc<Server>, mut context: Request) {
    if context.packet().as_any().downcast_ref::<PacketUnknown>().is_some() {
        error!(
            "Unknown packet {} of length {}: {:02X?}",
            context.packet().id(GlobalConfigService::instance().packetver()),
            context.packet().raw().len(),
            context.packet().raw()
        );
        return;
    }
    // Login
    if context.packet().as_any().downcast_ref::<PacketCaLogin>().is_some() {
        debug!("PacketCaLogin");
        return handle_login(server, context);
    }
    // Char selection
    if context.packet().as_any().downcast_ref::<PacketChEnter>().is_some() {
        debug!("PacketChEnter");
        return handle_char_enter(server.as_ref(), context);
    }

    // Enter game
    if context.packet().as_any().downcast_ref::<PacketCzEnter>().is_some() {
        debug!("PacketCzEnter");
        // A char session exist, but not yet map session
        return handle_enter_game(server.as_ref(), context);
    }
    /*
     *  Having a session is required for any packets below
     */
    let session_id = server.ensure_session_exists(context.connection_id(), &context.socket());
    if session_id.is_none() {
        return;
    }
    let session = server.state().get_session(session_id.unwrap());
    if let Some(session_record) = server.get_recording_session(session_id.unwrap()) {
        session_record.record(
            get_tick(),
            context.packet().id(server.configuration.packetver()).to_owned(),
            context.packet().name().to_owned(),
            context.packet(),
        );
    }
    context.set_session(session);
    // Char creation: starting map chosen by the client
    if context
        .packet()
        .as_any()
        .downcast_ref::<PacketChSelectAccessibleMapName>()
        .is_some()
    {
        debug!("PacketChSelectAccessibleMapName");
        return handle_select_accessible_map(server.as_ref(), context);
    }
    // Char creation
    if context.packet().as_any().downcast_ref::<PacketChMakeChar>().is_some() {
        debug!("PacketChMakeChar");
        return handle_make_char(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketChMakeCharNoStats>().is_some() {
        debug!("PacketChMakeCharNoStats");
        return handle_make_char(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketChMakeCharWithClass>().is_some() {
        debug!("PacketChMakeCharWithClass");
        return handle_make_char(server.as_ref(), context);
    }
    // Delete char reservation
    if context.packet().as_any().downcast_ref::<PacketChDeleteCharReserved>().is_some() {
        debug!("PacketChDeleteCharReserved");
        return handle_delete_reserved_char(server.as_ref(), context);
    }
    // Delete char confirmation with the account password
    if context.packet().as_any().downcast_ref::<PacketChDeleteChar>().is_some() {
        debug!("PacketChDeleteChar");
        return handle_delete_char(server.as_ref(), context);
    }
    // Cancel a pending char deletion
    if context.packet().as_any().downcast_ref::<PacketChDeleteCharCancel>().is_some() {
        debug!("PacketChDeleteCharCancel");
        return handle_delete_char_cancel(server.as_ref(), context);
    }
    // Select char
    if context.packet().as_any().downcast_ref::<PacketChSelectChar>().is_some() {
        debug!("PacketChSelectChar");
        return handle_select_char(server.as_ref(), context);
    }
    // Game menu "Character select"
    if context.packet().as_any().downcast_ref::<PacketCzRestart>().is_some() {
        debug!("PacketCzRestart");
        return handle_restart(server.as_ref(), context);
    }
    // Game menu "Exit to windows"
    if context.packet().as_any().downcast_ref::<PacketCzReqDisconnect>().is_some() {
        debug!("PacketCzReqDisconnect");
        return handle_disconnect(server.as_ref(), context);
    }
    // Player click on map cell
    if context.packet().as_any().downcast_ref::<PacketCzJxPkMode>().is_some() {
        return handle_jx_pk_mode(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzJxMount>().is_some() {
        return handle_jx_mount(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzPosture>().is_some() {
        return handle_posture(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzMentorship>().is_some() {
        return handle_mentorship(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzMentorshipReply>().is_some() {
        return handle_mentorship_reply(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzRequestMove>().is_some() {
        debug!("PacketCzRequestMove");
        return handle_char_move(server.as_ref(), context);
    }
    // Client notify player has been loaded
    if context.packet().as_any().downcast_ref::<PacketCzNotifyActorInit>().is_some() {
        debug!("PacketCzNotifyActorInit");
        return handle_char_loaded_client_side(server.as_ref(), context);
    }
    // Client send PACKET_CZ_BLOCKING_PLAY_CANCEL after char has loaded
    if context.packet().as_any().downcast_ref::<PacketCzBlockingPlayCancel>().is_some() {
        debug!("PacketCzBlockingPlayCancel");
        return handle_blocking_play_cancel(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzRequestAct>().is_some() {
        debug!("PacketCzRequestAct");
        return handle_action(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzItemPickup>().is_some() {
        debug!("PacketCzItemPickup");
        return handle_pickup_item(server.as_ref(), context);
    }

    if context.packet().as_any().downcast_ref::<PacketCzReqName>().is_some() {
        debug!("PacketCzReqName");
        return handle_map_item_name(server.as_ref(), context);
    }

    if context.packet().as_any().downcast_ref::<PacketCzPlayerChat>().is_some() {
        debug!("PacketCzPlayerChat");
        return handle_chat(server.as_ref(), context);
    }

    // NPC interactions
    if context.packet().as_any().downcast_ref::<PacketCzContactNpc>().is_some() {
        debug!("PacketCzContactNpc");
        return handle_contact_npc(server, context);
    }

    if context.packet().as_any().downcast_ref::<PacketCzReqNextScript>().is_some() {
        debug!("PacketCzReqNextScript");
        return handle_player_next(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzChooseMenu>().is_some() {
        debug!("PacketCzChooseMenu");
        return handle_player_choose_menu(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzInputEditDlg>().is_some() {
        debug!("PacketCzInputEditDlg");
        return handle_player_input_number(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzInputEditDlgStr>().is_some() {
        debug!("PacketCzInputEditDlgStr");
        return handle_player_input_string(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzAckSelectDealType>().is_some() {
        debug!("PacketCzAckSelectDealType");
        return handle_player_select_deal_type(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzPcPurchaseItemList>().is_some() {
        debug!("PacketCzPcPurchaseItemList");
        return handle_player_purchase_items(context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzPcSellItemList>().is_some() {
        debug!("PacketCzPcSellItemList");
        return handle_player_sell_items(context);
    }
    // End NPC interaction

    // Item interaction
    if context.packet().as_any().downcast_ref::<PacketCzUseItem>().is_some() {
        debug!("PacketCzUseItem");
        return handle_player_use_item(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzReqWearEquip>().is_some() {
        debug!("PacketCzReqWearEquip");
        return handle_player_equip_item(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzReqTakeoffEquip>().is_some() {
        debug!("PacketCzReqTakeoffEquip");
        return handle_player_takeoff_equip_item(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzItemThrow>().is_some() {
        debug!("PacketCzItemThrow");
        return handle_player_drop_item(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzReqItemCompositionList>().is_some() {
        debug!("PacketCzReqItemCompositionList");
        return handle_player_card_composition_list(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzReqItemComposition>().is_some() {
        debug!("PacketCzReqItemComposition");
        return handle_player_slot_card(server.as_ref(), context);
    }
    // End Item interaction

    // Stats
    if context.packet().as_any().downcast_ref::<PacketCzStatusChange>().is_some() {
        debug!("PacketCzStatusChange");
        return handle_player_status_change(server.as_ref(), context);
    }
    // End stats
    // Skills
    if context.packet().as_any().downcast_ref::<PacketCzUpgradeSkillLevel>().is_some() {
        debug!("PacketCzUpgradeSkillLevel");
        return handle_player_skill_allocation(server.as_ref(), context);
    }
    if context.packet().as_any().downcast_ref::<PacketCzUseSkill>().is_some() {
        debug!("PacketCzUseSkill");
        return handle_use_skill(server.as_ref(), context);
    }
    // End Skills

    // Shortcuts change
    if context.packet().as_any().downcast_ref::<PacketCzShortcutKeyChange>().is_some() {
        debug!("PacketCzShortcutKeyChange");
        return handle_shortcut_change(server.as_ref(), context);
    }

    if context.packet().as_any().downcast_ref::<PacketCzRequestTime>().is_some() {
        let mut packet_zc_notify_time = PacketZcNotifyTime::new(GlobalConfigService::instance().packetver());
        packet_zc_notify_time.set_time(get_tick_client());
        packet_zc_notify_time.fill_raw();
        socket_send!(context, packet_zc_notify_time);
        return;
    }

    // Keepalive (0x0187) carries nothing to act on
    if context.packet().as_any().downcast_ref::<PacketBiPing>().is_some() {
        return;
    }
    context.packet().display();
    context.packet().pretty_debug();
}
