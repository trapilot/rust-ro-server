#![allow(dead_code)]

use std::sync::Arc;
use std::sync::mpsc::SyncSender;

use configuration::configuration::Config;
use packets::packets::Packet;

use crate::server::model::connection::Connection;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::session::Session;

pub struct Request<'server: 'request, 'request> {
    session_id: Option<u32>,
    packet_ver: u32,
    configuration: &'server Config,
    packet: &'request dyn Packet,
    connection: Arc<Connection>,
    session: Option<Arc<Session>>,
    client_notification_channel: SyncSender<Notification>,
}

impl<'server: 'request, 'request> Request<'server, 'request> {
    pub fn new(
        configuration: &'server Config,
        session_id: Option<u32>,
        packet_ver: u32,
        connection: Arc<Connection>,
        packet: &'request dyn Packet,
        client_notification_channel: SyncSender<Notification>,
    ) -> Self {
        Self {
            session_id,
            packet_ver,
            configuration,
            packet,
            connection,
            session: None,
            client_notification_channel,
        }
    }

    pub fn packet(&self) -> &'request dyn Packet {
        self.packet
    }

    pub fn set_session(&mut self, session: Arc<Session>) {
        self.session = Some(session);
    }

    pub fn packet_ver(&self) -> u32 {
        self.packet_ver
    }

    pub fn connection(&self) -> &Arc<Connection> {
        &self.connection
    }

    pub fn session(&self) -> Arc<Session> {
        self.session
            .as_ref()
            .expect("Expected session to not be null in RequestContext. Ensure session exists before calling this method")
            .clone()
    }

    pub fn client_notification_channel(&self) -> SyncSender<Notification> {
        self.client_notification_channel.clone()
    }

    pub fn configuration(&self) -> &'server Config {
        self.configuration
    }
}
