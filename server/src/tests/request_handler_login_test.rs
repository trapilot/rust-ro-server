#![cfg(not(feature = "integration_tests"))]

use std::net::{IpAddr, Ipv4Addr};

use configuration::configuration::{Config, ipv4_to_wire};

use crate::server::request_handler::login::{PasswordCheck, account_refuse_code, hash_password, should_proxy, verify_password};
use crate::server::service::login_throttle::{LoginThrottle, MAX_TRACKED_IPS};

const ACCOUNT: u32 = 2000000;
const OTHER_ACCOUNT: u32 = 2000001;
const BCRYPT_TEST_COST: u32 = 4;

fn template_config_json() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string("../config.template.json").unwrap()).unwrap()
}

fn ip(last: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(10, 0, 0, last))
}

fn throttle() -> LoginThrottle {
    LoginThrottle::new(5, 60, 300)
}

fn fail_times(throttle: &mut LoginThrottle, ip: IpAddr, times: u32, now_ms: u128) {
    for _ in 0..times {
        throttle.record_failure(ip, now_ms);
    }
}

#[test]
fn proxy_disabled_serves_every_account_locally() {
    assert!(!should_proxy(false, &[ACCOUNT], OTHER_ACCOUNT));
}

#[test]
fn proxy_enabled_forwards_unlisted_account() {
    assert!(should_proxy(true, &[ACCOUNT], OTHER_ACCOUNT));
}

#[test]
fn proxy_enabled_keeps_listed_account_local() {
    assert!(!should_proxy(true, &[ACCOUNT], ACCOUNT));
}

#[test]
fn config_proxy_disabled_by_default() {
    let mut json = template_config_json();
    json["proxy"].as_object_mut().unwrap().remove("enabled");

    let config: Config = serde_json::from_value(json).unwrap();

    assert!(!config.proxy.enabled);
}

#[test]
fn config_gm_min_group_defaults_to_10() {
    let mut json = template_config_json();
    json["server"].as_object_mut().unwrap().remove("gm_min_group_id");

    let config: Config = serde_json::from_value(json).unwrap();

    assert_eq!(config.server.gm_min_group_id, 10);
}

#[test]
fn config_login_block_is_optional() {
    let mut json = template_config_json();
    json.as_object_mut().unwrap().remove("login");

    let config: Config = serde_json::from_value(json).unwrap();

    assert_eq!(config.login.max_failed_attempts, 5);
    assert_eq!(config.login.window_secs, 60);
    assert_eq!(config.login.lockout_secs, 300);
    assert_eq!(config.login.bcrypt_cost, 10);
}

#[test]
fn throttle_allows_below_limit() {
    let mut throttle = throttle();
    fail_times(&mut throttle, ip(1), 4, 1_000);

    assert!(!throttle.is_blocked(ip(1), 1_000));
}

#[test]
fn throttle_blocks_at_limit() {
    let mut throttle = throttle();
    fail_times(&mut throttle, ip(1), 5, 1_000);

    assert!(throttle.is_blocked(ip(1), 1_000));
}

#[test]
fn throttle_unblocks_after_lockout() {
    let mut throttle = throttle();
    fail_times(&mut throttle, ip(1), 5, 1_000);

    assert!(throttle.is_blocked(ip(1), 1_000 + 299_999));
    assert!(!throttle.is_blocked(ip(1), 1_000 + 300_000));
}

#[test]
fn throttle_window_expires_old_failures() {
    let mut throttle = throttle();
    for attempt in 0..5u128 {
        throttle.record_failure(ip(1), attempt * 20_000);
    }

    assert!(!throttle.is_blocked(ip(1), 80_000));
}

#[test]
fn throttle_success_resets_counter() {
    let mut throttle = throttle();
    fail_times(&mut throttle, ip(1), 4, 1_000);
    throttle.record_success(ip(1));
    throttle.record_failure(ip(1), 2_000);

    assert!(!throttle.is_blocked(ip(1), 2_000));
}

#[test]
fn throttle_is_per_ip() {
    let mut throttle = throttle();
    fail_times(&mut throttle, ip(1), 5, 1_000);

    assert!(throttle.is_blocked(ip(1), 1_000));
    assert!(!throttle.is_blocked(ip(2), 1_000));
}

#[test]
fn throttle_evicts_expired_entries() {
    let mut throttle = throttle();
    for n in 0..=MAX_TRACKED_IPS as u32 {
        throttle.record_failure(IpAddr::V4(Ipv4Addr::from(n)), 0);
    }
    assert!(throttle.tracked_entries() > MAX_TRACKED_IPS);

    throttle.record_failure(ip(200), 1_000_000);

    assert_eq!(throttle.tracked_entries(), 1);
}

#[test]
fn banned_state_refused() {
    assert_eq!(account_refuse_code(5, 0, 1_000), Some(4));
}

#[test]
fn temporary_ban_refused_until_unban_time() {
    assert_eq!(account_refuse_code(0, 1_001, 1_000), Some(4));
    assert_eq!(account_refuse_code(0, 1_000, 1_000), None);
}

#[test]
fn active_account_allowed() {
    assert_eq!(account_refuse_code(0, 0, 1_000), None);
}

#[test]
fn bcrypt_password_ok() {
    let stored = hash_password("s3cret", BCRYPT_TEST_COST).unwrap();

    assert_eq!(verify_password(&stored, "s3cret"), PasswordCheck::Ok);
}

#[test]
fn bcrypt_password_bad() {
    let stored = hash_password("s3cret", BCRYPT_TEST_COST).unwrap();

    assert_eq!(verify_password(&stored, "wrong"), PasswordCheck::Bad);
}

#[test]
fn plaintext_password_ok_needs_rehash() {
    assert_eq!(verify_password("s3cret", "s3cret"), PasswordCheck::OkNeedsRehash);
}

#[test]
fn plaintext_password_bad() {
    assert_eq!(verify_password("s3cret", "wrong"), PasswordCheck::Bad);
    assert_eq!(verify_password("s3cret", ""), PasswordCheck::Bad);
    assert_eq!(verify_password("", ""), PasswordCheck::Bad);
}

#[test]
fn bcrypt_hash_fits_user_pass_column() {
    let stored = hash_password("s3cret", BCRYPT_TEST_COST).unwrap();

    assert!(stored.starts_with("$2"));
    assert!(stored.len() <= 72);
}

#[test]
fn public_ip_loopback_wire_value() {
    assert_eq!(ipv4_to_wire("127.0.0.1"), Some(16777343));
}

#[test]
fn public_ip_lan_wire_value() {
    assert_eq!(ipv4_to_wire("192.168.1.10"), Some(u32::from_le_bytes([192, 168, 1, 10])));
}

#[test]
fn public_ip_invalid_rejected() {
    assert_eq!(ipv4_to_wire("abc"), None);
    assert_eq!(ipv4_to_wire("300.1.1.1"), None);
    assert_eq!(ipv4_to_wire("::1"), None);
}
