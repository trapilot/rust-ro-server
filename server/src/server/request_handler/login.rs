use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use packets::framing::{FrameLen, frame_len};
use packets::packets::{
    Packet, PacketAcAcceptLogin, PacketAcAcceptLogin2, PacketAcRefuseLogin, PacketAcRefuseLoginR2, PacketAcRefuseLoginR3, PacketCaLogin,
    ServerAddr, ServerAddr2,
};
use packets::packets_parser::parse;
use rand::Rng;

use crate::server::Server;
use crate::server::model::connection::Connection;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::service::global_config_service::GlobalConfigService;

pub(crate) fn handle_login(server: Arc<Server>, context: Request) {
    let packet_ca_login = cast!(context.packet(), PacketCaLogin);
    let mut res = server
        .runtime()
        .block_on(async { authenticate(server.as_ref(), packet_ca_login).await });
    info!("packetver {}", packet_ca_login.version);
    let accepted = if let Some(accept) = res.as_any().downcast_ref::<PacketAcAcceptLogin2>() {
        Some((accept.aid, accept.auth_code, accept.user_level))
    } else {
        res.as_any()
            .downcast_ref::<PacketAcAcceptLogin>()
            .map(|accept| (accept.aid, accept.auth_code, accept.user_level))
    };
    if let Some((account_id, auth_code, user_level)) = accepted {
        // Currently only handle this account to be able to still use proxy in other
        // accounts
        if !server.configuration.server.accounts.contains(&account_id) {
            proxy_login_to(server.as_ref(), context.packet(), context.connection());
            return;
        }
        let new_user_session = Session::create_empty(account_id, auth_code, user_level, packet_ca_login.version); // TODO: packetver find solution to allow client to set packetver
        server.state().add_session(Arc::new(new_user_session));
    }
    socket_send!(context, res);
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
    if row_result.is_ok() {
        let account_id = row_result.unwrap();
        if server.packetver() < 20170315 {
            let mut ac_accept_login = PacketAcAcceptLogin::new(GlobalConfigService::instance().packetver());
            ac_accept_login
                .set_packet_length((PacketAcAcceptLogin::base_len(server.packetver()) + ServerAddr::base_len(server.packetver())) as i16);
            ac_accept_login.set_aid(account_id);
            ac_accept_login.set_auth_code(rng.r#gen::<i32>());
            ac_accept_login.set_user_level(rng.r#gen::<u32>());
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
            let mut ac_accept_login2 = PacketAcAcceptLogin2::new(GlobalConfigService::instance().packetver());
            ac_accept_login2
                .set_packet_length((PacketAcAcceptLogin2::base_len(server.packetver()) + ServerAddr2::base_len(server.packetver())) as i16);
            ac_accept_login2.set_aid(account_id);
            ac_accept_login2.set_auth_code(rng.r#gen::<i32>());
            ac_accept_login2.set_user_level(rng.r#gen::<u32>());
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
    let option = row_result.err().unwrap();
    if let Some(db_error) = option.as_database_error() {
        error!("{:?}", db_error);
    } else {
        error!("{:?}", option);
    }
    refuse_login_packet(server.packetver())
}

pub(crate) fn refuse_login_packet(packetver: u32) -> Box<dyn Packet> {
    let mut refuse: Box<dyn Packet> = if packetver >= 20180627 {
        let mut refuse = PacketAcRefuseLoginR3::new(packetver);
        refuse.set_error_code(1);
        Box::new(refuse)
    } else if packetver > 20101123 {
        let mut refuse = PacketAcRefuseLoginR2::new(packetver);
        refuse.set_error_code(1);
        Box::new(refuse)
    } else {
        let mut refuse = PacketAcRefuseLogin::new(packetver);
        refuse.set_error_code(1);
        Box::new(refuse)
    };
    refuse.fill_raw();
    refuse
}

pub(crate) fn proxy_login_to(server: &Server, packet: &dyn Packet, connection: &Arc<Connection>) {
    let response = match request_remote_login(server, packet) {
        Ok(response) => response,
        Err(reason) => {
            warn!("Proxy login failed: {}", reason);
            refuse_login_packet(server.packetver()).raw().clone()
        }
    };
    debug!("Login Respond with: {:02X?}", response);
    connection.send(response);
}

fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

fn request_remote_login(server: &Server, packet: &dyn Packet) -> Result<Vec<u8>, String> {
    let proxy = &server.configuration.proxy;
    if proxy.remote_login_server_port == server.configuration.server.port && is_local_host(&proxy.remote_login_server_ip) {
        return Err("remote login server is this server".to_string());
    }
    let target = format!("{}:{}", proxy.remote_login_server_ip, proxy.remote_login_server_port);
    let address = target
        .to_socket_addrs()
        .map_err(|error| format!("Could not resolve {target}: {error}"))?
        .next()
        .ok_or_else(|| format!("No address for {target}"))?;
    let mut remote =
        TcpStream::connect_timeout(&address, PROXY_CONNECT_TIMEOUT).map_err(|error| format!("Could not connect to {target}: {error}"))?;
    remote
        .set_read_timeout(Some(PROXY_READ_TIMEOUT))
        .and_then(|_| remote.set_write_timeout(Some(PROXY_CONNECT_TIMEOUT)))
        .map_err(|error| format!("Could not configure socket to {target}: {error}"))?;
    remote
        .write_all(packet.raw())
        .and_then(|_| remote.flush())
        .map_err(|error| format!("Could not send login request to {target}: {error}"))?;

    let packetver = server.packetver();
    let mut received = Vec::new();
    let mut chunk = [0u8; 2048];
    let frame_end = loop {
        let read = remote
            .read(&mut chunk)
            .map_err(|error| format!("Could not read login response from {target}: {error}"))?;
        if read == 0 {
            return Err(format!("{target} closed the connection before answering"));
        }
        received.extend_from_slice(&chunk[..read]);
        match frame_len(&received, packetver) {
            FrameLen::Known(len) if received.len() >= len => break len,
            FrameLen::Unusable => return Err(format!("{target} sent an unknown packet")),
            _ if received.len() > PROXY_MAX_RESPONSE_LEN => return Err(format!("{target} sent an oversized response")),
            _ => {}
        }
    };
    let mut response = catch_unwind(AssertUnwindSafe(|| parse(&received[..frame_end], packetver)))
        .map_err(|_| format!("{target} sent a malformed packet"))?;
    let local_char_server_port = proxy.local_char_server_port as i16;
    if let Some(accept) = response.as_any_mut().downcast_mut::<PacketAcAcceptLogin2>() {
        accept
            .server_list
            .get_mut(0)
            .ok_or_else(|| format!("{target} sent no char server"))?
            .set_port(local_char_server_port);
        accept.fill_raw();
        return Ok(accept.raw().clone());
    }
    if let Some(accept) = response.as_any_mut().downcast_mut::<PacketAcAcceptLogin>() {
        accept
            .server_list
            .get_mut(0)
            .ok_or_else(|| format!("{target} sent no char server"))?
            .set_port(local_char_server_port);
        accept.fill_raw();
        return Ok(accept.raw().clone());
    }
    Err(format!(
        "{target} answered with {} instead of an accepted login",
        response.name()
    ))
}

const PROXY_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PROXY_READ_TIMEOUT: Duration = Duration::from_secs(10);
const PROXY_MAX_RESPONSE_LEN: usize = 8192;
