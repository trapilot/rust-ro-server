use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, RwLock};
use std::thread::spawn;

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

pub(crate) fn handle_login(server: Arc<Server>, context: Request) {
    let packet_ca_login = cast!(context.packet(), PacketCaLogin);
    let mut res = server
        .runtime()
        .block_on(async { authenticate(server.as_ref(), packet_ca_login).await });
    info!("packetver {}", packet_ca_login.version);
    if res.as_any().downcast_ref::<PacketAcAcceptLoginWithTwitter>().is_some() {
        let packet_response = res.as_any().downcast_ref::<PacketAcAcceptLoginWithTwitter>().unwrap();
        // Currently only handle this account to be able to still use proxy in other
        // accounts
        if !server.configuration.server.accounts.contains(&packet_response.aid) {
            proxy_login(server.clone(), context.packet(), context.socket());
            return;
        }
        let new_user_session = Session::create_empty(
            packet_response.aid,
            packet_response.auth_code,
            packet_response.user_level,
            0,
            packet_ca_login.version,
        ); // TODO: packetver find solution to allow client to set packetver
        let mut sessions_guard = write_lock!(server.state().sessions());
        sessions_guard.insert(packet_response.aid, Arc::new(new_user_session));
        socket_send!(context, res);
    } else if res.as_any().downcast_ref::<PacketAcAcceptLogin>().is_some() {
        let packet_response = res.as_any().downcast_ref::<PacketAcAcceptLogin>().unwrap();
        // Currently only handle this account to be able to still use proxy in other
        // accounts
        if !server.configuration.server.accounts.contains(&packet_response.aid) {
            proxy_login(server.clone(), context.packet(), context.socket());
            return;
        }
        let new_user_session = Session::create_empty(
            packet_response.aid,
            packet_response.auth_code,
            packet_response.user_level,
            0,
            packet_ca_login.version,
        ); // TODO: packetver find solution to allow client to set packetver
        server.state().add_session(packet_response.aid, Arc::new(new_user_session));
        socket_send!(context, res);
    } else {
        socket_send!(context, res);
    }
}

pub async fn authenticate(server: &Server, packet: &PacketCaLogin) -> Box<dyn Packet> {
    let mut rng = rand::thread_rng();
    let mut username = String::new();
    let mut password = String::new();
    for c in packet.id {
        if c == 0 as char {
            break;
        } else {
            username.push(c)
        }
    }
    for c in packet.passwd {
        if c == 0 as char {
            break;
        } else {
            password.push(c)
        }
    }
    let row_result = server.repository.login(username, password).await;
    let option = match row_result {
        Ok(account_id) => {
            if server.packetver() < 20170315 {
                let mut ac_accept_login = PacketAcAcceptLogin::new(GlobalConfigService::instance().packetver());
                ac_accept_login.set_packet_length(
                    (PacketAcAcceptLogin::base_len(server.packetver()) + ServerAddr::base_len(server.packetver())) as i16,
                );
                ac_accept_login.set_aid(account_id);
                ac_accept_login.set_auth_code(rng.gen::<i32>());
                ac_accept_login.set_user_level(rng.gen::<u32>());
                ac_accept_login.set_sex(1);
                let mut server_addr = ServerAddr::new(GlobalConfigService::instance().packetver());
                server_addr.set_ip(16777343); // 7F 00 00 01 -> to little endian -> 01 00 00 7F
                server_addr.set_port(server.configuration.server.port as i16);
                let mut name_chars = [0 as char; 20];
                "Rust ragnarok".chars().enumerate().for_each(|(i, c)| name_chars[i] = c);
                server_addr.set_name(name_chars);
                ac_accept_login.set_server_list(vec![server_addr]);
                ac_accept_login.fill_raw();
                return Box::new(ac_accept_login);
            } else {
                let mut ac_accept_login2 = PacketAcAcceptLoginWithTwitter::new(GlobalConfigService::instance().packetver());
                ac_accept_login2.set_packet_length(
                    (PacketAcAcceptLoginWithTwitter::base_len(server.packetver()) + ServerAddr2::base_len(server.packetver())) as i16,
                );
                ac_accept_login2.set_aid(account_id);
                ac_accept_login2.set_auth_code(rng.gen::<i32>());
                ac_accept_login2.set_user_level(rng.gen::<u32>());
                ac_accept_login2.set_sex(1);
                let mut server_addr = ServerAddr2::new(GlobalConfigService::instance().packetver());
                server_addr.set_ip(16777343); // 7F 00 00 01 -> to little endian -> 01 00 00 7F
                server_addr.set_port(server.configuration.server.port as i16);
                let mut name_chars = [0 as char; 20];
                "Rust ragnarok".chars().enumerate().for_each(|(i, c)| name_chars[i] = c);
                server_addr.set_name(name_chars);
                ac_accept_login2.set_server_list(vec![server_addr]);
                ac_accept_login2.fill_raw();
                return Box::new(ac_accept_login2);
            }
        }
        Err(error) => error,
    };
    if let Some(db_error) = option.as_database_error() {
        error!("{:?}", db_error);
    } else {
        error!("{:?}", option);
    }
    let refuse_login_packet: Box<dyn Packet>;
    if server.packetver() >= 20180627 {
        let mut refuse_login_packet3 = PacketAcRefuseLoginIntCodeNewer::new(GlobalConfigService::instance().packetver());
        refuse_login_packet3.set_error_code(1);
        refuse_login_packet3.fill_raw();
        refuse_login_packet = Box::new(refuse_login_packet3);
    } else if server.packetver() > 20101123 {
        let mut refuse_login_packet2 = PacketAcRefuseLoginIntCode::new(GlobalConfigService::instance().packetver());
        refuse_login_packet2.set_error_code(1);
        refuse_login_packet2.fill_raw();
        refuse_login_packet = Box::new(refuse_login_packet2);
    } else {
        let mut refuse_login_packet1 = PacketAcRefuseLogin::new(GlobalConfigService::instance().packetver());
        refuse_login_packet1.set_error_code(1);
        refuse_login_packet1.fill_raw();
        refuse_login_packet = Box::new(refuse_login_packet1);
    }
    refuse_login_packet
}

fn proxy_login(server: Arc<Server>, packet: &dyn Packet, tcp_stream: Arc<RwLock<TcpStream>>) {
    let target = format!(
        "{}:{}",
        server.configuration.proxy.remote_login_server_ip, server.configuration.proxy.remote_login_server_port
    );
    let mut remote_login_server = TcpStream::connect(target.clone())
        .map_err(|error| format!("Could not establish connection to {target}: {error}"))
        .unwrap();
    let mut remote_login_server_clone = remote_login_server.try_clone().unwrap();
    let handle = spawn(move || {
        let mut buffer = [0; 2048];
        loop {
            if let Ok(bytes_read) = remote_login_server_clone.read(&mut buffer) {
                // no more data
                if bytes_read == 0 {
                    remote_login_server_clone
                        .shutdown(Shutdown::Both)
                        .expect("Unable to shutdown remote login server socket");
                    break;
                }
                let mut packet = parse(&buffer[..bytes_read], server.packetver());
                if packet.as_any().downcast_ref::<PacketAcAcceptLoginWithTwitter>().is_some() {
                    let packet_accept_login2 = packet.as_any_mut().downcast_mut::<PacketAcAcceptLoginWithTwitter>().unwrap();
                    let server_char = packet_accept_login2.server_list.get_mut(0).unwrap();
                    server_char.set_port(server.configuration.proxy.local_char_server_port as i16);
                    packet_accept_login2.fill_raw();
                    let mut tcp_stream_guard = tcp_stream.write().unwrap();
                    debug!("Login Respond with: {:02X?}", packet_accept_login2.raw());
                    tcp_stream_guard.write_all(packet_accept_login2.raw()).unwrap();
                    tcp_stream_guard.flush().unwrap();
                    break;
                } else if packet.as_any().downcast_ref::<PacketAcAcceptLogin>().is_some() {
                    let packet_accept_login = packet.as_any_mut().downcast_mut::<PacketAcAcceptLogin>().unwrap();
                    let server_char = packet_accept_login.server_list.get_mut(0).unwrap();
                    server_char.set_port(server.configuration.proxy.local_char_server_port as i16);
                    packet_accept_login.fill_raw();
                    let mut tcp_stream_guard = tcp_stream.write().unwrap();
                    debug!("Login Respond with: {:02X?}", packet_accept_login.raw());
                    tcp_stream_guard.write_all(packet_accept_login.raw()).unwrap();
                    tcp_stream_guard.flush().unwrap();
                    break;
                } else {
                    panic!("Received packet is not PacketAcAcceptLoginWithTwitter");
                }
            }
        }
    });
    remote_login_server
        .write_all(packet.raw())
        .expect("Failed to write packet for remote login server");
    remote_login_server.flush().expect("Failed to flush packet for remote login server");
    handle.join().expect("Failed to await login request proxy");
}
