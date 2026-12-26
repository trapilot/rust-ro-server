use std::net::{IpAddr, SocketAddr, TcpStream};
use std::str::FromStr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use configuration::configuration::ProxyConfig;
use packets::packets::{Packet, PacketChSendMapInfo, PacketHcNotifyZoneSvr, ZServerAddr};

use crate::proxy::{PacketHandler, Proxy};

#[derive(Clone)]
pub struct CharProxy {}

impl CharProxy {
    pub(crate) fn new(config: &ProxyConfig) -> Result<Proxy<CharProxy>, String> {
        let remote_ip = IpAddr::from_str(&config.remote_char_server_ip)
            .map_err(|error| format!("invalid remote_char_server_ip '{}': {error}", config.remote_char_server_ip))?;
        Ok(Proxy {
            name: "Char".to_string(),
            local_port: config.local_char_server_port,
            target: SocketAddr::new(remote_ip, config.remote_char_server_port),
            specific_proxy: CharProxy {},
            is_alive: Arc::new(AtomicBool::new(true)),
        })
    }
}
impl PacketHandler for CharProxy {
    fn handle_packet(&self, _tcp_stream: Arc<Mutex<TcpStream>>, packet: &mut dyn Packet) {
        if packet.as_any().downcast_ref::<PacketChSendMapInfo>().is_some() {
            let packet_send_map_info = packet.as_any_mut().downcast_mut::<PacketChSendMapInfo>().unwrap();
            packet_send_map_info.set_map_server_port(6124);
            packet_send_map_info.fill_raw();
        }
        if packet.as_any().downcast_ref::<PacketHcNotifyZoneSvr>().is_some() {
            let packet_send_map_info = packet.as_any_mut().downcast_mut::<PacketHcNotifyZoneSvr>().unwrap();
            let mut addr = ZServerAddr::new();
            addr.set_ip(16777343);
            addr.set_port(6124);
            packet_send_map_info.set_addr(addr);
            packet_send_map_info.fill_raw();
        }
    }
}
