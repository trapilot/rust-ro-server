#[macro_export]
macro_rules! read_lock {
    ($rw_lock:expr) => {
        $rw_lock.read().unwrap()
    };
}
#[macro_export]
macro_rules! write_lock {
    ($rw_lock:expr) => {
        $rw_lock.write().unwrap()
    };
}
#[macro_export]
macro_rules! mutex_lock {
    ($mutex:expr) => {
        $mutex.lock().unwrap()
    };
}

#[macro_export]
macro_rules! cast {
    ($packet:expr, $type:ty) => {
        $packet.as_any().downcast_ref::<$type>().unwrap()
    };
}

#[macro_export]
macro_rules! socket_send_deprecated {
    ($context:expr, $data:expr) => {{
        warn!("socket_deprecated: to rewrite");
        $context.connection().send(($data).to_vec());
    }};
}
#[macro_export]
macro_rules! socket_send {
    ($context:expr, $packet:expr) => {
        $context.connection().send(std::mem::take($packet.raw_mut()));
    };
}
#[macro_export]
macro_rules! socket_send_raw {
    ($context:expr, $data:expr) => {
        $context.connection().send($data);
    };
}

#[macro_export]
macro_rules! elapsed {
    ($instant:expr) => {
        info!("{} ms", $instant.elapsed().as_nanos() as f64 / 1000.0 / 1000.0);
    };
}
