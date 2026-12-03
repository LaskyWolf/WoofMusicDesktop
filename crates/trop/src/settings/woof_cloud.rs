//! Woof Cloud: the sync code, the encryption and the requests. The API and
//! the encryption are described in Woof Cloud's README.

use std::path::Path;
use std::time::Duration;

use aes_gcm::aead::{Aead, Generate, Payload};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hkdf::Hkdf;
use hkdf::hmac::{Hmac, Mac};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::Sha256;
use swiftytube::auth::profile_storage;
use swiftytube::auth::secure_store::{SecureStore, SecureStoreError};

use super::settings_sync::{Entries, merge};

pub const SERVER: &str = "https://woof-cloud.wolflasky.workers.dev";
/// WoofMusic on iPhone and WoofMusic Desktop share this blob.
const SETTINGS: &str = "woofmusic.settings";
const TIMEOUT: Duration = Duration::from_secs(15);
/// How many times a save that another device beat is sent again.
const RETRIES: usize = 3;
const NONCE_BYTES: usize = 12;

/// What went wrong, as the person reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SyncError {
    #[error("A sync code has 16 letters and numbers. Check it and try again.")]
    BadCode,
    /// A 401.
    #[error("Woof Cloud doesn't know this code. Check it and try again.")]
    UnknownCode,
    #[error("Woof Cloud didn't answer. Check your internet connection, then try again.")]
    NoAnswer,
    /// A 413.
    #[error("Your synced data is too big for Woof Cloud. It's still on this computer.")]
    TooLarge,
    #[error("Another device kept saving at the same time. Try again in a moment.")]
    Busy,
    #[error("WoofMusic couldn't read the synced data, so it didn't replace it.")]
    Unreadable,
    #[error("A newer WoofMusic saved this data. Update this app to sync again.")]
    UpdateNeeded,
    #[error(
        "WoofMusic couldn't use this computer's password store. Unlock it or restart the computer, then try again."
    )]
    SecretStore,
    #[error("This computer already has another sync code. Check it, then try again.")]
    OtherCode,
    #[error(
        "WoofMusic couldn't change its data folder. Check that the disk isn't full, then try again."
    )]
    DataFolder,
}

/// The only key to a Woof Cloud account, so it works like a password: it goes
/// only into the `Authorization` header and the system's secret store.
/// 16 characters, cleaned up as Woof Cloud does.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SyncCode(String);

impl SyncCode {
    const LENGTH: usize = 16;

    /// Any case and spacing; `O`, `I` and `L` read as `0`, `1` and `1`.
    pub fn parse(typed: &str) -> Result<Self, SyncError> {
        let code: String = typed
            .to_uppercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| match c {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            })
            .collect();
        if code.len() == Self::LENGTH {
            Ok(Self(code))
        } else {
            Err(SyncError::BadCode)
        }
    }

    /// Two groups on each line, for showing it large.
    pub fn on_two_lines(&self) -> String {
        let code = self.to_string();
        let (first, second) = code.split_at(code.len() / 2);
        format!("{first}\n{}", second.trim_start_matches('-'))
    }

    /// A key made from the code, for `info` only.
    fn key(&self, info: &str) -> Key<Aes256Gcm> {
        let mut key = Key::<Aes256Gcm>::default();
        Hkdf::<Sha256>::new(Some(b"woof-cloud-sync"), self.0.as_bytes())
            .expand(info.as_bytes(), &mut key)
            .expect("HKDF-SHA256 can make 32 bytes");
        key
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new(&self.key("aes-256-gcm v1"))
    }

    /// Stands for the Google account `id` in blob keys, which aren't encrypted.
    pub fn account_name(&self, id: &str) -> String {
        let key = self.key("woofmusic accounts v1");
        let mut hmac = Hmac::<Sha256>::new_from_slice(&key).expect("HMAC takes any key");
        hmac.update(id.to_lowercase().as_bytes());
        hmac.finalize().into_bytes()[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// The `data` to send. It opens only as `blob`. Each save draws a new
    /// random nonce.
    pub fn seal(&self, blob: &str, text: &[u8]) -> Value {
        self.seal_with(&Generate::generate(), blob, text)
    }

    fn seal_with(
        &self,
        nonce: &Nonce<aes_gcm::aead::consts::U12>,
        blob: &str,
        text: &[u8],
    ) -> Value {
        let sealed = self
            .cipher()
            .encrypt(
                nonce,
                Payload {
                    msg: text,
                    aad: blob.as_bytes(),
                },
            )
            .expect("the data is far below AES-GCM's 64 GB");
        json!({"v": 1, "box": BASE64_STANDARD.encode([nonce.as_slice(), &sealed].concat())})
    }

    pub fn open(&self, blob: &str, data: &Value) -> Result<Vec<u8>, SyncError> {
        let sealed = data["box"]
            .as_str()
            .filter(|_| data["v"] == 1)
            .and_then(|text| BASE64_STANDARD.decode(text).ok())
            .ok_or(SyncError::Unreadable)?;
        let (nonce, sealed) = sealed
            .split_at_checked(NONCE_BYTES)
            .ok_or(SyncError::Unreadable)?;
        let nonce = nonce.try_into().map_err(|_| SyncError::Unreadable)?;
        let payload = Payload {
            msg: sealed,
            aad: blob.as_bytes(),
        };
        self.cipher()
            .decrypt(nonce, payload)
            .map_err(|_| SyncError::Unreadable)
    }
}

/// `XXXX-XXXX-XXXX-XXXX`
impl std::fmt::Display for SyncCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c, d] = [0, 4, 8, 12].map(|at| &self.0[at..at + 4]);
        write!(f, "{a}-{b}-{c}-{d}")
    }
}

/// Keeps the code out of logs.
impl std::fmt::Debug for SyncCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncCode(hidden)")
    }
}

/// The saved code. Each account has its own settings on this computer, so
/// each has its own code too.
#[derive(Clone, Debug)]
pub struct CodeStore {
    store: SecureStore,
    key: String,
}

impl CodeStore {
    pub const SERVICE: &str = "com.laskywolf.woofmusic.sync";

    pub fn new(key: impl Into<String>) -> Self {
        Self {
            store: SecureStore::new(Self::SERVICE),
            key: key.into(),
        }
    }

    /// The one of the active account, whose folder holds its settings.
    pub fn active() -> Self {
        let folder =
            profile_storage::dir().filter(|dir| Some(dir) != profile_storage::base_dir().as_ref());
        match folder.as_ref().and_then(|dir| dir.file_name()) {
            Some(profile) => Self::new(format!("code.{}", profile.to_string_lossy())),
            None => Self::new("code"),
        }
    }

    pub fn load(&self) -> Result<Option<SyncCode>, SyncError> {
        match self.store.load(&self.key) {
            Ok(code) => Ok(SyncCode::parse(&String::from_utf8_lossy(&code)).ok()),
            Err(SecureStoreError::NotFound) => Ok(None),
            Err(_) => Err(SyncError::SecretStore),
        }
    }

    /// Fails unless the store can be read and holds `known`, so a code the
    /// person hasn't seen is never lost.
    pub fn expect(&self, known: Option<&SyncCode>) -> Result<(), SyncError> {
        match self.load()? {
            Some(saved) if Some(&saved) != known => Err(SyncError::OtherCode),
            _ => Ok(()),
        }
    }

    /// Saves `new` in place of `old`, and deletes `state`, which belongs to
    /// `old`. The file goes first: `old` can be joined again without it, but
    /// `new` must never take its times.
    pub fn replace(
        &self,
        old: Option<&SyncCode>,
        new: &SyncCode,
        state: Option<&Path>,
    ) -> Result<(), SyncError> {
        self.expect(old)?;
        if let Some(Err(error)) = state.map(std::fs::remove_file)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(SyncError::DataFolder);
        }
        self.store
            .save(new.to_string().as_bytes(), &self.key)
            .map_err(|_| SyncError::SecretStore)
    }
}

/// A key in the account's list of blobs.
#[derive(Deserialize)]
pub struct Listed {
    pub key: String,
    pub version: u64,
}

#[derive(Deserialize)]
struct List {
    blobs: Vec<Listed>,
}

/// The answer to a save.
#[derive(Deserialize)]
struct Saved {
    version: u64,
}

/// A saved blob.
#[derive(Deserialize)]
struct Blob {
    data: Value,
    version: u64,
}

/// A 409. `current` is null when the blob was deleted.
#[derive(Deserialize)]
struct Conflict {
    current: Option<Blob>,
}

#[derive(Deserialize)]
struct NewAccount {
    code: String,
}

/// The document inside the settings' box.
#[derive(Default, Deserialize)]
struct Document {
    values: Entries,
}

/// The version of the settings' and the plays' documents.
pub(super) const FORMAT: u64 = 1;

/// The document in `text`, once decrypted. An empty one without a blob.
pub(super) fn read_document<T: Default + DeserializeOwned>(
    text: Option<&[u8]>,
) -> Result<T, SyncError> {
    let Some(text) = text else {
        return Ok(T::default());
    };
    let document: Value = serde_json::from_slice(text).map_err(|_| SyncError::Unreadable)?;
    // The format first: a newer one may keep its values another way.
    match document["format"].as_f64() {
        Some(format) if format > FORMAT as f64 => Err(SyncError::UpdateNeeded),
        Some(format) if format == FORMAT as f64 => {
            serde_json::from_value(document).map_err(|_| SyncError::Unreadable)
        }
        _ => Err(SyncError::Unreadable),
    }
}

#[derive(Clone, Debug)]
pub struct WoofCloud {
    server: String,
    /// No cookies (reqwest's `cookies` feature is off), and no redirects, so
    /// the code can't be sent on to another server.
    http: reqwest::Client,
}

impl WoofCloud {
    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn new(server: impl Into<String>) -> Self {
        Self {
            server: server.into(),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(TIMEOUT)
                .build()
                .expect("the TLS backend starts"),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/sync/{path}", self.server)
    }

    /// A new account. Each call makes one.
    pub async fn make_code(&self) -> Result<SyncCode, SyncError> {
        let answer = send(self.http.post(self.url("accounts"))).await?;
        let account: NewAccount = read(answer).await?;
        SyncCode::parse(&account.code).map_err(|_| SyncError::NoAnswer)
    }

    /// Asks whether `code` exists.
    pub async fn check(&self, code: &SyncCode) -> Result<(), SyncError> {
        self.list(code).await.map(|_| ())
    }

    /// The keys of the account's blobs, with their versions.
    pub async fn list(&self, code: &SyncCode) -> Result<Vec<Listed>, SyncError> {
        let request = self.http.get(self.url("blobs")).bearer_auth(code);
        let list: List = read(send(request).await?).await?;
        Ok(list.blobs)
    }

    /// Steps 2 to 4 of a settings sync: the account's entries with `entries`
    /// merged in, saved there if that changed them.
    pub async fn sync(&self, code: &SyncCode, entries: &Entries) -> Result<Entries, SyncError> {
        let merged = self.update(code, SETTINGS, true, |text| {
            let remote = read_document::<Document>(text)?.values;
            let merged = merge(entries, &remote);
            let save =
                (merged != remote).then(|| json!({"format": FORMAT, "values": merged}).to_string());
            Ok((merged, save))
        });
        Ok(merged.await?.0)
    }

    /// Merges this device's data into `blob`. `merge` gets the blob's text, or
    /// `None` without one, and gives its result and the text to save, if that
    /// is another one. Returns the result and the blob's version. `exists` is
    /// false when the account's list doesn't have the blob.
    pub(super) async fn update<T>(
        &self,
        code: &SyncCode,
        key: &str,
        exists: bool,
        merge: impl Fn(Option<&[u8]>) -> Result<(T, Option<String>), SyncError>,
    ) -> Result<(T, u64), SyncError> {
        let url = self.url(&format!("blobs/{key}"));
        let mut blob: Option<Blob> = None;
        if exists {
            let answer = send(self.http.get(&url).bearer_auth(code)).await?;
            if answer.status() != StatusCode::NOT_FOUND {
                blob = Some(read(answer).await?);
            }
        }
        for _ in 0..=RETRIES {
            let (text, version) = match &blob {
                Some(blob) => (Some(code.open(key, &blob.data)?), blob.version),
                None => (None, 0),
            };
            let (merged, save) = merge(text.as_deref())?;
            let Some(save) = save else {
                return Ok((merged, version));
            };
            let body = json!({"data": code.seal(key, save.as_bytes()), "baseVersion": version});
            let request = self.http.put(&url).bearer_auth(code).json(&body);
            let answer = send(request).await?;
            if answer.status() != StatusCode::CONFLICT {
                let saved: Saved = read(answer).await?;
                return Ok((merged, saved.version));
            }
            let conflict: Conflict = answer.json().await.map_err(|_| SyncError::NoAnswer)?;
            blob = conflict.current;
        }
        Err(SyncError::Busy)
    }
}

async fn send(request: RequestBuilder) -> Result<Response, SyncError> {
    let answer = request.send().await.map_err(|_| SyncError::NoAnswer)?;
    match answer.status() {
        StatusCode::UNAUTHORIZED => Err(SyncError::UnknownCode),
        StatusCode::PAYLOAD_TOO_LARGE => Err(SyncError::TooLarge),
        _ => Ok(answer),
    }
}

async fn read<T: DeserializeOwned>(answer: Response) -> Result<T, SyncError> {
    let answer = answer.error_for_status().map_err(|_| SyncError::NoAnswer)?;
    if !answer.status().is_success() {
        // A redirect, which isn't followed.
        return Err(SyncError::NoAnswer);
    }
    answer.json().await.map_err(|_| SyncError::NoAnswer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> SyncCode {
        SyncCode::parse("7KQ2-M9XD-4FHT-0WCB").unwrap()
    }

    #[test]
    fn the_published_test_vector_matches() {
        let sealed = code().seal_with(&Default::default(), SETTINGS, br#"{"theme":"dark"}"#);
        assert_eq!(
            sealed,
            json!({"v": 1, "box": "AAAAAAAAAAAAAAAAlwHs12B3qehWOvQ8qDL3pusxI43HkDDGcdzHdnHWHcM="})
        );
        assert_eq!(
            code().open(SETTINGS, &sealed).unwrap(),
            br#"{"theme":"dark"}"#
        );
    }

    #[test]
    fn a_box_opens_only_with_its_code_and_untouched() {
        let sealed = code().seal(SETTINGS, b"{}");
        assert_ne!(
            sealed,
            code().seal(SETTINGS, b"{}"),
            "each save draws a new random nonce"
        );
        assert_eq!(code().open(SETTINGS, &sealed).unwrap(), b"{}");
        let elsewhere = code().open("woofmusic.other", &sealed);
        assert_eq!(elsewhere, Err(SyncError::Unreadable));
        let other = SyncCode::parse("0000-0000-0000-0000").unwrap();
        assert_eq!(other.open(SETTINGS, &sealed), Err(SyncError::Unreadable));
        for broken in [
            json!(null),
            json!({"v": 2, "box": sealed["box"]}),
            json!({"v": 1, "box": "not base64!"}),
            json!({"v": 1, "box": "AAAA"}),
            json!({"v": 1, "box": sealed["box"].as_str().unwrap().replacen(char::is_alphanumeric, "/", 1)}),
        ] {
            assert_eq!(
                code().open(SETTINGS, &broken),
                Err(SyncError::Unreadable),
                "{broken}"
            );
        }
    }

    #[test]
    fn an_account_has_the_same_name_in_both_apps() {
        let name = "a6fb37e844ffc6139b328d026d59fc33";
        assert_eq!(code().account_name("Pup@Example.com"), name);
    }

    #[test]
    fn codes_are_cleaned_up_like_woof_cloud_does() {
        let read = |typed| SyncCode::parse(typed).map(|code| code.to_string());
        let clean = Ok("W00F-DEM0-C0DE-2026".to_owned());
        assert_eq!(read("w00f dem0-c0de 2026"), clean);
        assert_eq!(read(" WOOF-DEMO-CODE-2O26\n"), clean);
        assert_eq!(
            read("iLiL 1111 1111 1111"),
            Ok("1111-1111-1111-1111".into())
        );
        for bad in [
            "",
            "W00F-DEM0-C0DE",
            "W00F-DEM0-C0DE-2026-7",
            "éééééééééééééééé",
        ] {
            assert_eq!(read(bad), Err(SyncError::BadCode), "{bad}");
        }
        assert!(!format!("{:?}", code()).contains("7KQ2"));
    }

    #[test]
    fn a_newer_format_asks_for_an_update_and_a_broken_document_is_an_error() {
        let read = |text: &str| {
            read_document::<Document>(Some(text.as_bytes())).map(|document| document.values)
        };
        assert_eq!(read(r#"{"format":1,"values":{}}"#), Ok(Entries::new()));
        // A newer format may keep its values another way.
        for newer in [r#"{"format":2,"values":[]}"#, r#"{"format":3}"#] {
            assert_eq!(read(newer), Err(SyncError::UpdateNeeded), "{newer}");
        }
        for broken in [
            "",
            "[]",
            r#"{"values":{}}"#,
            r#"{"format":1}"#,
            r#"{"format":"1","values":{}}"#,
            r#"{"format":1,"values":{"a":{"v":1}}}"#,
            r#"{"format":1,"values":{"a":{"t":1}}}"#,
        ] {
            assert_eq!(read(broken), Err(SyncError::Unreadable), "{broken}");
        }
    }

    #[test]
    fn unknown_values_are_saved_again_as_they_came() {
        let text = r#"{"a":{"v":0.30000000000000004,"t":1},"b":{"v":{"x":[null,true,-9007199254740993,"é\u0000"]},"t":2},"c":{"v":null,"t":9007199254740993}}"#;
        let document = format!(r#"{{"format":1,"values":{text}}}"#);
        let read: Document = read_document(Some(document.as_bytes())).unwrap();
        let merged = merge(&Entries::new(), &read.values);
        assert_eq!(serde_json::to_string(&merged).unwrap(), text);
    }
}
