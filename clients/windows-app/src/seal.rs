//! A seal on what only the user may switch on. A program that types into a
//! file, as the agent could, cannot make one: its key is in Credential Manager.

use freefall_client_core::owner;
use freefall_windows::secret::Secret;
use serde_json::Value;

use crate::secrets::SecretStore;

/// The key's name in Credential Manager.
pub const NAME: &str = "state-seal";

/// The key, made on first use.
pub fn key(keys: &dyn SecretStore) -> Result<Secret, String> {
    if let Some(key) = keys.read(NAME)? {
        return Ok(key);
    }
    let key = Secret::new(owner::random_hex()?)?;
    keys.save(NAME, &key)?;
    Ok(key)
}

pub fn make(keys: &dyn SecretStore, what: &str) -> Result<Value, String> {
    Ok(owner::seal(key(keys)?.expose(), what).into())
}

/// `seal` is the one for `what`. Without the key none is.
pub fn fits(keys: &dyn SecretStore, what: &str, seal: &Value) -> bool {
    let key = keys.read(NAME).ok().flatten();
    key.zip(seal.as_str())
        .is_some_and(|(key, seal)| owner::matches(seal, &owner::seal(key.expose(), what)))
}
