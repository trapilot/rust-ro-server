use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, spawn};
use std::thread;

use configuration::configuration::ProxyConfig;
use packets::packets::Packet;
use packets::parse_server_packet;
use tokio::runtime::Runtime;

use crate::proxy::char::CharProxy;
use crate::proxy::map::MapProxy;
use crate::util::packet::{PacketDirection, debug_packets};

pub mod char;
pub mod map;

#[derive(Clone)]
pub struct Proxy<T: PacketHandler + Clone + Send> {
    pub name: String,
    pub local_port: u16,
    pub target: SocketAddr,
    pub specific_proxy: T,
    pub is_alive: Arc<AtomicBool>,
}

pub trait PacketHandler {
    fn handle_packet(&self, tcp_stream: Arc<Mutex<TcpStream>>, packet: &mut dyn Packet);
}

pub struct Proxies {
    running: Vec<RunningProxy>,
}

struct RunningProxy {
    stop: Box<dyn Fn() + Send + Sync>,
    _handle: JoinHandle<()>,
}

impl Proxies {
    pub fn start(config: &ProxyConfig) -> Proxies {
        let mut running = Vec::new();
        if !config.enabled {
            return Proxies { running };
        }
        let char_proxy = CharProxy::new(config).and_then(|proxy| RunningProxy::spawn(proxy));
        let map_proxy = MapProxy::new(config).and_then(|proxy| RunningProxy::spawn(proxy));
        for (name, result) in [("Char", char_proxy), ("Map", map_proxy)] {
            match result {
                Ok(proxy) => running.push(proxy),
                Err(reason) => error!("Proxy {name} not started: {reason}"),
            }
        }
        Proxies { running }
    }

    pub fn running(&self) -> usize {
        self.running.len()
    }

    pub fn shutdown(&self) {
        self.running.iter().for_each(|proxy| (proxy.stop)());
    }
}

impl RunningProxy {
    fn spawn<T: 'static + PacketHandler + Clone + Send + Sync>(proxy: Proxy<T>) -> Result<RunningProxy, String> {
        let handle = proxy.proxy()?;
        Ok(RunningProxy {
            stop: Box::new(move || proxy.shutdown()),
            _handle: handle,
        })
    }
}

impl<T: 'static + PacketHandler + Clone + Send + Sync> Proxy<T> {
    pub fn proxy(&self) -> Result<JoinHandle<()>, String> {
        let listener = TcpListener::bind(("0.0.0.0", self.local_port))
            .map_err(|error| format!("could not bind port {}: {error}", self.local_port))?;
        let immutable_self_ref = Arc::new(self.clone()); // make An Arc of self to be able to share it with other threads
        let server_ref = immutable_self_ref.clone(); // cloning the ref to use in thread below
        Ok(spawn(move || {
            info!(
                "Start proxy for {} proxy, {}:{}",
                server_ref.name,
                server_ref.local_port,
                server_ref.target.port()
            );
            for tcp_stream in listener.incoming() {
                if !server_ref.is_alive() {
                    break;
                }
                let tcp_stream = match tcp_stream {
                    Ok(tcp_stream) => tcp_stream,
                    Err(error) => {
                        warn!("Proxy {} could not accept a connection: {error}", server_ref.name);
                        continue;
                    }
                };
                let server_ref = immutable_self_ref.clone(); // cloning the ref to use in thread below
                // Receive new connection, starting new thread
                spawn(move || {
                    // Use Arc to be able to share reference across thread.
                    // Arc are immutable, use a mutex to be able to mutate arc value.
                    server_ref.proxy_connection(tcp_stream);
                });
            }
            info!("shutdown proxy for {}", server_ref.name);
        }))
    }

    pub fn shutdown(&self) {
        self.is_alive.store(false, SeqCst);
        TcpStream::connect(format!("127.0.0.1:{}", self.local_port))
            .map(|mut stream| stream.flush())
            .ok();
    }

    pub fn is_alive(&self) -> bool {
        self.is_alive.load(SeqCst)
    }

    fn proxy_connection(&self, incoming_stream: TcpStream) {
        let mut forward_thread_incoming = incoming_stream.try_clone().unwrap();
        debug!(
            "Client connected from: {:#?} to {:#?}",
            incoming_stream.peer_addr().unwrap(),
            incoming_stream.local_addr().unwrap()
        );

        let mut forward_thread_outgoing = match TcpStream::connect(self.target) {
            Ok(stream) => stream,
            Err(error) => {
                warn!("Proxy {} could not connect to {}: {error}", self.name, self.target);
                return;
            }
        };

        let mut backward_thread_incoming_clone = incoming_stream.try_clone().expect("Unable to clone incoming tcp stream for proxy");
        let mut backward_thread_outgoing_clone = forward_thread_outgoing
            .try_clone()
            .expect("Unable to clone outgoing tcp stream for proxy");
        let mut server_copy_forward_thread = self.clone();
        let mut server_copy_backward_thread = self.clone();
        // Pipe for- and backward asynchronously
        let forward = thread::Builder::new()
            .name(format!("{}-{}", self.name, "forward"))
            .spawn(move || {
                let rt = Runtime::new().unwrap();
                server_copy_forward_thread.pipe(
                    &mut forward_thread_incoming,
                    &mut forward_thread_outgoing,
                    PacketDirection::Forward,
                    &rt,
                )
            })
            .unwrap();
        let backward = thread::Builder::new()
            .name(format!("{}-{}", self.name, "backward"))
            .spawn(move || {
                let rt = Runtime::new().unwrap();
                server_copy_backward_thread.pipe(
                    &mut backward_thread_outgoing_clone,
                    &mut backward_thread_incoming_clone,
                    PacketDirection::Backward,
                    &rt,
                )
            })
            .unwrap();
        let _ = forward.join().expect("Forward failed");
        let _ = backward.join().expect("Backward failed");

        debug!("Socket closed");
    }

    fn pipe(
        &mut self,
        incoming: &mut TcpStream,
        outgoing: &mut TcpStream,
        direction: PacketDirection,
        _runtime: &Runtime,
    ) -> Result<(), String> {
        let mut buffer = [0; 2048];
        loop {
            // println!("loop direction {} incoming peer {} incoming local {} outgoing local
            // {} outgoing peer {} ", direction,          incoming.peer_addr().
            // unwrap(), incoming.local_addr().unwrap(),          outgoing.
            // local_addr().unwrap(), outgoing.peer_addr().unwrap(), );
            match incoming.read(&mut buffer) {
                Ok(bytes_read) => {
                    // no more data
                    if bytes_read == 0 {
                        debug!("shutdown {} direction {}", outgoing.local_addr().unwrap(), direction);
                        outgoing
                            .shutdown(Shutdown::Both)
                            .expect("Failed to shutdown incoming socket for proxy");
                        incoming
                            .shutdown(Shutdown::Both)
                            .expect("Failed to shutdown incoming socket for proxy");
                        break;
                    }
                    let tcp_stream_ref = Arc::new(Mutex::new(incoming.try_clone().unwrap()));
                    trace!("Proxy: {:02X?}", &buffer[..bytes_read]);
                    self.proxy_request(outgoing, tcp_stream_ref, &buffer[..bytes_read], bytes_read);
                    debug_packets(
                        Some(outgoing.peer_addr().as_ref().unwrap()),
                        direction,
                        &mut buffer,
                        bytes_read,
                        &Some(self.name.clone()),
                    );
                }
                Err(error) => return Err(format!("Could not read data: {error}")),
            }
        }
        Ok(())
    }

    pub(crate) fn proxy_request(&self, outgoing: &mut TcpStream, tcp_stream_ref: Arc<Mutex<TcpStream>>, buffer: &[u8], bytes_read: usize) {
        if matches!(buffer, [0x71, 0x00, ..] | [0xC5, 0x0A, ..]) {
            let payload = match parse_server_packet(&buffer[..bytes_read]) {
                Ok(mut packet) => {
                    self.specific_proxy.handle_packet(tcp_stream_ref, packet.as_mut());
                    packet.raw().clone()
                }
                Err(error) => {
                    warn!("Proxy: forwarding undecodable packet unchanged: {error:?}");
                    buffer[..bytes_read].to_vec()
                }
            };
            if outgoing.write(&payload).is_ok() {
                outgoing
                    .flush()
                    .expect("Failed to flush packet for outgoing socket to proxied server");
            }
        } else if outgoing.write(buffer).is_ok() {
            outgoing
                .flush()
                .expect("Failed to flush packet for outgoing socket to proxied server");
        }
    }
}
