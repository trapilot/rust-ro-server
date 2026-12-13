use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use configuration::configuration::ipv4_to_wire;
use packets::packets::{
    Packet, PacketAcAcceptLogin, PacketAcAcceptLoginWithTwitter, PacketAcRefuseLogin, PacketAcRefuseLoginIntCode,
    PacketAcRefuseLoginIntCodeNewer, PacketCaLogin, ServerAddr, ServerAddr2,
};
use packets::packets_parser::parse;
use rand::Rng;

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::service::global_config_service::GlobalConfigService;

const REFUSE_BAD_CREDENTIALS: u8 = 1;
const REFUSE_TEMPORARILY_BLOCKED: u8 = 3;
const REFUSE_ACCOUNT_BANNED: u8 = 4;
const LOOPBACK_WIRE: u32 = 16777343;
const PROXY_TIMEOUT: Duration = Duration::from_secs(5);
// Verified when the username does not exist, so response time does not reveal
// which usernames exist.
const DUMMY_BCRYPT_HASH: &str = "$2b$10$Jx9ULj09.nHQq9lqkvL8wONv/pUvEi5nCztyfBvcGmTdL9eF7qZp.";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PasswordCheck {
    Ok,
    OkNeedsRehash,
    Bad,
}

pub(crate) fn verify_password(stored: &str, given: &str) -> PasswordCheck {
    if stored.starts_with("$2") {
        return match bcrypt::verify(given, stored) {
            Ok(true) => PasswordCheck::Ok,
            _ => PasswordCheck::Bad,
        };
    }
    if !stored.is_empty() && constant_time_eq(stored.as_bytes(), given.as_bytes()) {
        PasswordCheck::OkNeedsRehash
    } else {
        PasswordCheck::Bad
    }
}

pub(crate) fn hash_password(password: &str, cost: u32) -> Result<String, String> {
    bcrypt::hash(password, cost).map_err(|error| error.to_string())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

pub(crate) fn should_proxy(proxy_enabled: bool, local_accounts: &[u32], aid: u32) -> bool {
    proxy_enabled && !local_accounts.contains(&aid)
}

pub(crate) fn account_refuse_code(state: i32, unban_time: i32, now_secs: i64) -> Option<u8> {
    (state != 0 || i64::from(unban_time) > now_secs).then_some(REFUSE_ACCOUNT_BANNED)
}

pub(crate) fn public_ip_wire(server: &Server) -> u32 {
    ipv4_to_wire(&server.configuration.server.public_ip).unwrap_or(LOOPBACK_WIRE)
}

pub(crate) fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub(crate) fn peer_ip(socket: &RwLock<TcpStream>) -> Option<IpAddr> {
    socket.read().ok()?.peer_addr().ok().map(|addr| addr.ip())
}

pub(crate) fn handle_login(server: Arc<Server>, context: Request) {
    let packet_ca_login = cast!(context.packet(), PacketCaLogin);
    info!("packetver {}", packet_ca_login.version);
    let Some(ip) = peer_ip(&context.socket()) else {
        refuse_login(&server, &context, REFUSE_TEMPORARILY_BLOCKED);
        return;
    };
    if server.with_login_throttle(|throttle| throttle.is_blocked(ip, now_ms())) {
        refuse_login(&server, &context, REFUSE_TEMPORARILY_BLOCKED);
        return;
    }
    let username = c_string(&packet_ca_login.id);
    let password = c_string(&packet_ca_login.passwd);

    let login_row = match server.runtime().block_on(server.repository.find_login(username)) {
        Ok(row) => row,
        Err(error) => {
            error!("Login lookup failed: {:?}", error);
            refuse_login(&server, &context, REFUSE_BAD_CREDENTIALS);
            return;
        }
    };
    let verified = match login_row {
        Some(row) => match verify_password(&row.user_pass, &password) {
            PasswordCheck::Bad => None,
            check => Some((row, check)),
        },
        None => {
            let _ = bcrypt::verify(&password, DUMMY_BCRYPT_HASH);
            None
        }
    };
    let Some((row, check)) = verified else {
        server.with_login_throttle(|throttle| throttle.record_failure(ip, now_ms()));
        refuse_login(&server, &context, REFUSE_BAD_CREDENTIALS);
        return;
    };
    let now_secs = (now_ms() / 1000) as i64;
    if let Some(code) = account_refuse_code(row.state, row.unban_time, now_secs) {
        refuse_login(&server, &context, code);
        return;
    }
    if check == PasswordCheck::OkNeedsRehash {
        upgrade_password_hash(&server, row.account_id, &password);
    }
    server.with_login_throttle(|throttle| throttle.record_success(ip));

    if should_proxy(
        server.configuration.proxy.enabled,
        &server.configuration.server.accounts,
        row.account_id,
    ) {
        match proxy_login(&server, context.packet()) {
            Ok(raw) => {
                socket_send_raw!(context, raw);
            }
            Err(error) => {
                error!("Proxy login failed: {}", error);
                refuse_login(&server, &context, REFUSE_TEMPORARILY_BLOCKED);
            }
        }
        return;
    }
    let mut rng = rand::thread_rng();
    let auth_code = rng.gen::<i32>();
    let user_level = rng.gen::<u32>();
    // TODO: packetver find solution to allow client to set packetver
    let new_user_session = Session::create_empty(row.account_id, auth_code, user_level, row.group_id, packet_ca_login.version);
    server.state().unbind_account_connections(row.account_id);
    server.state().add_session(row.account_id, Arc::new(new_user_session));
    let mut res = accept_login_packet(&server, row.account_id, auth_code, user_level);
    socket_send!(context, res);
}

fn upgrade_password_hash(server: &Server, account_id: u32, password: &str) {
    match hash_password(password, server.configuration.login.bcrypt_cost) {
        Ok(hash) => {
            if let Err(error) = server.runtime().block_on(server.repository.update_password_hash(account_id, hash)) {
                error!("Could not upgrade password hash of account {}: {:?}", account_id, error);
            }
        }
        Err(error) => error!("Could not hash password of account {}: {}", account_id, error),
    }
}

fn c_string(chars: &[char]) -> String {
    chars.iter().take_while(|c| **c != '\0').collect()
}

fn accept_login_packet(server: &Server, account_id: u32, auth_code: i32, user_level: u32) -> Box<dyn Packet> {
    let packetver = GlobalConfigService::instance().packetver();
    let mut name_chars = [0 as char; 20];
    "Rust ragnarok".chars().enumerate().for_each(|(i, c)| name_chars[i] = c);
    if server.packetver() < 20170315 {
        let mut ac_accept_login = PacketAcAcceptLogin::new(packetver);
        ac_accept_login
            .set_packet_length((PacketAcAcceptLogin::base_len(server.packetver()) + ServerAddr::base_len(server.packetver())) as i16);
        ac_accept_login.set_aid(account_id);
        ac_accept_login.set_auth_code(auth_code);
        ac_accept_login.set_user_level(user_level);
        ac_accept_login.set_sex(1);
        let mut server_addr = ServerAddr::new(packetver);
        server_addr.set_ip(public_ip_wire(server));
        server_addr.set_port(server.configuration.server.port as i16);
        server_addr.set_name(name_chars);
        ac_accept_login.set_server_list(vec![server_addr]);
        ac_accept_login.fill_raw();
        Box::new(ac_accept_login)
    } else {
        let mut ac_accept_login2 = PacketAcAcceptLoginWithTwitter::new(packetver);
        ac_accept_login2.set_packet_length(
            (PacketAcAcceptLoginWithTwitter::base_len(server.packetver()) + ServerAddr2::base_len(server.packetver())) as i16,
        );
        ac_accept_login2.set_aid(account_id);
        ac_accept_login2.set_auth_code(auth_code);
        ac_accept_login2.set_user_level(user_level);
        ac_accept_login2.set_sex(1);
        let mut server_addr = ServerAddr2::new(packetver);
        server_addr.set_ip(public_ip_wire(server));
        server_addr.set_port(server.configuration.server.port as i16);
        server_addr.set_name(name_chars);
        ac_accept_login2.set_server_list(vec![server_addr]);
        ac_accept_login2.fill_raw();
        Box::new(ac_accept_login2)
    }
}

fn refuse_login(server: &Server, context: &Request, code: u8) {
    let packetver = GlobalConfigService::instance().packetver();
    let mut packet: Box<dyn Packet> = if server.packetver() >= 20180627 {
        let mut refuse = PacketAcRefuseLoginIntCodeNewer::new(packetver);
        refuse.set_error_code(code.into());
        refuse.fill_raw();
        Box::new(refuse)
    } else if server.packetver() > 20101123 {
        let mut refuse = PacketAcRefuseLoginIntCode::new(packetver);
        refuse.set_error_code(code.into());
        refuse.fill_raw();
        Box::new(refuse)
    } else {
        let mut refuse = PacketAcRefuseLogin::new(packetver);
        refuse.set_error_code(code);
        refuse.fill_raw();
        Box::new(refuse)
    };
    socket_send!(context, packet);
}

fn proxy_login(server: &Server, packet: &dyn Packet) -> Result<Vec<u8>, String> {
    let proxy = &server.configuration.proxy;
    let target = format!("{}:{}", proxy.remote_login_server_ip, proxy.remote_login_server_port);
    let address = target
        .to_socket_addrs()
        .map_err(|error| format!("Could not resolve {target}: {error}"))?
        .next()
        .ok_or_else(|| format!("No address for {target}"))?;
    let mut remote =
        TcpStream::connect_timeout(&address, PROXY_TIMEOUT).map_err(|error| format!("Could not connect to {target}: {error}"))?;
    remote.set_read_timeout(Some(PROXY_TIMEOUT)).map_err(|error| error.to_string())?;
    remote.set_write_timeout(Some(PROXY_TIMEOUT)).map_err(|error| error.to_string())?;
    remote.write_all(packet.raw()).map_err(|error| error.to_string())?;
    remote.flush().map_err(|error| error.to_string())?;

    let mut buffer = [0; 2048];
    let bytes_read = remote.read(&mut buffer).map_err(|error| error.to_string())?;
    if bytes_read == 0 {
        return Err("Remote login server closed the connection".to_string());
    }
    let mut response = catch_unwind(AssertUnwindSafe(|| parse(&buffer[..bytes_read], server.packetver())))
        .map_err(|_| "Remote login server sent an unparsable packet".to_string())?;
    let local_char_port = proxy.local_char_server_port as i16;
    if let Some(accept) = response.as_any_mut().downcast_mut::<PacketAcAcceptLoginWithTwitter>() {
        accept
            .server_list
            .first_mut()
            .ok_or("Remote login accept has no server")?
            .set_port(local_char_port);
        accept.fill_raw();
        return Ok(accept.raw().to_vec());
    }
    if let Some(accept) = response.as_any_mut().downcast_mut::<PacketAcAcceptLogin>() {
        accept
            .server_list
            .first_mut()
            .ok_or("Remote login accept has no server")?
            .set_port(local_char_port);
        accept.fill_raw();
        return Ok(accept.raw().to_vec());
    }
    Err("Remote login server did not accept the login".to_string())
}
