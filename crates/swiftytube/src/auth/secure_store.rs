// Replaces the Keychain-backed SecureStore.swift with the `keyring` crate:
// Secret Service on Linux, Credential Manager on Windows.

use std::collections::BTreeMap;

use keyring_core::{Entry, Error};

use super::auth_state::AuthState;
use super::auth_state_provider::AuthStateProvider;

/// Generic secret store. Fallible; callers map errors.
/// Entries use keyring-core's default store. Tests install `keyring_core::mock::Store` first;
/// otherwise the first call installs the platform store through `keyring`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecureStore {
    pub service: String,
}

impl SecureStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    pub fn save(&self, data: &[u8], key: &str) -> Result<(), SecureStoreError> {
        self.save_in_parts(data, key, MOST_BYTES)
    }

    pub fn load(&self, key: &str) -> Result<Vec<u8>, SecureStoreError> {
        let item = self.entry(key)?.get_secret()?;
        let [SPLIT, set, count] = item[..] else {
            return Ok(item);
        };
        let mut data = Vec::new();
        for index in 0..count {
            data.extend(self.entry(&part_key(key, set, index))?.get_secret()?);
        }
        Ok(data)
    }

    pub fn delete(&self, key: &str) -> Result<(), SecureStoreError> {
        self.delete_item(key)?;
        self.delete_parts(key, &SETS, MOST_BYTES)
    }

    /// Saves `data` in items of at most `most` bytes. Parts go in the set that
    /// isn't in use, and the item points to them last: a save that fails
    /// leaves what was there.
    fn save_in_parts(&self, data: &[u8], key: &str, most: usize) -> Result<(), SecureStoreError> {
        let entry = self.entry(key)?;
        if data.len() <= most {
            entry.set_secret(data)?;
            return self.delete_parts(key, &SETS, most);
        }
        let parts = data.chunks(most);
        let count = u8::try_from(parts.len())
            .ok()
            .filter(|count| *count <= MOST_PARTS)
            .ok_or_else(|| Error::TooLong(key.to_owned(), most as u32 * u32::from(MOST_PARTS)))?;
        let [first, second] = SETS;
        let (set, old) = match entry.get_secret() {
            Ok(item) if item.starts_with(&[SPLIT, first]) => (second, first),
            Ok(_) | Err(Error::NoEntry) => (first, second),
            Err(error) => return Err(error.into()),
        };
        for (index, part) in (0..count).zip(parts) {
            self.entry(&part_key(key, set, index))?.set_secret(part)?;
        }
        entry.set_secret(&[SPLIT, set, count])?;
        self.delete_parts(key, &[old], most)
    }

    fn delete_parts(&self, key: &str, sets: &[u8], most: usize) -> Result<(), SecureStoreError> {
        // Nothing was split.
        if most == usize::MAX {
            return Ok(());
        }
        for set in sets {
            for index in 0..MOST_PARTS {
                self.delete_item(&part_key(key, *set, index))?;
            }
        }
        Ok(())
    }

    fn delete_item(&self, key: &str) -> Result<(), SecureStoreError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Swift scopes items by `kSecAttrService` + `kSecAttrAccount`; keyring uses service + user.
    fn entry(&self, key: &str) -> Result<Entry, SecureStoreError> {
        if keyring_core::get_default_store().is_none() {
            // Installs the platform store as keyring-core's default; failures surface on `Entry::new`.
            let _ = keyring::Entry::store_status();
        }
        Ok(Entry::new(&self.service, key)?)
    }
}

/// The most one item holds: Windows Credential Manager's
/// `CRED_MAX_CREDENTIAL_BLOB_SIZE`. A sign-in's cookies are longer.
const MOST_BYTES: usize = if cfg!(windows) { 2560 } else { usize::MAX };

/// Far more than a sign-in needs. Deleting tries every one, so none stays.
const MOST_PARTS: u8 = 16;

/// The first byte of a split item, before its set and the number of parts.
/// What's saved is text, which never starts with it.
const SPLIT: u8 = 1;

const SETS: [u8; 2] = [0, 1];

fn part_key(key: &str, set: u8, index: u8) -> String {
    format!("{key}.{set}.{index}")
}

#[derive(Debug, thiserror::Error)]
pub enum SecureStoreError {
    #[error("secure store item not found")]
    NotFound,
    /// Swift `unhandled(OSStatus)`.
    #[error("secure store error: {0}")]
    Unhandled(Error),
}

impl From<Error> for SecureStoreError {
    fn from(error: Error) -> Self {
        match error {
            Error::NoEntry => SecureStoreError::NotFound,
            other => SecureStoreError::Unhandled(other),
        }
    }
}

/// Cookie/auth state store: one JSON `AuthState` in `SecureStore`.
/// Feeds `InnerTubeClient::load_state`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecureAuthStore {
    pub store: SecureStore,
}

impl SecureAuthStore {
    pub const KEY: &str = "authState";

    pub fn new(store: SecureStore) -> Self {
        Self { store }
    }

    pub fn save(&self, auth: &AuthState) -> Result<(), SecureStoreError> {
        let json = serde_json::to_vec(auth).expect("AuthState always serializes");
        self.store.save(&json, Self::KEY)
    }

    /// Guest state when nothing is stored or the stored value is unreadable.
    pub fn load(&self) -> Result<AuthState, SecureStoreError> {
        match self.store.load(Self::KEY) {
            Ok(data) => Ok(serde_json::from_slice(&data).unwrap_or_default()),
            Err(SecureStoreError::NotFound) => Ok(AuthState::guest()),
            Err(error) => Err(error),
        }
    }

    pub fn clear(&self) -> Result<(), SecureStoreError> {
        self.store.delete(Self::KEY)
    }

    /// `AuthStateProvider` reads fall back to guest when the keyring fails.
    fn load_or_guest(&self) -> AuthState {
        self.load().unwrap_or_default()
    }
}

impl AuthStateProvider for SecureAuthStore {
    async fn cookies(&self) -> BTreeMap<String, String> {
        self.load_or_guest().cookies
    }

    async fn sapisid(&self) -> Option<String> {
        self.load_or_guest().sapisid
    }

    async fn visitor_data(&self) -> Option<String> {
        self.load_or_guest().visitor_data
    }

    async fn data_sync_id(&self) -> Option<String> {
        self.load_or_guest().data_sync_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_items_are_saved_in_parts() {
        keyring_core::set_default_store(keyring_core::mock::Store::new().unwrap());
        let store = SecureStore::new("parts");
        let is_gone =
            |key: &str| matches!(store.entry(key).unwrap().get_secret(), Err(Error::NoEntry));
        for length in [5, 10, 11, 100, 35, 20, 3] {
            let data: Vec<u8> = (0..length).map(|n| b'a' + n % 26).collect();
            store.save_in_parts(&data, "key", 10).unwrap();
            assert_eq!(store.load("key").unwrap(), data);
        }
        assert!((0..MOST_PARTS).all(|n| SETS.iter().all(|set| is_gone(&part_key("key", *set, n)))));

        // One that's too long, or stops halfway, leaves what was there.
        store.save_in_parts(&[b'a'; 25], "key", 10).unwrap();
        assert!(store.save_in_parts(&[b'b'; 161], "key", 10).is_err());
        let part = store.entry(&part_key("key", 1, 0)).unwrap();
        part.set_secret(b"bbbbbbbbbb").unwrap();
        assert_eq!(store.load("key").unwrap(), [b'a'; 25]);

        store.delete_parts("key", &SETS, 10).unwrap();
        assert!(matches!(store.load("key"), Err(SecureStoreError::NotFound)));
    }
}
