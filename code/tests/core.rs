use std::fs;
use tetherlock_core::engine::{Engine, Event, Presence::*, Settings, State};
use tetherlock_core::model::*;
use tetherlock_core::store::Store;
use tetherlock_core::usbfiles;

const S: Settings = Settings { armed: true, delay_ms: 0, cancel_on_reconnect: true, auto_rearm: true };

fn protected(s: Settings) -> Engine {
    let mut e = Engine::default();
    assert_eq!(e.tick(0, Present, s), vec![Event::Armed]);
    e
}

#[test]
fn removal_triggers_once() {
    let mut e = protected(S);
    assert_eq!(e.tick(250, Absent, S), vec![Event::KeyRemoved, Event::Trigger]);
    for i in 2..40 {
        assert!(e.tick(i * 250, Absent, S).is_empty());
    }
}

#[test]
fn never_triggers_without_first_seeing_key_or_when_disarmed() {
    let mut e = Engine::default();
    for i in 0..20 {
        assert!(e.tick(i * 250, Absent, S).is_empty());
    }
    assert_eq!(e.state, State::WaitingKey);
    let off = Settings { armed: false, ..S };
    let mut e = protected(S);
    assert_eq!(e.tick(250, Absent, off), vec![Event::Disarmed]);
}

#[test]
fn eject_and_errors_do_not_trigger_but_later_removal_does() {
    let mut e = protected(S);
    assert!(e.tick(250, Ejected, S).is_empty());
    assert!(e.tick(500, Unknown, S).is_empty());
    assert!(e.tick(750, Absent, S).contains(&Event::Trigger));
}

#[test]
fn delay_and_cancel() {
    let s = Settings { delay_ms: 3000, ..S };
    let mut e = protected(s);
    assert_eq!(e.tick(250, Absent, s), vec![Event::KeyRemoved]);
    assert_eq!(e.tick(1000, Present, s), vec![Event::Cancelled]);
    e.tick(1250, Absent, s);
    for t in [2000, 3000, 4000] {
        assert!(e.tick(t, Absent, s).is_empty());
    }
    assert_eq!(e.tick(4250, Absent, s), vec![Event::Trigger]);
}

#[test]
fn delay_without_cancel_still_triggers() {
    let s = Settings { delay_ms: 1000, cancel_on_reconnect: false, ..S };
    let mut e = protected(s);
    e.tick(250, Absent, s);
    assert!(e.tick(500, Present, s).is_empty());
    assert_eq!(e.tick(1250, Present, s), vec![Event::Trigger]);
}

#[test]
fn rearm_auto_and_manual() {
    let mut e = protected(S);
    e.tick(250, Absent, S);
    assert_eq!(e.tick(500, Present, S), vec![Event::Rearmed]);
    let m = Settings { auto_rearm: false, ..S };
    let mut e = protected(m);
    e.tick(250, Absent, m);
    assert_eq!(e.tick(500, Present, m), vec![Event::RequireManualRearm]);
}

#[test]
fn resume_from_sleep_has_grace_period() {
    let mut e = protected(S);
    e.suspend();
    assert!(e.tick(60_000, Absent, S).is_empty());
    e.resume(60_000);
    assert!(e.tick(60_250, Absent, S).is_empty());
    assert!(e.tick(66_000, Absent, S).contains(&Event::Trigger), "a key that is really missing triggers after the grace period");
}

fn device(serial: &str) -> UsbDevice {
    UsbDevice { vid: 0x0781, pid: 0x5581, serial: serial.into(), capacity: 32_000_000_000, ..Default::default() }
}

#[test]
fn identification() {
    assert_eq!(serial_from_instance_id(r"USB\VID_0781&PID_5581\4C530001"), "4C530001");
    assert_eq!(serial_from_instance_id(r"USB\VID_0781&PID_5581\6&2F1A&0&2"), "");
    assert_eq!(parse_vid_pid(r"USB\VID_0781&PID_5581\x"), Some((0x0781, 0x5581)));
    let r = Registration { device: device("AAA"), token: "t".into(), registered_at: String::new(), name: String::new() };
    assert!(r.matches(&device("aaa"), false, |_| false));
    assert!(!r.matches(&device("BBB"), false, |_| true));
    assert!(!r.matches(&device("AAA"), true, |_| false));
    let weak = Registration { device: device(""), ..r };
    assert!(!weak.matches(&device(""), false, |_| false));
    assert!(weak.matches(&device(""), false, |_| true));
}

#[test]
fn registration_folder() {
    let root = tempfile::tempdir().unwrap();
    let reg = Registration { device: device("AAA"), token: "abc123".into(), registered_at: "today".into(), name: String::new() };
    let dir = usbfiles::create(root.path(), "MyKey", &reg).unwrap();
    usbfiles::verify(root.path(), &reg).unwrap();
    fs::rename(&dir, root.path().join("renamed")).unwrap();
    let found = usbfiles::verify(root.path(), &reg).unwrap();
    assert!(found.ends_with("renamed"));
    fs::create_dir(root.path().join("Photos")).unwrap();
    fs::write(root.path().join("Photos/a.jpg"), "x").unwrap();
    assert!(usbfiles::create(root.path(), "Photos", &reg).is_err());
    for bad in ["", "..", "a/b", "CON", "com1", "x.", " x"] {
        assert!(usbfiles::validate_folder_name(bad).is_err(), "{bad:?}");
    }
    usbfiles::remove(&found).unwrap();
    assert!(!found.exists());
    assert!(root.path().join("Photos/a.jpg").exists());
}

#[test]
fn store_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    assert!(!s.config().unwrap().armed);
    s.update_config(|c| c.armed = true).unwrap();
    let other = Store::open(d.path()).unwrap();
    assert!(other.config().unwrap().armed);
    s.log("now", "Test", "detail");
    assert_eq!(other.events(10).unwrap().len(), 1);
}


#[test]
fn several_keys_and_indicator() {
    use tetherlock_core::engine::{combine, indicator, Indicator};
    assert_eq!(combine(&[]), Absent);
    assert_eq!(combine(&[Present, Absent]), Absent);
    assert_eq!(combine(&[Present, Ejected]), Present);
    assert_eq!(indicator(false, false, State::Disarmed, false), Indicator::Standby);
    assert_eq!(indicator(true, false, State::Disarmed, false), Indicator::Disarmed);
    assert_eq!(indicator(true, true, State::Protected, false), Indicator::Armed);
    assert_eq!(indicator(true, true, State::WaitingKey, false), Indicator::Standby);
    assert_eq!(indicator(true, true, State::Protected, true), Indicator::Disarmed);
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    let r = |t: &str| Registration { device: device(t), token: t.into(), registered_at: String::new(), name: String::new() };
    s.set_registrations(&[r("a"), r("b")]).unwrap();
    assert_eq!(s.registrations().unwrap().len(), 2);
}

#[test]
fn pin_and_alias() {
    use tetherlock_core::pin;
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(d.path()).unwrap();
    pin::check(&s, "", 100).unwrap();
    assert!(pin::hash("123").is_err());
    let hash = pin::hash("2468").unwrap();
    assert!(hash.starts_with("$argon2id$"));
    s.update_config(|c| { c.pin_hash = hash; }).unwrap();
    pin::check(&s, "2468", 100).unwrap();
    for _ in 0..5 {
        assert!(pin::check(&s, "0000", 100).is_err());
    }
    assert!(pin::check(&s, "2468", 110).is_err(), "locked out");
    pin::check(&s, "2468", 131).unwrap();
    let mut r = Registration { device: device("A"), token: "a".into(), registered_at: String::new(), name: "Keychain".into() };
    s.set_registrations(std::slice::from_ref(&r)).unwrap();
    assert_eq!(s.registrations().unwrap()[0].label(), "Keychain");
    r.name.clear();
    assert_eq!(r.label(), "USB device");
}
