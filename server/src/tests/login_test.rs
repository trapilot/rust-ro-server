use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use configuration::configuration::NetLimits;

use crate::server::request_handler::login::LoginThrottle;

const IP_A: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
const IP_B: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8));

fn throttle() -> LoginThrottle {
    LoginThrottle::new(&NetLimits::default())
}

#[test]
fn throttle_blocks_account_after_max_failures() {
    let mut throttle = throttle();
    let start = Instant::now();
    for _ in 0..5 {
        assert!(throttle.check("admin", IP_A, start));
        throttle.record_failure("admin", IP_A, start);
    }

    assert!(!throttle.check("admin", IP_B, start));
    assert!(throttle.check("other", IP_B, start));
    assert!(throttle.check("admin", IP_B, start + Duration::from_secs(61)));
}
