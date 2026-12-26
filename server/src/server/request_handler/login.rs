use std::collections::HashMap;
use std::hash::Hash;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use configuration::configuration::{Config, NetLimits};

use packets::framing::{FrameLen, frame_len};
use packets::packets::{Packet, PacketAcAcceptLogin, PacketAcRefuseLogin, PacketCaLogin, ServerAddr};
use packets::{Direction, parse_server_packet};
use rand::Rng;

use crate::server::Server;
use crate::server::model::connection::Connection;
use crate::server::model::request::Request;
use crate::server::model::session::Session;

pub(crate) fn handle_login(server: Arc<Server>, context: Request) {
    let packet_ca_login = cast!(context.packet(), PacketCaLogin);
    let username = field_to_string(&packet_ca_login.id);
    let ip = context.connection().peer_addr().ip();
    let limits = &server.configuration.server.network;
    let allowed = {
        let mut throttle = LOGIN_THROTTLE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        throttle.configure(limits);
        throttle.check(&username, ip, Instant::now())
    };
    if !allowed {
        warn!("Login throttled for {ip}");
        socket_send!(context, throttled_login_packet());
        return;
    }
    let (mut res, group_id) = server
        .runtime()
        .block_on(async { authenticate(server.as_ref(), packet_ca_login).await });
    let accepted = res
        .as_any()
        .downcast_ref::<PacketAcAcceptLogin>()
        .map(|accept| (accept.aid, accept.auth_code, accept.user_level));
    {
        let mut throttle = LOGIN_THROTTLE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if accepted.is_some() {
            throttle.record_success(&username);
        } else {
            throttle.record_failure(&username, ip, Instant::now());
        }
    }
    if let Some((account_id, auth_code, user_level)) = accepted {
        // With the proxy enabled only the listed accounts are served here, the others go to the remote server
        if should_proxy_login(&server.configuration, account_id) {
            proxy_login_to(server.as_ref(), context.packet(), context.connection());
            return;
        }
        let new_user_session = Session::create_empty(account_id, auth_code, user_level, group_id);
        server.add_session(Arc::new(new_user_session));
    }
    socket_send!(context, res);
}

fn field_to_string(chars: &[char]) -> String {
    chars.iter().take_while(|c| **c != '\0').collect()
}

pub async fn authenticate(server: &Server, packet: &PacketCaLogin) -> (Box<dyn Packet>, i16) {
    let mut rng = rand::thread_rng();
    let username = field_to_string(&packet.id);
    let password = field_to_string(&packet.passwd);
    let row_result = server.repository.login(username, password).await;
    if row_result.is_ok() {
        let account = row_result.unwrap();
        let account_id = account.account_id;
        let mut ac_accept_login = PacketAcAcceptLogin::new();
        ac_accept_login.set_aid(account_id);
        ac_accept_login.set_auth_code(rng.r#gen::<i32>());
        ac_accept_login.set_user_level(rng.r#gen::<u32>());
        ac_accept_login.set_sex(1);
        let mut server_addr = ServerAddr::new();
        server_addr.set_ip(16777343); // 7F 00 00 01 -> to little endian -> 01 00 00 7F
        server_addr.set_port(server.configuration.server.port as i16);
        let mut name_chars = [0 as char; 20];
        "Rust ragnarok".chars().enumerate().for_each(|(i, c)| name_chars[i] = c);
        server_addr.set_name(name_chars);
        ac_accept_login.set_server_list(vec![server_addr]);
        ac_accept_login.fill_raw();
        return (Box::new(ac_accept_login), account.group_id);
    }
    let option = row_result.err().unwrap();
    if let Some(db_error) = option.as_database_error() {
        error!("{:?}", db_error);
    } else {
        error!("{:?}", option);
    }
    (refuse_login_packet(), 0)
}

pub(crate) fn refuse_login_packet() -> Box<dyn Packet> {
    let mut refuse = PacketAcRefuseLogin::new();
    refuse.set_error_code(1);
    refuse.fill_raw();
    Box::new(refuse)
}

pub(crate) fn throttled_login_packet() -> Box<dyn Packet> {
    let mut refuse = PacketAcRefuseLogin::new();
    refuse.set_error_code(3);
    refuse.fill_raw();
    Box::new(refuse)
}

const MAX_THROTTLE_KEYS: usize = 65_536;

static LOGIN_THROTTLE: LazyLock<Mutex<LoginThrottle>> = LazyLock::new(|| Mutex::new(LoginThrottle::new(&NetLimits::default())));

pub(crate) struct LoginThrottle {
    max_per_account: u32,
    max_per_ip: u32,
    window: Duration,
    accounts: HashMap<String, (u32, Instant)>,
    ips: HashMap<IpAddr, (u32, Instant)>,
}

impl LoginThrottle {
    pub(crate) fn new(limits: &NetLimits) -> Self {
        let mut throttle = Self {
            max_per_account: 0,
            max_per_ip: 0,
            window: Duration::ZERO,
            accounts: HashMap::new(),
            ips: HashMap::new(),
        };
        throttle.configure(limits);
        throttle
    }

    pub(crate) fn configure(&mut self, limits: &NetLimits) {
        self.max_per_account = limits.login_max_failures_per_account;
        self.max_per_ip = limits.login_max_failures_per_ip;
        self.window = Duration::from_millis(limits.login_failure_window_ms);
    }

    pub(crate) fn check(&self, username: &str, ip: IpAddr, now: Instant) -> bool {
        if Self::exceeded(self.accounts.get(username), self.max_per_account, self.window, now) {
            return false;
        }
        ip.is_loopback() || !Self::exceeded(self.ips.get(&ip), self.max_per_ip, self.window, now)
    }

    pub(crate) fn record_failure(&mut self, username: &str, ip: IpAddr, now: Instant) {
        Self::bump(&mut self.accounts, username.to_string(), self.window, now);
        if !ip.is_loopback() {
            Self::bump(&mut self.ips, ip, self.window, now);
        }
    }

    pub(crate) fn record_success(&mut self, username: &str) {
        self.accounts.remove(username);
    }

    #[cfg(test)]
    pub(crate) fn account_entries(&self) -> usize {
        self.accounts.len()
    }

    fn exceeded(entry: Option<&(u32, Instant)>, max: u32, window: Duration, now: Instant) -> bool {
        entry.is_some_and(|(count, first)| *count >= max && now.saturating_duration_since(*first) < window)
    }

    fn bump<K: Eq + Hash>(map: &mut HashMap<K, (u32, Instant)>, key: K, window: Duration, now: Instant) {
        if let Some(entry) = map.get_mut(&key) {
            if now.saturating_duration_since(entry.1) >= window {
                *entry = (1, now);
            } else {
                entry.0 = entry.0.saturating_add(1);
            }
            return;
        }
        if map.len() >= MAX_THROTTLE_KEYS {
            map.retain(|_, (_, first)| now.saturating_duration_since(*first) < window);
            if map.len() >= MAX_THROTTLE_KEYS {
                warn!("Login throttle table is full, not tracking a new key");
                return;
            }
        }
        map.insert(key, (1, now));
    }
}

pub(crate) fn should_proxy_login(config: &Config, account_id: u32) -> bool {
    config.proxy.enabled && !config.server.accounts.contains(&account_id)
}

pub(crate) fn proxy_login_to(server: &Server, packet: &dyn Packet, connection: &Arc<Connection>) {
    let response = match request_remote_login(server, packet) {
        Ok(response) => response,
        Err(reason) => {
            warn!("Proxy login failed: {}", reason);
            refuse_login_packet().raw().clone()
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
        match frame_len(&received, Direction::ServerToClient) {
            FrameLen::Known(len) if received.len() >= len => break len,
            FrameLen::Unusable => return Err(format!("{target} sent an unknown packet")),
            _ if received.len() > PROXY_MAX_RESPONSE_LEN => return Err(format!("{target} sent an oversized response")),
            _ => {}
        }
    };
    let mut response =
        parse_server_packet(&received[..frame_end]).map_err(|error| format!("{target} sent a malformed packet: {error:?}"))?;
    let local_char_server_port = proxy.local_char_server_port as i16;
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
