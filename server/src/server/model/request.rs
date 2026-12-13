#![allow(dead_code)]

use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, RwLock};

use configuration::configuration::Config;
use packets::packets::Packet;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::response::Response;
use crate::server::model::session::Session;

pub struct Request<'server: 'request, 'request> {
    session_id: Option<u32>,
    connection_id: u64,
    packet_ver: u32,
    configuration: &'server Config,
    packet: &'request dyn Packet,
    socket: Arc<RwLock<TcpStream>>,
    session: Option<Arc<Session>>,
    response_channel: SyncSender<Response>,
    client_notification_channel: SyncSender<Notification>,
    close_requested: Arc<AtomicBool>,
}

impl<'server: 'request, 'request> Request<'server, 'request> {
    pub fn new(
        configuration: &'server Config,
        session_id: Option<u32>,
        connection_id: u64,
        packet_ver: u32,
        socket: Arc<RwLock<TcpStream>>,
        packet: &'request dyn Packet,
        response_sender: SyncSender<Response>,
        client_notification_channel: SyncSender<Notification>,
    ) -> Self {
        Self {
            session_id,
            connection_id,
            packet_ver,
            configuration,
            packet,
            socket,
            session: None,
            response_channel: response_sender,
            client_notification_channel,
            close_requested: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn packet(&self) -> &'request dyn Packet {
        self.packet
    }

    pub fn set_session(&mut self, session: Arc<Session>) {
        self.session = Some(session);
    }

    pub fn connection_id(&self) -> u64 {
        self.connection_id
    }

    pub fn packet_ver(&self) -> u32 {
        self.packet_ver
    }

    pub fn socket(&self) -> Arc<RwLock<TcpStream>> {
        self.socket.clone()
    }

    pub fn session(&self) -> Arc<Session> {
        self.session
            .as_ref()
            .expect("Expected session to not be null in RequestContext. Ensure session exists before calling this method")
            .clone()
    }

    pub fn response_sender(&self) -> SyncSender<Response> {
        self.response_channel.clone()
    }

    pub fn close_flag(&self) -> Arc<AtomicBool> {
        self.close_requested.clone()
    }

    pub fn send_packet(&self, data: Vec<u8>) {
        if self.response_channel.send(Response::new(self.connection_id, data)).is_err() {
            warn!("Response channel closed, dropping packet for connection {}", self.connection_id);
        }
    }

    pub fn close_after_send(&self) {
        if self.response_channel.send(Response::close(self.connection_id)).is_err() {
            warn!(
                "Response channel closed, connection {} will close on its own",
                self.connection_id
            );
        }
        self.close_requested.store(true, Ordering::SeqCst);
    }

    pub fn client_notification_channel(&self) -> SyncSender<Notification> {
        self.client_notification_channel.clone()
    }

    pub fn configuration(&self) -> &'server Config {
        self.configuration
    }
}
