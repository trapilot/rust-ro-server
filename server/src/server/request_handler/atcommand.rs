use std::fmt::Write;
use std::sync::Arc;
use std::time::Instant;

use configuration::configuration::CityConfig;
use models::enums::class::JobName;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};
use packets::packets::{Packet, PacketCzPlayerChat, PacketZcNotifyPlayerChat};

use crate::load_scripts;
use crate::server::Server;
use crate::server::model::events::game_event::{CharacterChangeJob, CharacterChangeJobLevel, CharacterChangeLevel, GameEvent};
use crate::server::model::map::RANDOM_CELL;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::script::Value;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::util::packet::chain_packets;

pub(crate) fn parse_atcommand(text: &str, symbol: char) -> Option<(String, Vec<String>)> {
    let (_, after_colon) = text.trim_end_matches('\0').split_once(':')?;
    let body = after_colon.trim().strip_prefix(symbol)?;
    let command_end = body.find(char::is_whitespace).unwrap_or(body.len());
    let command = &body[..command_end];
    if command.is_empty() {
        return None;
    }
    let mut rest = body[command_end..].chars();
    rest.next();
    let args = rest.as_str().split(' ').map(|arg| arg.trim_matches('\0').to_string()).collect();
    Some((command.to_string(), args))
}

pub fn handle_atcommand(server: &Server, context: Request, packet: &PacketCzPlayerChat) {
    let symbol = server.configuration.game.atcommand_symbol;
    let Some((command, args)) = parse_atcommand(&packet.msg, symbol) else {
        return;
    };
    debug!("Received atcommand: {} {:?}", command, args);
    let command = command.as_str();
    if !can_use_atcommand(context.session().group_id, server.configuration.game.atcommand_min_group_id) {
        warn!(
            "Account {} (group {}) denied atcommand {}",
            context.session().account_id,
            context.session().group_id,
            command
        );
        let mut denied = PacketZcNotifyPlayerChat::new();
        denied.set_msg(format!("{symbol}{command} is an Unknown Command."));
        send_chat_reply(&context, denied);
        return;
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut packet_zc_notify_playerchat = PacketZcNotifyPlayerChat::new();
    // let mut packets = vec![];
    match command {
        "go" => {
            debug!("{:?}", args);
            let result = handle_go(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "warp" | "rura" | "warpto" => {
            let result = handle_warp(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "item" => {
            let result = handle_item(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "inspect" | "i" => {
            let result = handle_inspect(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "blvl" | "lvup" | "blevel" | "baselvl" | "baselvup" | "baselevel" | "baselvlup" => {
            let result = handle_base_level(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "setblvl" | "setblevel" | "setbaselvl" | "setbaselevel" => {
            let result = handle_set_base_level(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "jlvl" | "jlvup" | "jlevel" | "joblvl" | "joblvup" | "joblevel" | "joblvlup" => {
            let result = handle_job_level(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "setjlvl" | "setjlevel" | "setjoblvl" | "setjoblevel" => {
            let result = handle_set_job_level(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "job" | "jobchange" => {
            let result = handle_set_job(server, context.session().char_id(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "rate" | "rates" => {
            let result = handle_rates(server);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "reload" => {
            let result = handle_reload(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "resetskills" => {
            let result = handle_reset_skills(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "resetstats" => {
            let result = handle_reset_stats(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "speed" => {
            let result = handle_speed_change(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        "heal" => {
            let result = handle_heal(server, context.session(), args);
            packet_zc_notify_playerchat.set_msg(result);
        }
        _ => {
            packet_zc_notify_playerchat.set_msg(format!("{symbol}{command} is an Unknown Command."));
        }
    }
    send_chat_reply(&context, packet_zc_notify_playerchat);
}

fn send_chat_reply(context: &Request, mut packet: PacketZcNotifyPlayerChat) {
    packet.set_packet_length((4 + packet.msg.len()) as i16);
    packet.fill_raw();
    socket_send!(context, packet);
}

fn client_map_name(city_name: &str) -> &str {
    match city_name {
        // To match client side name
        "morroc" => "old_moc",
        "lutie" => "xmas",
        "juno" => "yuno",
        "kunlun" => "gornyun",
        "luoyang" => "louyang",
        "novice" => "new_1-1",
        "startpoint" => "new_1-1",
        "beginning" => "new_1-1",
        "prison" => "sec_pri",
        "jail" => "sec_pri",
        "rael" => "rachel",
        other => other,
    }
}

pub(crate) fn can_use_atcommand(group_id: i16, min_group_id: i16) -> bool {
    group_id >= min_group_id
}

pub(crate) fn city_index(arg: &str, cities_len: usize) -> Option<usize> {
    arg.parse::<usize>().ok().filter(|index| *index < cities_len)
}

pub(crate) fn find_city<'a>(cities: &'a [CityConfig], arg: &str) -> Option<&'a CityConfig> {
    if let Some(city) = city_index(arg, cities.len()).and_then(|index| cities.get(index)) {
        return Some(city);
    }
    let name = match arg {
        "old_moc" => "morroc".to_string(),
        "morocc" => "morroc".to_string(),
        "lutie" => "xmas".to_string(),
        "juno" => "yuno".to_string(),
        "kunlun" => "gornyun".to_string(),
        "luoyang" => "louyang".to_string(),
        "new1-1" => "novice".to_string(),
        "startpoint" => "novice".to_string(),
        "beginning" => "novice".to_string(),
        "prison" => "jail".to_string(),
        "sec_pri" => "jail".to_string(),
        "rael" => "rachel".to_string(),
        _ => arg.to_string(),
    };
    cities.iter().find(|city| city.name == name)
}

pub fn handle_go(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    let cleaned_arg = args[0].trim();
    let maybe_city = find_city(&server.configuration.maps.cities, cleaned_arg);
    if maybe_city.is_none() {
        return format!("Can't find map by index or name with given argument: {cleaned_arg}");
    }
    let mut city = maybe_city.unwrap().clone();

    city.name = client_map_name(&city.name).to_string();

    let char_id = session.char_id();
    let (warp_map, warp_x, warp_y) = (city.name.clone(), city.x, city.y);
    server.on_game_thread(move |server, state| {
        server
            .server_service()
            .schedule_warp_to_walkable_cell(state, &warp_map, warp_x, warp_y, char_id);
    });
    format!("Warping at {} {},{}", city.name.clone(), city.x, city.y)
}

pub fn handle_warp(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    let map_name = args[0].to_string();
    if GlobalConfigService::instance().maps().contains_key(&map_name) {
        let mut x = RANDOM_CELL.0;
        let mut y = RANDOM_CELL.1;
        if args.len() > 2 {
            let parse_x_res = args[1].parse::<u16>();
            let parse_y_res = args[2].parse::<u16>();
            if let Ok(parse_x_res) = parse_x_res {
                x = parse_x_res;
            }
            if let Ok(parse_y_res) = parse_y_res {
                y = parse_y_res;
            }
        }
        let char_id = session.char_id();
        let warp_map = map_name.clone();
        let position = server.on_game_thread(move |server, state| {
            server
                .server_service()
                .schedule_warp_to_walkable_cell(state, &warp_map, x, y, char_id);
            state.get_character(char_id).map(|character| (character.x(), character.y()))
        });
        return match position {
            Some(Some((x, y))) => format!("Warp to map {map_name} at {x},{y}"),
            _ => format!("Failed to warp to map {map_name}"),
        };
    }
    format!("Map not found: {map_name}")
}

pub fn handle_item(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return format!("@item command accept from 1 to 2 parameters but received {}", args.len());
    }
    server.script_service().schedule_get_items(
        session.char_id(),
        server.runtime(),
        vec![(
            args[0]
                .parse::<i32>()
                .map(Value::Number)
                .unwrap_or(Value::String(args[0].to_string())),
            args.get(1).unwrap_or(&"1").parse::<i16>().unwrap_or(1),
        )],
        false,
    );

    String::new()
}

pub fn handle_inspect(server: &Server, session: Arc<Session>, _args: Vec<&str>) -> String {
    let char_id = session.char_id();
    server.on_game_thread(move |server, state| match state.get_character(char_id) {
        Some(character) => server.character_service().print(character),
        None => warn!("Cannot inspect char {char_id}, not in game"),
    });
    String::new()
}

pub fn handle_base_level(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@baselevel command accept 1 parameters but received none".to_string();
    }
    server.add_to_next_tick(GameEvent::CharacterChangeLevel(CharacterChangeLevel {
        char_id: session.char_id(),
        set_level: None,
        add_level: Some(args.first().unwrap().parse::<i32>().unwrap_or(0)),
    }));
    String::new()
}

pub fn handle_set_base_level(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@set_baselevel command accept 1 parameters but received none".to_string();
    }
    server.add_to_next_tick(GameEvent::CharacterChangeLevel(CharacterChangeLevel {
        char_id: session.char_id(),
        set_level: args.first().unwrap().parse::<u32>().ok(),
        add_level: None,
    }));
    String::new()
}

pub fn handle_job_level(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@joblevel command accept 1 parameters but received none".to_string();
    }
    server.add_to_next_tick(GameEvent::CharacterChangeJobLevel(CharacterChangeJobLevel {
        char_id: session.char_id(),
        set_level: None,
        add_level: Some(args.first().unwrap().parse::<i32>().unwrap_or(0)),
    }));
    String::new()
}

pub fn handle_set_job_level(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@set_joblevel command accept 1 parameters but received none".to_string();
    }
    server.add_to_next_tick(GameEvent::CharacterChangeJobLevel(CharacterChangeJobLevel {
        char_id: session.char_id(),
        set_level: args.first().unwrap().parse::<u32>().ok(),
        add_level: None,
    }));
    String::new()
}

pub fn handle_set_job(server: &Server, char_id: u32, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@job command accept 1 parameters but received none".to_string();
    }
    let maybe_job = if let Ok(job_id) = args.first().unwrap().parse::<u32>() {
        JobName::try_from_value(job_id as usize)
    } else {
        JobName::try_from_string(args.first().unwrap())
    };
    if let Ok(job) = maybe_job {
        server.add_to_next_tick(GameEvent::CharacterChangeJob(CharacterChangeJob {
            char_id,
            job,
            should_reset_skills: true,
        }));
        return "Your job has been changed.".to_string();
    }
    format!("Job {} not found", args.first().unwrap())
}

pub fn handle_rates(server: &Server) -> String {
    let mut msg = String::new();
    writeln!(
        msg,
        "Experience rates: Base {:.2}x / Job {:.2}x",
        server.configuration.game.base_exp_rate, server.configuration.game.job_exp_rate
    )
    .unwrap();
    writeln!(
        msg,
        "Normal Drop Rates: Common {:.2}x / Healing {:.2}x / Usable {:.2}x Equipment {:.2}x / Card {:.2}x",
        server.configuration.game.drop_rate,
        server.configuration.game.drop_rate,
        server.configuration.game.drop_rate,
        server.configuration.game.drop_rate,
        server.configuration.game.drop_rate_card
    )
    .unwrap();
    writeln!(
        msg,
        "Boss  Drop Rates: Common {:.2}x / Healing {:.2}x / Usable {:.2}x Equipment {:.2}x / Card {:.2}x",
        server.configuration.game.drop_rate_mvp,
        server.configuration.game.drop_rate_mvp,
        server.configuration.game.drop_rate_mvp,
        server.configuration.game.drop_rate_mvp,
        server.configuration.game.drop_rate_card
    )
    .unwrap();
    msg
}

pub fn handle_reload(server: &Server, _session: Arc<Session>, args: Vec<&str>) -> String {
    // TODO check if user privileges
    if args.is_empty() {
        return "@reload command accept 1 parameters but received none".to_string();
    }
    match args[0] {
        "script" => {
            let start = Instant::now();
            let scripts = load_scripts(server.script_service().vm.clone());
            format!(
                "{} scripts have been recompiled and reloaded in {} secs",
                scripts.len(),
                start.elapsed().as_millis() as f32 / 1000.0
            )
        }
        &_ => format!("@reload command accept a string value among: [script] but received {}", args[0]),
    }
}

pub fn handle_reset_skills(server: &Server, session: Arc<Session>, _args: Vec<&str>) -> String {
    server.add_to_next_tick(GameEvent::CharacterResetSkills(session.char_id()));
    "Skills have been reset.".to_string()
}

pub fn handle_reset_stats(server: &Server, session: Arc<Session>, _args: Vec<&str>) -> String {
    server.add_to_next_tick(GameEvent::CharacterResetStats(session.char_id()));
    "Stats have been reset.".to_string()
}

pub fn handle_speed_change(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@speed command accept 1 parameters but received none".to_string();
    }
    let mut speed = args[0].parse::<u16>().unwrap_or(150_u16);
    if speed < 50 {
        speed = 50;
    } else if speed > 500 {
        speed = 500;
    }
    server.add_to_next_tick(GameEvent::CharacterUpdateSpeed(session.char_id(), speed));
    format!("Speed has been set at {}.", speed)
}

pub fn handle_heal(server: &Server, session: Arc<Session>, args: Vec<&str>) -> String {
    if args.is_empty() {
        return "@speed command accept 1 parameters but received none".to_string();
    }
    server.add_to_next_tick(GameEvent::CharacterRestoreAllHpAndSP(session.char_id()));
    "Restored all HP and SP".to_string()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{client_map_name, parse_atcommand};

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parse_atcommand_splits_command_and_args() {
        let parsed = parse_atcommand("Bob : @warp prontera 150 150", '@');

        assert_eq!(parsed, Some(("warp".to_string(), strings(&["prontera", "150", "150"]))));
    }

    #[test]
    fn parse_atcommand_without_args() {
        let parsed = parse_atcommand("Bob : @go", '@');

        assert_eq!(parsed, Some(("go".to_string(), strings(&[""]))));
    }

    #[test]
    fn parse_atcommand_rejects_missing_symbol_or_command() {
        assert_eq!(parse_atcommand("Bob : hello", '@'), None);
        assert_eq!(parse_atcommand("Bob : @", '@'), None);
        assert_eq!(parse_atcommand("Bob : @go", '!'), None);
    }

    #[test]
    fn parse_atcommand_trims_nul() {
        let parsed = parse_atcommand("Bob : @go 1 2\0\0", '@');

        assert_eq!(parsed, Some(("go".to_string(), strings(&["1", "2"]))));
    }

    #[test]
    fn parse_atcommand_trims_trailing_nul_without_args() {
        assert_eq!(parse_atcommand("A : @rates\0", '@'), Some(("rates".to_string(), strings(&[""]))));
        assert_eq!(parse_atcommand("A : @rates\0\0\0", '@'), Some(("rates".to_string(), strings(&[""]))));
    }

    #[test]
    fn parse_atcommand_rejects_nul_only_command() {
        assert_eq!(parse_atcommand("A : @\0", '@'), None);
    }

    #[test]
    fn parse_atcommand_trims_space_then_nul() {
        assert_eq!(parse_atcommand("A : @rates \0", '@'), Some(("rates".to_string(), strings(&[""]))));
    }

    #[test]
    fn parse_atcommand_uses_custom_symbol() {
        let parsed = parse_atcommand("Bob : !heal", '!');

        assert_eq!(parsed, Some(("heal".to_string(), strings(&[""]))));
    }

    #[test]
    fn go_alias_novice_should_target_existing_map() {
        for alias in ["novice", "startpoint", "beginning"] {
            let map = client_map_name(alias);
            let mcache = Path::new("..")
                .join(file_paths::map::CACHE_DIR)
                .join(format!("{map}{}", file_paths::map::CACHE_EXT));
            assert!(
                mcache.exists(),
                "@go {alias} targets {map} but {} does not exist",
                mcache.display()
            );
        }
    }
}
