use std::net::TcpStream;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use byteorder::{LittleEndian, WriteBytesExt};
use configuration::configuration::CityConfig;
use models::status::KnownSkill;
use models::status_bonus::TemporaryStatusBonuses;
use movement::position::Position;
use packets::packets::{
    AccessibleMapnameInfo, CharacterInfoNeoUnion, Packet, PacketChDeleteChar, PacketChDeleteCharCancel, PacketChDeleteCharReserved,
    PacketChEnter, PacketChMakeChar, PacketChMakeCharNoStats, PacketChMakeCharWithClass, PacketChSelectAccessibleMapName,
    PacketChSelectChar, PacketChSendMapInfo, PacketCzEnter, PacketCzRestart, PacketHcAcceptDeleteChar, PacketHcAcceptEnterNeoUnion,
    PacketHcAcceptEnterNeoUnionHeader, PacketHcAcceptMakeCharNeoUnion, PacketHcBlockCharacter, PacketHcDeleteCharCancel,
    PacketHcDeleteCharReserved, PacketHcNotifyAccessibleMapName, PacketHcNotifyZoneSvr, PacketHcPincodeLoginState,
    PacketHcRefuseDeleteChar, PacketHcRefuseEnter, PacketHcRefuseMakeChar, PacketZcAcceptEnter, PacketZcAckReqDisconnect, PacketZcAid,
    PacketZcInventoryExpansionInfo, PacketZcLoadConfirm, PacketZcOverweightPercent, PacketZcRestartAck, ZserverAddr,
};

use crate::repository::model::char_model::{CharInsertModel, CharSelectModel, CharacterInfoNeoUnionWrapped};
use crate::repository::model::item_model::InventoryItemModel;
use crate::server::model::events::game_event::GameEvent::{CharacterInitInventory, CharacterJoinGame};
use crate::server::model::events::game_event::{
    CharacterEnterServer, CharacterRemoveFromMap, EnterServerCancel, GameEvent, LoopBarrier, NewCharacter,
};
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::model::status::StatusFromDb;
use crate::server::request_handler::login::{now_ms, peer_ip, public_ip_wire};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::{STATE_QUERY_TIMEOUT, Server};
use crate::util::packet::chain_packets;
use crate::util::string::StringUtil;
use crate::util::tick::get_tick_client;

/// After the `CharacterLeaveGame` a restart just queued, which would otherwise
/// drop the character selected next.
pub(crate) const ENTER_SERVER_TICK_INDEX: usize = 3;
pub(crate) const ENTER_SERVER_ACK_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) fn wait_enter_server_ack(ack: &Receiver<()>, timeout: Duration) -> bool {
    ack.recv_timeout(timeout).is_ok()
}

/// On timeout the queued enter is cancelled, so that `false` always means the
/// character will not be inserted.
pub(crate) fn wait_enter_server(ack: &Receiver<()>, cancel: &EnterServerCancel, timeout: Duration) -> bool {
    if wait_enter_server_ack(ack, timeout) {
        return true;
    }
    if cancel.cancel() {
        return false;
    }
    // The game loop took the character: it acknowledges right after inserting,
    // or drops the event, so this cannot hang.
    ack.recv().is_ok()
}

/// `load` reads the database, so it must only run once a pending leave of the
/// same character has saved it.
pub(crate) fn enter_server_after_pending_leave(
    server: &Server,
    account_id: u32,
    timeout: Duration,
    load: impl FnOnce() -> NewCharacter,
) -> bool {
    let (barrier, passed) = LoopBarrier::new();
    server.add_to_tick(GameEvent::PrepareEnter { account_id, barrier }, ENTER_SERVER_TICK_INDEX);
    if !wait_enter_server_ack(&passed, timeout) {
        return false;
    }
    if !server.flush_persistence(timeout) {
        error!("Pending character saves were not written within {timeout:?}, refusing to load the selected character");
        return false;
    }
    let (enter_server, entered) = CharacterEnterServer::new(load());
    let cancel = enter_server.cancel_handle();
    server.add_to_next_tick(GameEvent::CharacterEnterServer(enter_server));
    wait_enter_server(&entered, &cancel, timeout)
}

/// Maps offered as a starting point when creating a character, in display
/// order. The client defaults to the first entry.
fn build_starting_maps_packet(server: &Server) -> PacketHcNotifyAccessibleMapName {
    let packetver = server.packetver();
    let maps: Vec<AccessibleMapnameInfo> = server
        .configuration
        .maps
        .starting_maps
        .iter()
        .map(|city| {
            let mut info = AccessibleMapnameInfo::new(packetver);
            info.set_status(0);
            let mut map_name = [0 as char; 16];
            city.name.fill_char_array(map_name.as_mut());
            info.set_map_name(map_name);
            info
        })
        .collect();
    let mut packet = PacketHcNotifyAccessibleMapName::new(packetver);
    let packet_length = PacketHcNotifyAccessibleMapName::base_len(packetver) + AccessibleMapnameInfo::base_len(packetver) * maps.len();
    packet.set_maps(maps);
    packet.set_packet_length(packet_length as i16);
    packet.fill_raw_with_packetver(Some(packetver));
    packet
}

/// Resolves the starting map (name, x, y) for a new character from the
/// configured `starting_maps`, falling back to the first entry and finally to
/// the `tanthu` village square.
fn resolve_starting_map(server: &Server, selected_index: Option<usize>) -> (String, i16, i16) {
    pick_starting_map(&server.configuration.maps.starting_maps, selected_index)
}

pub(crate) const DEFAULT_START_MAP: &str = "tanthu";
pub(crate) const DEFAULT_START_X: i16 = 162;
pub(crate) const DEFAULT_START_Y: i16 = 233;

pub(crate) fn resolve_last_position(last_map: &str, last_x: u16, last_y: u16, starting_maps: &[CityConfig]) -> (String, u16, u16) {
    if last_map.trim().is_empty() {
        let (map, x, y) = pick_starting_map(starting_maps, None);
        return (map, x as u16, y as u16);
    }
    (last_map.to_string(), last_x, last_y)
}

pub(crate) fn pick_starting_map(maps: &[CityConfig], selected_index: Option<usize>) -> (String, i16, i16) {
    maps.get(selected_index.unwrap_or(0))
        .or_else(|| maps.first())
        .map(|city| (city.name.clone(), city.x as i16, city.y as i16))
        .unwrap_or_else(|| (DEFAULT_START_MAP.to_string(), DEFAULT_START_X, DEFAULT_START_Y))
}

pub(crate) fn char_enter_auth_ok(session: Option<(i32, u32)>, auth_code: i32, user_level: u32) -> bool {
    session == Some((auth_code, user_level))
}

pub(crate) fn apply_char_enter(
    existing: Option<&Session>,
    auth_code: i32,
    user_level: u32,
    socket: impl FnOnce() -> Arc<RwLock<TcpStream>>,
    connection_id: u64,
) -> Option<Session> {
    let session = existing?;
    char_enter_auth_ok(Some((session.auth_code, session.user_level)), auth_code, user_level)
        .then(|| session.recreate_with_char_socket(socket(), connection_id))
}

pub(crate) fn reject_and_close(context: &Request, packet: &mut impl Packet) {
    socket_send_raw!(context, packet.raw().clone());
    context.close_after_send();
}

fn close_socket(context: &Request) {
    context.close_after_send();
}

fn is_login_throttled(server: &Server, context: &Request) -> bool {
    match peer_ip(&context.socket()) {
        Some(ip) => server.with_login_throttle(|throttle| throttle.is_blocked(ip, now_ms())),
        None => true,
    }
}

fn record_auth_failure(server: &Server, context: &Request) {
    if let Some(ip) = peer_ip(&context.socket()) {
        server.with_login_throttle(|throttle| throttle.record_failure(ip, now_ms()));
    }
}

pub fn handle_char_enter(server: &Server, context: Request) {
    handle_char_enter_with_flush_timeout(server, context, ENTER_SERVER_ACK_TIMEOUT);
}

pub(crate) fn handle_char_enter_with_flush_timeout(server: &Server, context: Request, flush_timeout: Duration) {
    let packet_char_enter = cast!(context.packet(), PacketChEnter);
    if is_login_throttled(server, &context) {
        close_socket(&context);
        return;
    }
    if !server.flush_persistence(flush_timeout) {
        error!(
            "Pending character saves were not written in time, refusing the character list of {}",
            packet_char_enter.aid
        );
        refuse_enter(&context);
        return;
    }
    let server_state = server.state();
    let mut sessions_guard = write_lock!(server_state.sessions());

    let existing = sessions_guard.get(&packet_char_enter.aid).cloned();
    let accepted = apply_char_enter(
        existing.as_deref(),
        packet_char_enter.auth_code,
        packet_char_enter.user_level,
        || context.socket(),
        context.connection_id(),
    );
    if let Some(session) = accepted {
        let session = Arc::new(session);
        sessions_guard.insert(packet_char_enter.aid, session.clone());
        server_state.rebind_account(context.connection_id(), packet_char_enter.aid);
        let packet_hc_accept_enter_neo_union: Box<dyn Packet> = server.runtime().block_on(async {
            let mut hc_accept_enter_neo_union = load_chars_info(session.account_id, server).await;
            if GlobalConfigService::instance().packetver() >= 20130000 {
                let mut accept_enter_neo_union_header = PacketHcAcceptEnterNeoUnionHeader::new(GlobalConfigService::instance().packetver());
                accept_enter_neo_union_header.set_char_info(hc_accept_enter_neo_union);
                let slots = server.configuration.game.max_character_slots.min(i8::MAX as u8) as i8;
                accept_enter_neo_union_header.set_char_slot(slots);
                accept_enter_neo_union_header.set_premium_slot_end(slots);
                accept_enter_neo_union_header.set_premium_slot_start(slots);
                accept_enter_neo_union_header.set_packet_len(29);
                accept_enter_neo_union_header.fill_raw_with_packetver(Some(server.packetver()));
                let x: Box<dyn Packet> = Box::new(accept_enter_neo_union_header);
                x
            } else {
                hc_accept_enter_neo_union.fill_raw_with_packetver(Some(server.packetver()));
                let x: Box<dyn Packet> = Box::new(hc_accept_enter_neo_union);
                x
            }
        });
        let mut pincode_loginstate = PacketHcPincodeLoginState::new(GlobalConfigService::instance().packetver());
        pincode_loginstate.set_aid(session.account_id);
        pincode_loginstate.set_pincode_seed(session.auth_code);
        pincode_loginstate.fill_raw();
        let mut packet_hc_block_character = PacketHcBlockCharacter::new(GlobalConfigService::instance().packetver());
        packet_hc_block_character.set_packet_length(PacketHcBlockCharacter::base_len(GlobalConfigService::instance().packetver()) as i16);
        packet_hc_block_character.fill_raw();
        // The pincode packet should be appended to PacketHcAcceptEnterNeoUnionHeader
        // packet
        let final_response_packet: Vec<u8> = chain_packets(vec![packet_hc_accept_enter_neo_union.as_ref(), &packet_hc_block_character]);
        let mut wtr = vec![];
        // A "account id packet" should be sent just before char info packet
        wtr.write_u32::<LittleEndian>(session.account_id)
            .expect("Unable to write Little endian u32 from session account id");
        socket_send_raw!(context, wtr);
        socket_send_raw!(context, final_response_packet);
        // Maps the client may pick as a starting point when creating a character.
        let mut accessible_maps = build_starting_maps_packet(server);
        socket_send!(context, accessible_maps);
        return;
    }
    record_auth_failure(server, &context);
    let mut res = PacketHcRefuseEnter::new(GlobalConfigService::instance().packetver());
    res.set_error_code(0);
    res.fill_raw();
    reject_and_close(&context, &mut res);
}

pub fn handle_make_char(server: &Server, context: Request) {
    let (start_map, start_x, start_y) = resolve_starting_map(server, context.session().start_map_index);
    let mut char_model: Option<CharInsertModel> = None;
    if context.packet().as_any().downcast_ref::<PacketChMakeCharWithClass>().is_some() {
        let vit = 1;
        let max_hp = 40 * (100 + vit as i32) / 100;
        let int = 1;
        let max_sp = 40 * (100 + int as i32) / 100;
        let packet_make_char = cast!(context.packet(), PacketChMakeCharWithClass);
        let name = packet_make_char.name.iter().filter(|c| **c != '\0').collect();
        char_model = Some(CharInsertModel {
            account_id: context.session().account_id as i32,
            char_num: packet_make_char.char_num as i16,
            name,
            class: 0,
            zeny: 10000, // make this configurable
            status_point: 48,
            str: 1,
            agi: 1,
            vit,
            int,
            dex: 1,
            luk: 1,
            max_hp,
            hp: max_hp,
            max_sp,
            sp: max_sp,
            hair: packet_make_char.head,
            hair_color: packet_make_char.head_pal as i32,
            last_map: start_map.clone(),
            last_x: start_x,
            last_y: start_y,
            save_map: start_map.clone(),
            save_x: start_x,
            save_y: start_y,
            sex: if packet_make_char.sex == 1 {
                "M".to_string()
            } else {
                "F".to_string()
            },
            inventory_slots: context.configuration().game.max_inventory as i32,
        });
    } else if context.packet().as_any().downcast_ref::<PacketChMakeCharNoStats>().is_some() {
        let packet_make_char = cast!(context.packet(), PacketChMakeCharNoStats);
        let vit = 5_i16;
        let max_hp = 40 * (100 + vit as i32) / 100;
        let int = 5;
        let max_sp = 40 * (100 + int as i32) / 100;
        let name = packet_make_char.name.iter().filter(|c| **c != '\0').collect();
        char_model = Some(CharInsertModel {
            account_id: context.session().account_id as i32,
            char_num: packet_make_char.char_num as i16,
            name,
            class: 0,
            zeny: 10000, // make this configurable
            status_point: 48,
            str: 5_i16,
            agi: 5_i16,
            vit,
            int,
            dex: 5_i16,
            luk: 5_i16,
            max_hp,
            hp: max_hp,
            max_sp,
            sp: max_sp,
            hair: packet_make_char.head,
            hair_color: packet_make_char.head_pal as i32,
            last_map: start_map.clone(),
            last_x: start_x,
            last_y: start_y,
            save_map: start_map.clone(),
            save_x: start_x,
            save_y: start_y,
            sex: "M".to_string(), // TODO use account sex
            inventory_slots: context.configuration().game.max_inventory as i32,
        });
    } else if context.packet().as_any().downcast_ref::<PacketChMakeChar>().is_some() {
        let packet_make_char = cast!(context.packet(), PacketChMakeChar);
        let vit = packet_make_char.vit as i16;
        let max_hp = 40 * (100 + vit as i32) / 100;
        let int = packet_make_char.int as i16;
        let max_sp = 40 * (100 + int as i32) / 100;
        let name = packet_make_char.name.iter().filter(|c| **c != '\0').collect();
        char_model = Some(CharInsertModel {
            account_id: context.session().account_id as i32,
            char_num: packet_make_char.char_num as i16,
            name,
            class: 0,
            zeny: 10000, // make this configurable
            status_point: 48,
            str: packet_make_char.str as i16,
            agi: packet_make_char.agi as i16,
            vit,
            int,
            dex: packet_make_char.dex as i16,
            luk: packet_make_char.luk as i16,
            max_hp,
            hp: max_hp,
            max_sp,
            sp: max_sp,
            hair: packet_make_char.head,
            hair_color: packet_make_char.head_pal as i32,
            last_map: start_map.clone(),
            last_x: start_x,
            last_y: start_y,
            save_map: start_map.clone(),
            save_x: start_x,
            save_y: start_y,
            sex: "M".to_string(), // TODO use account sex
            inventory_slots: context.configuration().game.max_inventory as i32,
        });
    }
    let Some(mut char_model) = char_model else {
        error!("Char model is not initialized, probably packet was not recognized");
        return;
    };
    // Characters queued for deletion keep their `char_num` row, and
    // `(account_id, char_num)` has no unique constraint, so trusting the on-screen
    // slot could collide with an existing character. Use the lowest free slot.
    let used_slots = server
        .runtime()
        .block_on(async { server.repository.used_char_nums(char_model.account_id as u32).await });
    if let Some(free_slot) = free_char_slot(&used_slots, context.configuration().game.max_character_slots) {
        char_model.char_num = free_slot;
    }

    let created_char = server.runtime().block_on(async {
        let name = char_model.name.as_str();
        server.repository.character_insert(&char_model).await?;
        // TODO add default stuff
        let created_char: CharacterInfoNeoUnionWrapped = server.repository.character_info(char_model.account_id, name).await?;
        Ok::<CharacterInfoNeoUnion, sqlx::Error>(created_char.data)
    });
    let created_char = match created_char {
        Ok(created_char) => created_char,
        Err(error) => {
            let name_already_exists = error.as_database_error().is_some_and(|db_error| db_error.is_unique_violation());
            let mut packet_hc_refuse_makechar = PacketHcRefuseMakeChar::new(GlobalConfigService::instance().packetver());
            // 0x00: name already exists, 0xFF: char creation denied
            packet_hc_refuse_makechar.set_error_code(if name_already_exists { 0x00 } else { 0xFF });
            packet_hc_refuse_makechar.fill_raw();
            socket_send!(context, packet_hc_refuse_makechar);
            return;
        }
    };
    let mut packet_hc_accept_makechar_neo_union = PacketHcAcceptMakeCharNeoUnion::new(GlobalConfigService::instance().packetver());
    packet_hc_accept_makechar_neo_union.set_charinfo(created_char);
    packet_hc_accept_makechar_neo_union.fill_raw();
    socket_send!(context, packet_hc_accept_makechar_neo_union);
}

/// Records the starting map chosen by the client during character creation. The
/// index refers to `config.maps.starting_maps`.
pub fn handle_select_accessible_map(server: &Server, context: Request) {
    let packet_select_map = cast!(context.packet(), PacketChSelectAccessibleMapName);
    let session = context.session();
    let session = Arc::new(session.recreate_with_start_map_index(packet_select_map.map_list_num as usize));
    server.state().add_session(session.account_id, session);
}

/// Schedules the deletion of a character after the client re-enters the account
/// password (`PacketChDeleteChar`, 0x0068). The character is only reserved for
/// deletion (the reserved-deletion flow), not removed immediately. Replies with
/// the classic accept/refuse pair.
pub fn handle_delete_char(server: &Server, context: Request) {
    let packet_delete_char = cast!(context.packet(), PacketChDeleteChar);
    let account_id = context.session().account_id;
    let password: String = packet_delete_char.key.iter().take_while(|c| **c != '\0').collect();

    let password_valid = server
        .runtime()
        .block_on(async { server.repository.verify_password(account_id, password).await.unwrap_or(false) });
    let reserve_ok = password_valid.then(|| {
        let result = server.runtime().block_on(async {
            server
                .repository
                .character_delete_reserved(account_id, packet_delete_char.gid)
                .await
        });
        if let Err(e) = &result {
            error!("Failed to reserve deletion of character {}: {:?}", packet_delete_char.gid, e);
        }
        matches!(result, Ok(true))
    });

    match delete_char_replies(packet_delete_char.gid, password_valid, reserve_ok, SystemTime::now()) {
        DeleteCharReplies::Refuse { error_code } => {
            let mut packet_refuse = PacketHcRefuseDeleteChar::new(GlobalConfigService::instance().packetver());
            packet_refuse.set_error_code(error_code);
            packet_refuse.fill_raw();
            socket_send!(context, packet_refuse);
        }
        DeleteCharReplies::AcceptAndReserved(ack) => {
            let mut packet_accept = PacketHcAcceptDeleteChar::new(GlobalConfigService::instance().packetver());
            packet_accept.fill_raw();
            socket_send!(context, packet_accept);
            send_delete_reserved(&context, &ack);
        }
    }
}

fn send_delete_reserved(context: &Request, ack: &DeleteReserveAck) {
    let mut packet_hc_delete_char3reserved = PacketHcDeleteCharReserved::new(GlobalConfigService::instance().packetver());
    packet_hc_delete_char3reserved.set_gid(ack.gid);
    packet_hc_delete_char3reserved.set_result(ack.result);
    packet_hc_delete_char3reserved.set_delete_reserved_date(ack.delete_reserved_date);
    packet_hc_delete_char3reserved.fill_raw();
    socket_send!(context, packet_hc_delete_char3reserved);
}

/// HC_DELETE_CHAR_RESERVED result codes (rAthena `chclif_char_delete2_ack`).
const DELETE_RESERVE_RESULT_SUCCESS: i32 = 1;
const DELETE_RESERVE_RESULT_DB_ERROR: i32 = 3;
/// Must match the `INTERVAL '1 day'` used by `character_delete_reserved`.
const CHAR_DELETE_DELAY_SECONDS: u64 = 24 * 60 * 60;

/// Deletion is only scheduled through `PacketChDeleteChar` (0x0068), which
/// carries the account password; 0x827 has no password field, so it is always
/// refused and never touches the database.
pub fn handle_delete_reserved_char(_server: &Server, context: Request) {
    let packet_delete_reserved_char = cast!(context.packet(), PacketChDeleteCharReserved);
    let ack = refuse_unconfirmed_reserve_ack(packet_delete_reserved_char.gid);
    send_delete_reserved(&context, &ack);
}

/// HC_DELETE_CHAR_RESERVED "deletion disabled by system settings" (rAthena
/// 0x828 result 2).
pub(crate) const DELETE_RESERVE_RESULT_DISABLED: i32 = 2;

pub(crate) fn refuse_unconfirmed_reserve_ack(gid: u32) -> DeleteReserveAck {
    DeleteReserveAck {
        gid,
        result: DELETE_RESERVE_RESULT_DISABLED,
        delete_reserved_date: 0,
    }
}

/// Restores a character pending deletion (`PacketChDeleteCharCancel`, 0x82b).
/// No password: it only undoes a deletion of the session account's own
/// character that has not expired yet.
pub fn handle_delete_char_cancel(server: &Server, context: Request) {
    let packet_cancel = cast!(context.packet(), PacketChDeleteCharCancel);
    let gid = packet_cancel.gid;
    let db_result = server
        .runtime()
        .block_on(async { server.repository.character_delete_cancel(context.session().account_id, gid).await });
    if let Err(e) = &db_result {
        error!("Failed to cancel deletion of character {}: {:?}", gid, e);
    }
    let ack = delete_cancel_ack(gid, matches!(db_result, Ok(true)));
    let mut packet_ack = PacketHcDeleteCharCancel::new(GlobalConfigService::instance().packetver());
    packet_ack.set_gid(ack.gid);
    packet_ack.set_result(ack.result);
    packet_ack.fill_raw();
    socket_send!(context, packet_ack);
}

#[derive(Debug, PartialEq)]
pub(crate) struct DeleteCancelAck {
    pub gid: u32,
    pub result: i32,
}

/// HC_DELETE_CHAR_CANCEL result codes (rAthena
/// `chclif_char_delete2_cancel_ack`).
const DELETE_CANCEL_RESULT_SUCCESS: i32 = 1;
const DELETE_CANCEL_RESULT_FAILURE: i32 = 2;

pub(crate) fn delete_cancel_ack(gid: u32, cancelled: bool) -> DeleteCancelAck {
    DeleteCancelAck {
        gid,
        result: if cancelled {
            DELETE_CANCEL_RESULT_SUCCESS
        } else {
            DELETE_CANCEL_RESULT_FAILURE
        },
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct DeleteReserveAck {
    pub gid: u32,
    pub result: i32,
    pub delete_reserved_date: i32,
}

/// Clients before 2013 (rAthena `PACKETVER_CHAR_DELETEDATE` false) read
/// `DeleteReservedDate` as an absolute unix timestamp, not as remaining
/// seconds.
pub(crate) fn delete_reserve_ack(gid: u32, reserved: bool, now: SystemTime) -> DeleteReserveAck {
    if !reserved {
        return DeleteReserveAck {
            gid,
            result: DELETE_RESERVE_RESULT_DB_ERROR,
            delete_reserved_date: 0,
        };
    }
    let now_seconds = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    DeleteReserveAck {
        gid,
        result: DELETE_RESERVE_RESULT_SUCCESS,
        delete_reserved_date: (now_seconds + CHAR_DELETE_DELAY_SECONDS) as i32,
    }
}

pub(crate) fn free_char_slot(used: &[i16], max: u8) -> Option<i16> {
    (0..max as i16).find(|slot| !used.contains(slot))
}

pub(crate) fn can_select_character(delete_date: i32) -> bool {
    delete_date == 0
}

#[derive(Debug, PartialEq)]
pub(crate) enum DeleteCharReplies {
    Refuse { error_code: u8 },
    AcceptAndReserved(DeleteReserveAck),
}

/// `reserve_ok` is `None` when the password was wrong and nothing was reserved.
pub(crate) fn delete_char_replies(gid: u32, password_valid: bool, reserve_ok: Option<bool>, now: SystemTime) -> DeleteCharReplies {
    if !password_valid {
        return DeleteCharReplies::Refuse { error_code: 1 };
    }
    match reserve_ok {
        Some(true) => DeleteCharReplies::AcceptAndReserved(delete_reserve_ack(gid, true, now)),
        _ => DeleteCharReplies::Refuse { error_code: 0 },
    }
}

fn fetch_char_to_select(
    server: &Server,
    session_char_id: Option<u32>,
    account_id: u32,
    char_num: u8,
) -> Result<CharSelectModel, sqlx::Error> {
    server.runtime().block_on(async {
        if let Some(char_id) = session_char_id {
            server.repository.character_with_id_fetch(char_id).await
        } else {
            server.repository.character_fetch(account_id, char_num).await
        }
    })
}

fn refuse_enter(context: &Request) {
    let mut refuse = PacketHcRefuseEnter::new(GlobalConfigService::instance().packetver());
    refuse.set_error_code(0);
    refuse.fill_raw();
    socket_send!(context, refuse);
}

pub fn handle_select_char(server: &Server, context: Request) {
    let packet_select_char = cast!(context.packet(), PacketChSelectChar);
    let session_id = context.session().account_id;
    let session_char_id = context.session().char_id;
    // Only `delete_date` is checked here: the pending leave below can still change
    // the saved position, so the character is loaded again once it has passed.
    match fetch_char_to_select(server, session_char_id, session_id, packet_select_char.char_num) {
        Ok(model) if can_select_character(model.delete_date) => {}
        Ok(model) => {
            warn!(
                "Account {session_id} tried to select character {} which is waiting for deletion",
                model.char_id
            );
            refuse_enter(&context);
            return;
        }
        Err(e) => {
            error!("Account {session_id} selected a character that cannot be loaded: {e:?}");
            refuse_enter(&context);
            return;
        }
    }
    let mut selected: Option<(u32, String)> = None;
    // The client enters the map right after our answer, the character must be in
    // state by then.
    let entered = enter_server_after_pending_leave(server, session_id, ENTER_SERVER_ACK_TIMEOUT, || {
        let char_model: CharSelectModel = fetch_char_to_select(server, session_char_id, session_id, packet_select_char.char_num).unwrap();
        let skills: Vec<KnownSkill> = server
            .runtime()
            .block_on(async { server.repository.character_skills(char_model.char_id as u32).await.unwrap() });
        let hotkeys: Vec<Hotkey> = server
            .runtime()
            .block_on(async { server.repository.load_hotkeys(char_model.char_id as u32).await.unwrap() });

        let char_id: u32 = char_model.char_id as u32;
        let inventory: Vec<InventoryItemModel> = server
            .runtime()
            .block_on(async { server.repository.character_inventory_fetch(char_model.char_id).await.unwrap() });
        let temporary_bonuses = server
            .runtime()
            .block_on(async { server.repository.character_load_temporary_bonus(char_id, session_id).await })
            .unwrap_or_else(|e| {
                error!("Failed to load temporary bonuses for character {char_id}: {e:?}");
                TemporaryStatusBonuses::empty()
            });
        let (last_map, last_x, last_y) = resolve_last_position(
            &char_model.last_map,
            char_model.last_x as u16,
            char_model.last_y as u16,
            &server.configuration.maps.starting_maps,
        );
        selected = Some((char_id, last_map.clone()));
        NewCharacter {
            name: char_model.name.clone(),
            char_id,
            account_id: session_id,
            status: StatusFromDb::from_char_model(&char_model, &server.configuration.game, skills),
            x: last_x,
            y: last_y,
            dir: 0,
            map_name: last_map,
            sex: if char_model.sex == "M" { 1 } else { 0 },
            hotkeys,
            inventory,
            temporary_bonuses,
        }
    });
    let Some((char_id, last_map)) = selected.filter(|_| entered) else {
        error!("Character selected by account {session_id} did not enter the server in time, closing its connection");
        context.close_after_send();
        return;
    };

    let mut map_name = [0 as char; 16];
    MapInstanceKey::new(last_map, 0).map_name().fill_char_array(map_name.as_mut());
    if context.session().char_id.is_none() {
        let session = Arc::new(context.session().recreate_with_character(char_id));
        server.state().add_session(session_id, session);
    }
    if server.packetver() < 20170329 {
        let mut packet_ch_send_map_info = PacketHcNotifyZoneSvr::new(GlobalConfigService::instance().packetver());
        packet_ch_send_map_info.set_gid(char_id);
        packet_ch_send_map_info.set_map_name(map_name);
        let mut zserver_addr = ZserverAddr::new(GlobalConfigService::instance().packetver());
        zserver_addr.set_ip(public_ip_wire(server));
        zserver_addr.set_port(server.configuration.server.port as i16);
        packet_ch_send_map_info.set_addr(zserver_addr);
        packet_ch_send_map_info.fill_raw();
        socket_send!(context, packet_ch_send_map_info);
    } else {
        let mut packet_ch_send_map_info = PacketChSendMapInfo::new(GlobalConfigService::instance().packetver());
        packet_ch_send_map_info.set_gid(char_id);
        packet_ch_send_map_info.set_map_name(map_name);
        packet_ch_send_map_info.set_map_server_port(server.configuration.server.port as i16);
        packet_ch_send_map_info.set_map_server_ip(public_ip_wire(server));
        packet_ch_send_map_info.fill_raw();
        socket_send!(context, packet_ch_send_map_info);
    }
}

pub fn handle_enter_game(server: &Server, context: Request) {
    let aid;
    let auth_code;
    info!("handle_enter_game");
    if context.packet().as_any().downcast_ref::<PacketCzEnter>().is_some() {
        let packet_enter_game = cast!(context.packet(), PacketCzEnter);
        aid = packet_enter_game.aid;
        auth_code = packet_enter_game.auth_code;
    } else {
        error!("Not recognized PacketCzEnterX");
        return;
    }
    if is_login_throttled(server, &context) {
        close_socket(&context);
        return;
    }
    let mut sessions_guard = write_lock!(server.state().sessions());
    let session = sessions_guard.get(&aid);
    if session.is_none() {
        close_socket(&context);
        return;
    }
    let session = session.unwrap();
    if auth_code != session.auth_code {
        record_auth_failure(server, &context);
        close_socket(&context);
        return;
    }
    let is_not_simulated = !session.is_simulated;
    let char_id = session.char_id();
    if is_not_simulated {
        let session = Arc::new(session.recreate_with_map_socket(context.socket(), context.connection_id()));
        sessions_guard.insert(aid, session.clone());
        server.state().bind_connection(context.connection_id(), aid);
    }
    let mut packet_map_connection = PacketZcAid::new(GlobalConfigService::instance().packetver());
    packet_map_connection.set_aid(aid);
    packet_map_connection.fill_raw();

    socket_send!(context, packet_map_connection);

    /*
    Client expect multiple packets in response to packet PacketCzEnter
    */
    let mut packet_inventory_expansion_info = PacketZcInventoryExpansionInfo::new(GlobalConfigService::instance().packetver());
    packet_inventory_expansion_info.fill_raw();
    socket_send!(context, packet_inventory_expansion_info);
    let mut packet_overweight_percent = PacketZcOverweightPercent::new(GlobalConfigService::instance().packetver());
    packet_overweight_percent.fill_raw();
    socket_send!(context, packet_overweight_percent);
    let Some((x, y, dir, map_name)) = server.with_character(char_id, |character| {
        (
            character.x(),
            character.y(),
            character.dir(),
            character.current_map_name().clone(),
        )
    }) else {
        warn!("Enter of character {char_id} ignored, it is not in the server state");
        return;
    };
    let mut packet_accept_enter = PacketZcAcceptEnter::new(GlobalConfigService::instance().packetver());
    packet_accept_enter.set_start_time(get_tick_client());
    packet_accept_enter.set_x_size(5); // Commented as not used, set at 5 in Hercules
    packet_accept_enter.set_y_size(5); // Commented as not used, set at 5 in Hercules
    packet_accept_enter.set_font(0);
    packet_accept_enter.set_pos_dir(Position { x, y, dir }.to_pos());
    packet_accept_enter.fill_raw();

    server.add_to_next_tick(CharacterJoinGame(char_id));
    server.server_service.request_warp(&Map::name_without_ext(&map_name), x, y, char_id);
    socket_send!(context, packet_accept_enter);

    /*
     * Inventory
     */
    server.add_to_next_tick(CharacterInitInventory(char_id));
}

pub fn handle_restart(server: &Server, context: Request) {
    let packet_restart = cast!(context.packet(), PacketCzRestart);
    let session_id = context.session().account_id;
    let char_id = read_lock!(server.state().sessions()).get(&session_id).unwrap().char_id();
    let position = server.query_state(STATE_QUERY_TIMEOUT, move |state| {
        state
            .get_character(char_id)
            .map(|character| (character.current_map_name().clone(), character.current_map_instance()))
    });
    let Some(Some((map_name, instance_id))) = position else {
        warn!("Restart of character {char_id} ignored, it is not in the server state");
        return;
    };
    for (event, tick) in leave_game_events(char_id, map_name, instance_id, packet_restart.atype) {
        server.add_to_tick(event, tick);
    }
    let mut sessions_guard = write_lock!(server.state().sessions());
    let session = sessions_guard.get(&session_id).unwrap();
    let session = Arc::new(session.recreate_without_character());
    sessions_guard.insert(session_id, session);
    drop(sessions_guard);

    let mut restart_ack = PacketZcRestartAck::new(GlobalConfigService::instance().packetver());
    restart_ack.set_atype(packet_restart.atype);
    restart_ack.fill_raw();
    socket_send!(context, restart_ack);
}

/// The character must leave its map instance before `disconnect_character`
/// saves it and drops it from state.
pub(crate) fn leave_game_events(char_id: u32, map_name: String, instance_id: u8, atype: u8) -> [(GameEvent, usize); 2] {
    [
        (
            GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                char_id,
                map_name,
                instance_id,
            }),
            1,
        ),
        (GameEvent::CharacterLeaveGame((char_id, atype)), 2),
    ]
}

/// Empty when the session has no character yet or the character is no longer in
/// state.
pub(crate) fn current_map_of(server: &Server, char_id: u32) -> Option<(String, u8)> {
    server.with_character(char_id, |character| {
        (character.current_map_name().clone(), character.current_map_instance())
    })
}

pub(crate) fn disconnect_events(char_id: Option<u32>, current_map_of: impl FnOnce(u32) -> Option<(String, u8)>) -> Vec<(GameEvent, usize)> {
    let Some(char_id) = char_id else {
        return Vec::new();
    };
    let Some((map_name, instance_id)) = current_map_of(char_id) else {
        return Vec::new();
    };
    leave_game_events(char_id, map_name, instance_id, 0).into()
}

pub fn handle_disconnect(server: &Server, context: Request) {
    let session = context.session();
    let events = disconnect_events(session.char_id, |char_id| current_map_of(server, char_id));
    for (event, tick) in events {
        server.add_to_tick(event, tick);
    }
    server.state().remove_session(session.account_id);

    let mut disconnect_ack = PacketZcAckReqDisconnect::new(GlobalConfigService::instance().packetver());
    disconnect_ack.fill_raw();
    socket_send!(context, disconnect_ack);
}

pub fn handle_blocking_play_cancel(context: Request) {
    let mut packet_zc_load_confirm = PacketZcLoadConfirm::new(GlobalConfigService::instance().packetver());
    packet_zc_load_confirm.fill_raw();
    socket_send!(context, packet_zc_load_confirm);
}

async fn load_chars_info(account_id: u32, server: &Server) -> PacketHcAcceptEnterNeoUnion {
    let row_results = server.repository.characters_info(account_id).await;
    let mut accept_enter_neo_union = PacketHcAcceptEnterNeoUnion::new(GlobalConfigService::instance().packetver());
    accept_enter_neo_union.set_packet_length((27 + row_results.len() * CharacterInfoNeoUnion::base_len(server.packetver())) as i16);
    accept_enter_neo_union.set_char_info(
        row_results
            .iter()
            .map(|wrapped| {
                let mut character_info = wrapped.data.clone();
                if character_info.head_bottom > 0 {
                    character_info.head_bottom = GlobalConfigService::instance()
                        .get_item(character_info.head_bottom as i32)
                        .view
                        .unwrap_or(0) as u16;
                }
                if character_info.head_top > 0 {
                    character_info.head_top = GlobalConfigService::instance()
                        .get_item(character_info.head_top as i32)
                        .view
                        .unwrap_or(0) as u16;
                }
                if character_info.head_mid > 0 {
                    character_info.head_mid = GlobalConfigService::instance()
                        .get_item(character_info.head_mid as i32)
                        .view
                        .unwrap_or(0) as u16;
                }
                character_info
            })
            .collect::<Vec<CharacterInfoNeoUnion>>(),
    );
    let slots = server.configuration.game.max_character_slots;
    accept_enter_neo_union.set_premium_start_slot(slots);
    accept_enter_neo_union.set_premium_end_slot(slots);
    accept_enter_neo_union.set_total_slot_num(slots);
    accept_enter_neo_union
}
