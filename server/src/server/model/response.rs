pub struct Response {
    connection_id: u64,
    packet: Vec<u8>,
    close: bool,
}

impl Response {
    pub fn new(connection_id: u64, packet: Vec<u8>) -> Self {
        Self {
            connection_id,
            packet,
            close: false,
        }
    }

    pub fn close(connection_id: u64) -> Self {
        Self {
            connection_id,
            packet: Vec::new(),
            close: true,
        }
    }

    pub fn connection_id(&self) -> u64 {
        self.connection_id
    }

    pub fn is_close(&self) -> bool {
        self.close
    }

    pub fn serialized_packet(&self) -> &Vec<u8> {
        &self.packet
    }
}
