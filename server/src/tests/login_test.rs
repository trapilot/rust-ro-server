use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use configuration::configuration::{Config, NetLimits};

use crate::repository::login_repository::{hash_password, password_matches};
use crate::server::request_handler::login::{LoginThrottle, should_proxy_login, throttled_login_packet};
use crate::server::service::global_config_service::GlobalConfigService;

const IP_A: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
const IP_B: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8));
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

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

#[test]
fn throttle_ip_limit_loopback_reset_and_cap() {
    let mut throttle = throttle();
    let start = Instant::now();
    for i in 0..20 {
        throttle.record_failure(&format!("user{i}"), IP_A, start);
    }
    assert!(!throttle.check("fresh", IP_A, start));
    assert!(throttle.check("fresh", IP_B, start));

    for _ in 0..30 {
        throttle.record_failure("looper", LOOPBACK, start);
    }
    assert!(throttle.check("fresh2", LOOPBACK, start));
    assert!(!throttle.check("looper", LOOPBACK, start));

    let mut throttle = LoginThrottle::new(&NetLimits::default());
    for _ in 0..4 {
        throttle.record_failure("admin", IP_B, start);
    }
    throttle.record_success("admin");
    throttle.record_failure("admin", IP_B, start);
    assert!(throttle.check("admin", IP_B, start));

    let mut throttle = LoginThrottle::new(&NetLimits::default());
    for i in 0..70_000u32 {
        throttle.record_failure(&format!("flood{i}"), IP_A, start);
    }
    assert!(throttle.account_entries() <= 65_536);
}

#[test]
fn throttled_login_packet_uses_rejected_code() {
    let packet = throttled_login_packet();
    let refuse = packet.as_any().downcast_ref::<packets::packets::PacketAcRefuseLogin>().unwrap();
    assert_eq!(refuse.error_code, 3);
}

#[test]
fn password_matches_hash_plain_and_corrupt() {
    let hash = hash_password("p");
    assert!(hash.starts_with("$argon2id$"));
    assert!(password_matches(&hash, "p"));
    assert!(!password_matches(&hash, "q"));
    assert!(password_matches("qwertz", "qwertz"));
    assert!(!password_matches("qwertz", "qwertz2"));
    assert!(!password_matches("$argon2id$corrupt", "anything"));
}

fn template_config() -> Config {
    crate::tests::common::before_all();
    GlobalConfigService::instance().config().clone()
}

#[test]
fn default_config_serves_unlisted_account_locally() {
    let config = template_config();

    assert!(!should_proxy_login(&config, 2000001));
}

#[test]
fn enabled_proxy_routes_only_unlisted_accounts() {
    let mut config = template_config();
    config.proxy.enabled = true;
    config.server.accounts = vec![2000000];

    assert!(should_proxy_login(&config, 2000001));
    assert!(!should_proxy_login(&config, 2000000));
}
