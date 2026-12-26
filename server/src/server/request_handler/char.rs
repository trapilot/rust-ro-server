use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use configuration::configuration::{GameConfig, NewCharRules, status_point_reward_between};
use models::status::KnownSkill;
use movement::position::Position;
use packets::packets::{
    CharacterInfoNeoUnion, Packet, PacketChDeleteChar, PacketChDeleteCharCancel, PacketChDeleteCharReserved, PacketChEnter,
    PacketChMakeChar, PacketChSelectChar, PacketCzEnter, PacketCzRestart, PacketHcAcceptEnterNeoUnion, PacketHcAcceptMakeCharNeoUnion,
    PacketHcBlockCharacter, PacketHcDeleteChar, PacketHcDeleteCharCancel, PacketHcDeleteCharReserved, PacketHcNotifyZoneSvr,
    PacketHcRefuseEnter, PacketHcRefuseMakeChar, PacketPincodeLoginState, PacketZcAcceptEnter, PacketZcAckReqDisconnect, PacketZcAid,
    PacketZcInventoryExpansionInfo, PacketZcLoadConfirm, PacketZcOverweightPercent, PacketZcRestartAck, ZServerAddr,
};

use crate::repository::model::char_model::{CharDeleteInfo, CharInsertModel, CharSelectModel, CharacterInfoNeoUnionWrapped};
use crate::server::Server;
use crate::server::model::events::game_event::GameEvent::{CharacterInitInventory, CharacterJoinGame};
use crate::server::model::events::game_event::{CharacterRemoveFromMap, GameEvent};
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map::{Map, RANDOM_CELL};
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::model::status::StatusFromDb;
use crate::server::script::ScriptGlobalVariableStore;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::util::packet::chain_packets;
use crate::util::string::StringUtil;
use crate::util::tick::get_tick_client;

pub fn handle_char_enter(server: &Server, context: Request) {
    let packet_char_enter = cast!(context.packet(), PacketChEnter);
    let authenticated = server
        .get_session(packet_char_enter.aid)
        .filter(|session| session.auth_code == packet_char_enter.auth_code && session.user_level == packet_char_enter.user_level);
    let Some(known_session) = authenticated else {
        send_refuse_enter(&context);
        return;
    };
    let session = Arc::new(known_session.recreate_with_char_connection(context.connection().clone()));
    server.add_session(session.clone());

    let mut packet_hc_accept_enter_neo_union = server.runtime().block_on(load_chars_info(session.account_id, server));
    packet_hc_accept_enter_neo_union.fill_raw();
    let mut pincode_loginstate = PacketPincodeLoginState::new();
    pincode_loginstate.set_aid(session.account_id);
    pincode_loginstate.set_pincode_seed(session.auth_code);
    pincode_loginstate.fill_raw();
    let mut packet_hc_block_character = PacketHcBlockCharacter::new();
    packet_hc_block_character.set_packet_length(PacketHcBlockCharacter::BASE_LEN as i16);
    packet_hc_block_character.fill_raw();
    let final_response_packet: Vec<u8> = chain_packets(vec![&packet_hc_accept_enter_neo_union, &packet_hc_block_character]);
    // A "account id packet" should be sent just before char info packet
    socket_send_raw!(context, session.account_id.to_le_bytes().to_vec());
    socket_send_raw!(context, final_response_packet);
}

fn send_refuse_enter(context: &Request) {
    let mut res = PacketHcRefuseEnter::new();
    res.set_error_code(0);
    res.fill_raw();
    socket_send!(context, res);
}

const CHAR_SLOTS: u8 = 12;

pub fn handle_make_char(server: &Server, context: Request) {
    if let Err(refusal) = validate_make_char(context.packet(), &context.configuration().game.new_char.rules) {
        debug!("Refused char creation of account {}: {refusal:?}", context.session().account_id);
        send_refuse_makechar(&context);
        return;
    }
    let char_model = char_insert_model_from_packet(
        context.packet(),
        context.session().account_id,
        &context.configuration().game,
        GlobalConfigService::instance().get_job_config(0).job_level().max_job_level() as u32,
    );
    let Some(char_model) = char_model else {
        error!("Char model is not initialized, probably packet was not recognized");
        return;
    };
    let slot_occupied = server.runtime().block_on(async {
        server
            .repository
            .character_fetch(char_model.account_id as u32, char_model.char_num as u8)
            .await
            .is_ok()
    });
    if slot_occupied {
        debug!(
            "Refused char creation: slot {} of account {} is occupied",
            char_model.char_num, char_model.account_id
        );
        send_refuse_makechar(&context);
        return;
    }

    let created_char = server.runtime().block_on(async {
        let name = char_model.name.as_str();
        server.repository.character_insert(&char_model).await?;
        // TODO add default stuff
        let created_char: CharacterInfoNeoUnionWrapped = server.repository.character_info(char_model.account_id, name).await?;
        Ok::<CharacterInfoNeoUnion, sqlx::Error>(created_char.data)
    });
    let created_char = created_char.map(|mut info| {
        apply_game_config_to_char_info(&mut info, &server.configuration.game);
        info
    });
    let created_char = match created_char {
        Ok(created_char) => created_char,
        Err(error) => {
            let name_already_exists = error.as_database_error().is_some_and(|db_error| db_error.is_unique_violation());
            // 0x00: name already exists, 0xFF: char creation denied
            send_refuse_makechar_with_code(&context, if name_already_exists { 0x00 } else { 0xFF });
            return;
        }
    };
    let mut packet_hc_accept_makechar_neo_union = PacketHcAcceptMakeCharNeoUnion::new();
    packet_hc_accept_makechar_neo_union.set_charinfo(created_char);
    packet_hc_accept_makechar_neo_union.fill_raw();
    socket_send!(context, packet_hc_accept_makechar_neo_union);
}

fn send_refuse_makechar(context: &Request) {
    send_refuse_makechar_with_code(context, 0xFF);
}

fn send_refuse_makechar_with_code(context: &Request, error_code: u8) {
    let mut packet_hc_refuse_makechar = PacketHcRefuseMakeChar::new();
    packet_hc_refuse_makechar.set_error_code(error_code);
    packet_hc_refuse_makechar.fill_raw();
    socket_send!(context, packet_hc_refuse_makechar);
}

pub fn handle_delete_reserved_char(server: &Server, context: Request) {
    let gid = cast!(context.packet(), PacketChDeleteCharReserved).gid;
    let delay_secs = server.configuration.game.char_delete_delay_in_secs;
    let reserved_date = server
        .runtime()
        .block_on(async {
            server
                .repository
                .character_delete_reserved(context.session().account_id, gid, delay_secs)
                .await
        })
        .inspect_err(|e| error!("Failed to reserve deletion of char {gid}: {e}"))
        .ok()
        .flatten();
    let (result, delete_reserved_date) = match reserved_date {
        Some(date) => (1, date),
        None => (3, 0),
    };
    let mut packet = PacketHcDeleteCharReserved::new();
    packet.set_gid(gid);
    packet.set_result(result);
    packet.set_delete_reserved_date(delete_reserved_date);
    packet.fill_raw();
    socket_send!(context, packet);
}

pub fn handle_delete_char(server: &Server, context: Request) {
    let packet_delete_char = cast!(context.packet(), PacketChDeleteChar);
    let account_id = context.session().account_id;
    let gid = packet_delete_char.gid;
    let sent_birth = birth_from_packet(&packet_delete_char.birth);
    let result = server.runtime().block_on(async {
        let info = match server.repository.character_delete_info(account_id, gid).await {
            Ok(info) => info,
            Err(e) => {
                error!("Failed to load delete info of char {gid}: {e}");
                return 3;
            }
        };
        let result = delete_confirm_result(info.as_ref(), &sent_birth);
        if result != 1 {
            return result;
        }
        match server.repository.character_delete(gid).await {
            Ok(()) => 1,
            Err(e) => {
                error!("Failed to delete char {gid}: {e}");
                3
            }
        }
    });
    let mut packet = PacketHcDeleteChar::new();
    packet.set_gid(gid);
    packet.set_result(result);
    packet.fill_raw();
    socket_send!(context, packet);
}

pub fn handle_delete_char_cancel(server: &Server, context: Request) {
    let packet_cancel = cast!(context.packet(), PacketChDeleteCharCancel);
    let gid = packet_cancel.gid;
    let cancelled = server
        .runtime()
        .block_on(async { server.repository.character_delete_cancel(context.session().account_id, gid).await })
        .inspect_err(|e| error!("Failed to cancel deletion of char {gid}: {e}"))
        .unwrap_or(false);
    let mut packet = PacketHcDeleteCharCancel::new();
    packet.set_gid(gid);
    packet.set_result(if cancelled { 1 } else { 2 });
    packet.fill_raw();
    socket_send!(context, packet);
}

pub fn birth_from_packet(birth: &[char; 6]) -> String {
    birth.iter().collect::<String>().trim_end_matches('\0').to_string()
}

pub fn delete_confirm_result(info: Option<&CharDeleteInfo>, sent_birth: &str) -> i32 {
    let Some(info) = info else {
        return 3;
    };
    if info.delete_date == 0 || info.delete_date > info.now {
        return 4;
    }
    match &info.birth_yymmdd {
        Some(birth) if birth != sent_birth => 5,
        _ => 1,
    }
}

pub fn handle_select_char(server: &Server, context: Request) {
    let packet_select_char = cast!(context.packet(), PacketChSelectChar);
    let session_id = context.session().account_id;
    let char_model: Result<CharSelectModel, _> = server.runtime().block_on(async {
        if let Some(char_id) = context.session().char_id {
            server.repository.character_with_id_fetch(char_id).await
        } else {
            server.repository.character_fetch(session_id, packet_select_char.char_num).await
        }
    });
    let char_model = match char_model {
        Ok(char_model) => char_model,
        Err(error) => {
            warn!(
                "Select char {} of account {session_id} failed: {error}",
                packet_select_char.char_num
            );
            send_refuse_enter(&context);
            return;
        }
    };
    let already_in_game = server
        .on_game_thread({
            let char_id = char_model.char_id as u32;
            move |_, state| state.character_present(char_id)
        })
        .unwrap_or(false);
    if already_in_game {
        warn!("Select char {} refused: character is already in game", char_model.char_id);
        send_refuse_enter(&context);
        return;
    }
    let loaded = server.runtime().block_on(async {
        let skills = server.repository.character_skills(char_model.char_id as u32).await?;
        let hotkeys = server.repository.load_hotkeys(char_model.char_id as u32).await?;
        Ok::<(Vec<KnownSkill>, Vec<Hotkey>), sqlx::Error>((skills, hotkeys))
    });
    let (skills, hotkeys) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            error!("Failed to load skills or hotkeys of char {}: {error}", char_model.char_id);
            send_refuse_enter(&context);
            return;
        }
    };

    let camera_view = server
        .runtime()
        .block_on(async { server.repository.load_camera_view(char_model.char_id as u32).await })
        .unwrap_or_else(|error| {
            error!("Failed to load camera view of char {}: {error}", char_model.char_id);
            None
        });

    let char_id: u32 = char_model.char_id as u32;
    let mut last_map: String = char_model.last_map.clone();
    if last_map.is_empty() {
        last_map = "prontera".to_string();
    }
    let (last_map, last_x, last_y) = resolve_login_position(&last_map, char_model.last_x as u16, char_model.last_y as u16, |name| {
        GlobalConfigService::instance().try_get_map(name).is_some()
    });

    let sex = if char_model.sex == "M" { 1 } else { 0 };
    let inserted = server.on_game_thread(move |server, state| {
        let mut character = Character::new(
            char_model.name.clone(),
            char_id,
            session_id,
            StatusFromDb::from_char_model(&char_model, &server.configuration.game, skills),
            last_x,
            last_y,
            0,
            last_map,
            sex,
            hotkeys,
        );
        character.camera_view = camera_view;
        let mut map_name = [0 as char; 16];
        character.current_map_name().fill_char_array(map_name.as_mut());
        state.insert_character(character).is_ok().then_some(map_name)
    });
    let Some(map_name) = inserted.flatten() else {
        error!("Failed to insert char {char_id} on the game thread");
        send_refuse_enter(&context);
        return;
    };
    if context.session().char_id.is_none() {
        let session = Arc::new(context.session().recreate_with_character(char_id));
        server.add_session(session);
    }
    let mut packet_ch_send_map_info = PacketHcNotifyZoneSvr::new();
    packet_ch_send_map_info.set_gid(char_id);
    packet_ch_send_map_info.set_map_name(map_name);
    let mut zserver_addr = ZServerAddr::new();
    zserver_addr.set_ip(16777343); // 7F 00 00 01 -> to little endian -> 01 00 00 7F
    zserver_addr.set_port(server.configuration.server.port as i16);
    packet_ch_send_map_info.set_addr(zserver_addr);
    packet_ch_send_map_info.fill_raw();
    socket_send!(context, packet_ch_send_map_info);
}

pub fn handle_enter_game(server: &Server, context: Request) {
    info!("handle_enter_game");
    let Some(packet_enter_game) = context.packet().as_any().downcast_ref::<PacketCzEnter>() else {
        error!("Not recognized PacketCzEnterX");
        return;
    };
    let aid = packet_enter_game.aid;
    let entered_session = server
        .get_session(aid)
        .filter(|session| session.auth_code == packet_enter_game.auth_code)
        .and_then(|session| {
            session
                .char_id
                .filter(|char_id| *char_id == packet_enter_game.gid)
                .map(|char_id| (session, char_id))
        })
        .filter(|(_, char_id)| {
            let char_id = *char_id;
            server
                .on_game_thread(move |_, state| state.get_character(char_id).is_some())
                .unwrap_or(false)
        });
    let Some((session, char_id)) = entered_session else {
        close_caller_socket(&context);
        return;
    };
    let session = Arc::new(session.recreate_with_map_connection(context.connection().clone()));
    server.add_session(session);
    let mut packet_map_connection = PacketZcAid::new();
    packet_map_connection.set_aid(aid);
    packet_map_connection.fill_raw();

    socket_send!(context, packet_map_connection);

    /*
    Client expect multiple packets in response to packet PacketCzEnter
    */
    let mut packet_inventory_expansion_info = PacketZcInventoryExpansionInfo::new();
    packet_inventory_expansion_info.fill_raw();
    let mut packet_overweight_percent = PacketZcOverweightPercent::new();
    packet_overweight_percent.fill_raw();
    let mut packet_accept_enter = PacketZcAcceptEnter::new();
    packet_accept_enter.set_start_time(get_tick_client());
    packet_accept_enter.set_x_size(5); // Commented as not used, set at 5 in Hercules
    packet_accept_enter.set_y_size(5); // Commented as not used, set at 5 in Hercules
    packet_accept_enter.set_font(0);
    let entered = server.on_game_thread(move |server, state| {
        let Some(character) = state.get_character(char_id) else {
            warn!("Char {char_id} left the game before entering the map");
            return None;
        };
        let position = Position {
            x: character.x(),
            y: character.y(),
            dir: character.dir(),
        };
        let map_name = Map::name_without_ext(character.current_map_name());
        server.add_to_next_tick(CharacterJoinGame(char_id));
        server
            .server_service
            .schedule_warp_to_walkable_cell(state, &map_name, position.x, position.y, char_id);
        Some(position)
    });
    let Some(Some(position)) = entered else {
        close_caller_socket(&context);
        return;
    };
    packet_accept_enter.set_pos_dir(position.to_pos());
    packet_accept_enter.fill_raw();
    socket_send!(context, packet_accept_enter);

    /*
     * Inventory
     */
    server.add_to_next_tick(CharacterInitInventory(char_id));
}

fn close_caller_socket(context: &Request) {
    context.connection().close();
}

pub(crate) fn schedule_leave_game(server: &Server, session: &Session, leave_type: u8) -> bool {
    session.end_script();
    let Some(char_id) = session.char_id else {
        return false;
    };
    let leaving = server.on_game_thread(move |_, state| {
        state
            .get_character(char_id)
            .map(|character| (character.current_map_name().clone(), character.current_map_instance()))
    });
    let Some(Some((map_name, instance_id))) = leaving else {
        return false;
    };
    server.add_to_tick(
        GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
            char_id,
            map_name,
            instance_id,
        }),
        1,
    );
    server.add_to_tick(GameEvent::CharacterLeaveGame((char_id, leave_type)), 2);
    true
}

pub(crate) fn schedule_character_logout(server: &Server, session: &Session) -> bool {
    schedule_leave_game(server, session, 0)
}

pub fn handle_restart(server: &Server, context: Request) {
    let packet_restart = cast!(context.packet(), PacketCzRestart);
    let session = context.session();
    schedule_leave_game(server, &session, packet_restart.atype);
    let session_without_character = Arc::new(session.recreate_without_character());
    server.add_session(session_without_character);

    let mut restart_ack = PacketZcRestartAck::new();
    restart_ack.set_atype(packet_restart.atype);
    restart_ack.fill_raw();
    socket_send!(context, restart_ack);
}

pub fn handle_disconnect(server: &Server, context: Request) {
    let session = context.session();
    schedule_character_logout(server, &session);
    server.remove_session(session.account_id);

    let mut disconnect_ack = PacketZcAckReqDisconnect::new();
    disconnect_ack.set_result(0);
    disconnect_ack.fill_raw();
    socket_send!(context, disconnect_ack);
}

pub fn handle_blocking_play_cancel(context: Request) {
    let mut packet_zc_load_confirm = PacketZcLoadConfirm::new();
    packet_zc_load_confirm.fill_raw();
    socket_send!(context, packet_zc_load_confirm);
}

async fn load_chars_info(account_id: u32, server: &Server) -> PacketHcAcceptEnterNeoUnion {
    let row_results = server.repository.characters_info(account_id).await;
    let mut accept_enter_neo_union = PacketHcAcceptEnterNeoUnion::new();
    accept_enter_neo_union.set_packet_length((27 + row_results.len() * CharacterInfoNeoUnion::BASE_LEN) as i16);
    accept_enter_neo_union.set_char_info(
        row_results
            .iter()
            .map(|wrapped| {
                let mut character_info = wrapped.data.clone();
                apply_game_config_to_char_info(&mut character_info, &server.configuration.game);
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
    accept_enter_neo_union.set_premium_start_slot(CHAR_SLOTS);
    accept_enter_neo_union.set_premium_end_slot(CHAR_SLOTS);
    accept_enter_neo_union.set_total_slot_num(CHAR_SLOTS);
    accept_enter_neo_union
}

pub(crate) fn char_insert_model_from_packet(
    packet: &dyn Packet,
    account_id: u32,
    game: &GameConfig,
    novice_max_job_level: u32,
) -> Option<CharInsertModel> {
    let fields = make_char_fields(packet)?;
    let sex = "M"; // TODO use account sex
    let stats = [5_i16; 6];
    let (char_num, name, hair, hair_color) = (fields.char_num, make_char_name(&fields.name), fields.head, fields.head_pal);
    let [str, agi, vit, int, dex, luk] = stats;
    let max_hp = 40 * (100 + vit as i32) / 100;
    let max_sp = 40 * (100 + int as i32) / 100;
    let new_char = &game.new_char;
    let base_level = clamped_new_char_level("base_level", new_char.base_level, game.max_base_level);
    let job_level = clamped_new_char_level("job_level", new_char.job_level, novice_max_job_level);
    let status_point = 48 + status_point_reward_between(&game.status_point_rewards, 1, base_level);
    Some(CharInsertModel {
        account_id: account_id as i32,
        char_num: char_num as i16,
        name,
        class: 0,
        base_level: base_level as i32,
        job_level: job_level as i32,
        zeny: new_char.zeny as i32,
        status_point: i16::try_from(status_point).unwrap_or(i16::MAX),
        skill_point: (job_level - 1) as i16,
        str,
        agi,
        vit,
        int,
        dex,
        luk,
        max_hp,
        hp: max_hp,
        max_sp,
        sp: max_sp,
        hair,
        hair_color: hair_color as i32,
        last_map: new_char.start.map.clone(),
        last_x: new_char.start.x as i16,
        last_y: new_char.start.y as i16,
        save_map: new_char.save.map.clone(),
        save_x: new_char.save.x as i16,
        save_y: new_char.save.y as i16,
        sex: sex.to_string(),
        inventory_slots: game.max_inventory as i32,
    })
}

fn clamped_new_char_level(name: &str, configured: u32, max: u32) -> u32 {
    let level = configured.clamp(1, max.max(1));
    if level != configured {
        warn!("game.new_char.{name} {configured} is outside 1..={max}, using {level}");
    }
    level
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MakeCharRefusal {
    SlotOutOfRange,
    InvalidName,
    InvalidAppearance,
}

struct MakeCharFields {
    char_num: u8,
    name: [char; 24],
    head: i16,
    head_pal: i16,
}

fn make_char_fields(packet: &dyn Packet) -> Option<MakeCharFields> {
    let packet = packet.as_any().downcast_ref::<PacketChMakeChar>()?;
    Some(MakeCharFields {
        char_num: packet.char_num,
        name: packet.name,
        head: packet.head,
        head_pal: packet.head_pal,
    })
}

fn make_char_name(name: &[char; 24]) -> String {
    name.iter().take_while(|c| **c != '\0').collect()
}

pub(crate) fn validate_make_char(packet: &dyn Packet, rules: &NewCharRules) -> Result<(), MakeCharRefusal> {
    let fields = make_char_fields(packet).ok_or(MakeCharRefusal::InvalidName)?;
    if fields.char_num >= CHAR_SLOTS {
        return Err(MakeCharRefusal::SlotOutOfRange);
    }
    let name = make_char_name(&fields.name);
    if name.is_empty() || name.chars().any(|c| c < '\u{20}' || c == '\u{7f}') {
        return Err(MakeCharRefusal::InvalidName);
    }
    if !(rules.min_hair_style..=rules.max_hair_style).contains(&fields.head)
        || !(rules.min_hair_color..=rules.max_hair_color).contains(&fields.head_pal)
    {
        return Err(MakeCharRefusal::InvalidAppearance);
    }
    Ok(())
}

pub(crate) fn apply_game_config_to_char_info(info: &mut CharacterInfoNeoUnion, game: &GameConfig) {
    info.speed = game.default_char_speed;
}

const FALLBACK_MAP: &str = "new_1-1";

fn resolve_login_position(last_map: &str, x: u16, y: u16, known: impl Fn(&str) -> bool) -> (String, u16, u16) {
    if known(&Map::name_without_ext(last_map)) {
        return (last_map.to_string(), x, y);
    }
    warn!("Last map {last_map} of character is unknown, using {FALLBACK_MAP}");
    (FALLBACK_MAP.to_string(), RANDOM_CELL.0, RANDOM_CELL.1)
}

#[cfg(test)]
mod login_position_tests {
    use super::{FALLBACK_MAP, resolve_login_position};
    use crate::server::model::map::RANDOM_CELL;

    #[test]
    fn resolve_login_position_should_fallback_when_map_unknown() {
        let result = resolve_login_position("new_1-2", 100, 9, |_| false);

        assert_eq!(result, (FALLBACK_MAP.to_string(), RANDOM_CELL.0, RANDOM_CELL.1));
        assert_eq!(FALLBACK_MAP, "new_1-1");
    }

    #[test]
    fn resolve_login_position_should_keep_known_map() {
        let result = resolve_login_position("prontera", 156, 179, |map| map == "prontera");

        assert_eq!(result, ("prontera".to_string(), 156, 179));
    }
}

#[cfg(test)]
mod delete_char_tests {
    use packets::packets::PacketChDeleteCharReserved;
    use packets::parse_client_packet;

    use super::{birth_from_packet, delete_confirm_result};
    use crate::repository::model::char_model::CharDeleteInfo;

    fn info(delete_date: i32, now: i32, birth: Option<&str>) -> CharDeleteInfo {
        CharDeleteInfo {
            delete_date,
            now,
            birth_yymmdd: birth.map(str::to_string),
        }
    }

    #[test]
    fn delete_confirm_not_found_returns_3() {
        assert_eq!(delete_confirm_result(None, "900120"), 3);
    }

    #[test]
    fn delete_confirm_not_reserved_returns_4() {
        assert_eq!(delete_confirm_result(Some(&info(0, 1000, Some("900120"))), "900120"), 4);
    }

    #[test]
    fn delete_confirm_before_delay_returns_4() {
        assert_eq!(delete_confirm_result(Some(&info(1001, 1000, Some("900120"))), "900120"), 4);
    }

    #[test]
    fn delete_confirm_at_delay_boundary_succeeds() {
        assert_eq!(delete_confirm_result(Some(&info(1000, 1000, Some("900120"))), "900120"), 1);
    }

    #[test]
    fn delete_confirm_birth_mismatch_returns_5() {
        assert_eq!(delete_confirm_result(Some(&info(500, 1000, Some("900120"))), "900121"), 5);
    }

    #[test]
    fn delete_confirm_no_stored_birth_succeeds() {
        assert_eq!(delete_confirm_result(Some(&info(500, 1000, None)), "900120"), 1);
    }

    #[test]
    fn delete_confirm_checks_delay_before_birth() {
        assert_eq!(delete_confirm_result(Some(&info(1001, 1000, Some("900120"))), "000000"), 4);
    }

    #[test]
    fn birth_from_packet_full_digits() {
        assert_eq!(birth_from_packet(&['9', '0', '0', '1', '2', '0']), "900120");
    }

    #[test]
    fn birth_from_packet_trims_nul() {
        let birth = birth_from_packet(&['9', '0', '\0', '\0', '\0', '\0']);
        assert_eq!(birth, "90");
        assert_ne!(birth, "900120");
    }

    #[test]
    fn delete_reserve_packet_parses_as_char3_reserved() {
        let packet = parse_client_packet(&[0x27, 0x08, 0xF4, 0x49, 0x02, 0x00]).unwrap();
        let reserved = packet
            .as_any()
            .downcast_ref::<PacketChDeleteCharReserved>()
            .expect("0x0827 must parse as PacketChDeleteCharReserved");
        assert_eq!(reserved.gid, 150004);
    }
}

#[cfg(test)]
mod make_char_tests {
    use std::sync::Arc;

    use configuration::configuration::{GameConfig, MapPosition, NewCharConfig, status_point_reward_between};
    use packets::packets::{CharacterInfoNeoUnion, PacketChMakeChar, PacketCzPlayerChat};

    use configuration::configuration::NewCharRules;

    use super::{MakeCharRefusal, apply_game_config_to_char_info, char_insert_model_from_packet, handle_make_char, validate_make_char};
    use crate::repository::model::char_model::CharInsertModel;
    use crate::server::model::session::Session;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::common::server_helper::create_test_server;

    fn game_config() -> GameConfig {
        common::before_all();
        let mut game = GlobalConfigService::instance().config().game.clone();
        game.max_inventory = 77;
        game.default_char_speed = 150;
        game.new_char = NewCharConfig {
            zeny: 500,
            start: MapPosition {
                map: "prontera".to_string(),
                x: 150,
                y: 151,
            },
            save: MapPosition {
                map: "izlude".to_string(),
                x: 10,
                y: 20,
            },
            rules: Default::default(),
            ..Default::default()
        };
        game
    }

    const NOVICE_MAX_JOB_LEVEL: u32 = 10;

    fn model_with_levels(base_level: u32, job_level: u32) -> CharInsertModel {
        let mut game = game_config();
        game.max_base_level = 99;
        game.new_char.base_level = base_level;
        game.new_char.job_level = job_level;
        let mut packet = PacketChMakeChar::new();
        packet.set_name(name_chars("Bob"));
        char_insert_model_from_packet(&packet, 2000000, &game, NOVICE_MAX_JOB_LEVEL).expect("model")
    }

    fn name_chars(name: &str) -> [char; 24] {
        let mut chars = ['\0'; 24];
        for (i, c) in name.chars().enumerate() {
            chars[i] = c;
        }
        chars
    }

    fn assert_config_driven(model: &CharInsertModel) {
        assert_eq!(model.account_id, 2000000);
        assert_eq!(model.name, "Bob");
        assert_eq!(model.zeny, 500);
        assert_eq!((model.last_map.as_str(), model.last_x, model.last_y), ("prontera", 150, 151));
        assert_eq!((model.save_map.as_str(), model.save_x, model.save_y), ("izlude", 10, 20));
        assert_eq!(model.inventory_slots, 77);
    }

    #[test]
    fn make_char2_uses_new_char_config() {
        let mut packet = PacketChMakeChar::new();
        packet.set_name(name_chars("Bob"));

        let model = char_insert_model_from_packet(&packet, 2000000, &game_config(), NOVICE_MAX_JOB_LEVEL).expect("model");

        assert_config_driven(&model);
        assert_eq!(
            (model.str, model.agi, model.vit, model.int, model.dex, model.luk),
            (5, 5, 5, 5, 5, 5)
        );
    }

    #[test]
    fn make_char_default_levels_keep_legacy_values() {
        let mut game = game_config();
        game.new_char = NewCharConfig::default();
        let mut packet = PacketChMakeChar::new();
        packet.set_name(name_chars("Bob"));

        let model = char_insert_model_from_packet(&packet, 2000000, &game, NOVICE_MAX_JOB_LEVEL).expect("model");

        assert_eq!(
            (model.base_level, model.job_level, model.status_point, model.skill_point),
            (1, 1, 48, 0)
        );
    }

    #[test]
    fn make_char_uses_configured_levels_and_points() {
        let model = model_with_levels(50, 7);

        let rewards = &game_config().status_point_rewards;
        let expected_status_point = 48 + status_point_reward_between(rewards, 1, 50);
        assert_eq!((model.base_level, model.job_level), (50, 7));
        assert!(expected_status_point > 48);
        assert_eq!(model.status_point as i32, expected_status_point);
        assert_eq!(model.skill_point, 6);
    }

    #[test]
    fn make_char_clamps_levels_below_one() {
        let model = model_with_levels(0, 0);

        assert_eq!(
            (model.base_level, model.job_level, model.status_point, model.skill_point),
            (1, 1, 48, 0)
        );
    }

    #[test]
    fn make_char_clamps_levels_above_max() {
        let model = model_with_levels(200, 50);

        assert_eq!((model.base_level, model.job_level, model.skill_point), (99, 10, 9));
        let rewards = &game_config().status_point_rewards;
        assert_eq!(model.status_point as i32, 48 + status_point_reward_between(rewards, 1, 99));
    }

    #[test]
    fn make_char_unknown_packet_returns_none() {
        let packet = PacketCzPlayerChat::new();

        assert!(char_insert_model_from_packet(&packet, 2000000, &game_config(), NOVICE_MAX_JOB_LEVEL).is_none());
    }

    fn valid_make_char() -> PacketChMakeChar {
        let mut packet = PacketChMakeChar::new();
        packet.set_name(name_chars("Bob"));
        packet.set_char_num(0);
        packet.set_head(1);
        packet.set_head_pal(0);
        packet
    }

    #[test]
    fn make_char_accepts_valid_request() {
        assert_eq!(validate_make_char(&valid_make_char(), &NewCharRules::default()), Ok(()));
    }

    #[test]
    fn make_char_rejects_slot_out_of_range() {
        let mut packet = valid_make_char();
        packet.set_char_num(12);

        assert_eq!(
            validate_make_char(&packet, &NewCharRules::default()),
            Err(MakeCharRefusal::SlotOutOfRange)
        );
    }

    #[test]
    fn make_char_rejects_empty_or_control_names() {
        let rules = NewCharRules::default();
        let mut packet = valid_make_char();

        packet.set_name(name_chars(""));
        assert_eq!(validate_make_char(&packet, &rules), Err(MakeCharRefusal::InvalidName));
        packet.set_name(name_chars("Bo\u{1}b"));
        assert_eq!(validate_make_char(&packet, &rules), Err(MakeCharRefusal::InvalidName));
        packet.set_name(name_chars("Bo\u{7f}b"));
        assert_eq!(validate_make_char(&packet, &rules), Err(MakeCharRefusal::InvalidName));
        packet.set_name(name_chars("Bo\u{b0}b"));
        assert_eq!(validate_make_char(&packet, &rules), Ok(()));
    }

    #[test]
    fn make_char_rejects_hair_out_of_range() {
        let rules = NewCharRules::default();
        for (hair, hair_color) in [(0, 0), (28, 0), (1, 9), (1, -1)] {
            let mut packet = valid_make_char();
            packet.set_head(hair);
            packet.set_head_pal(hair_color);

            assert_eq!(
                validate_make_char(&packet, &rules),
                Err(MakeCharRefusal::InvalidAppearance),
                "hair {hair} color {hair_color}"
            );
        }
    }

    #[test]
    fn make_char_refuses_occupied_slot() {
        let server = create_test_server(MockedRepository::default());
        let char_connection = server.connection();
        let session = Arc::new(Session::create_empty(2000000, 42, 7, 0).recreate_with_char_connection(char_connection.clone()));
        let packet = valid_make_char();

        handle_make_char(&server.server, server.request_with_session(&char_connection, &packet, session));

        assert_eq!(server.repository.character_insert_calls(), 0);
        let responses = server.drain_responses();
        assert_eq!(responses.len(), 1);
        assert_eq!(responses[0], vec![0x6E, 0x00, 0xFF]);
    }

    #[test]
    fn char_info_speed_comes_from_config() {
        let mut info = CharacterInfoNeoUnion::new();
        info.speed = 0;
        let mut game = game_config();
        game.default_char_speed = 150;

        apply_game_config_to_char_info(&mut info, &game);

        assert_eq!(info.speed, 150);
    }
}
