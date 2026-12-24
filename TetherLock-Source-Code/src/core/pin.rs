//! Optional PIN: only an Argon2id hash is stored, with a lockout after repeated failures.
use crate::store::Store;
use anyhow::{anyhow, bail, ensure, Result};
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

const MAX_FAILURES: u64 = 5;
const LOCKOUT_SECS: u64 = 30;

pub fn hash(pin: &str) -> Result<String> {
    ensure!((4..=64).contains(&pin.chars().count()), "The PIN must be 4 to 64 characters");
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default().hash_password(pin.as_bytes(), &salt).map_err(|e| anyhow!("Could not hash the PIN: {e}"))?.to_string())
}

/// Ok if no PIN is set or `pin` matches. `now` is in seconds since 1970.
pub fn check(store: &Store, pin: &str, now: u64) -> Result<()> {
    let stored = store.config()?.pin_hash;
    if stored.is_empty() {
        return Ok(());
    }
    let until = store.number("pin_locked_until");
    // A clock set backwards must not extend the lockout.
    if now < until && until - now <= LOCKOUT_SECS {
        bail!("Too many wrong PINs. Try again in {} s", until - now);
    }
    let parsed = PasswordHash::new(&stored).map_err(|_| anyhow!("The stored PIN is damaged"))?;
    if Argon2::default().verify_password(pin.as_bytes(), &parsed).is_ok() {
        store.set_number("pin_failures", 0)?;
        return Ok(());
    }
    let failures = store.number("pin_failures") + 1;
    store.set_number("pin_failures", failures % MAX_FAILURES)?;
    if failures >= MAX_FAILURES {
        store.set_number("pin_locked_until", now + LOCKOUT_SECS)?;
    }
    bail!("Wrong PIN")
}
