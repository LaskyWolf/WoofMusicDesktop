//! `SwiftyTube/Music/Client/InnerTubeClient+Uploads.swift` with its models and
//! `UploadedLibraryParser`: the account's own files on YouTube Music.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use reqwest::{Method, Request, Url};

use super::http_client::{HttpClient, HttpError};
use super::inner_tube_client::{BrowseArgs, InnerTubeClient};
use super::inner_tube_client_lyrics::objects;
use super::inner_tube_decode::{InnerTubeDecode, JsonDict, as_dict, as_dict_list, as_string};
use super::inner_tube_error::InnerTubeError;
use super::inner_tube_json::InnerTubeJSON;
use super::request_builder::RequestBuilder;
use super::retry_policy::RetryPolicy;
use crate::core::youtube_client::YouTubeClient;
use crate::formatting::duration_format::DurationFormat;

/// A song the account uploaded to YouTube Music.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UploadedSong {
    pub video_id: String,
    /// Id for `delete_upload`; None when the row carries no delete command.
    pub entity_id: Option<String>,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration: i64,
    pub thumbnail_url: Option<String>,
}

/// Why an upload was refused, before or after it was sent.
#[derive(Debug, thiserror::Error)]
pub enum MusicUploadError {
    #[error("Sign in to upload music")]
    SignInRequired,
    #[error("YouTube Music takes mp3, m4a, wma, flac, ogg and opus files")]
    UnsupportedFileType,
    #[error("The file is empty")]
    EmptyFile,
    #[error("The file is 300 MB or larger")]
    FileTooLarge,
    #[error("The file can't be read")]
    FileUnreadable,
    /// HTTP 409.
    #[error("This file is already in your uploads")]
    AlreadyUploaded,
    /// The start request came back without a usable `X-Goog-Upload-URL`.
    #[error("YouTube Music didn't accept the upload")]
    NoUploadUrl,
    #[error("Upload failed (HTTP {0})")]
    Http(u16),
    #[error(transparent)]
    Connection(#[from] HttpError),
    #[error(transparent)]
    InnerTube(#[from] InnerTubeError),
}

/// Browse id and limits for YouTube Music uploads.
pub struct MusicUploads;

impl MusicUploads {
    pub const SONGS_BROWSE_ID: &'static str = "FEmusic_library_privately_owned_tracks";
    /// The kind YouTube Music gives an uploaded song.
    pub const VIDEO_TYPE: &'static str = "MUSIC_VIDEO_TYPE_PRIVATELY_OWNED_TRACK";
    /// What YouTube Music accepts.
    pub const EXTENSIONS: [&'static str; 6] = ["mp3", "m4a", "wma", "flac", "ogg", "opus"];
    /// Files must be smaller than this.
    pub const MAX_BYTES: u64 = 300 * 1024 * 1024;

    /// Checks a file before any request, as YouTube Music would refuse it.
    pub fn validate(file: &Path, size: u64) -> Result<(), MusicUploadError> {
        let extension = file.extension().and_then(|it| it.to_str()).unwrap_or("");
        if !Self::EXTENSIONS.contains(&extension.to_lowercase().as_str()) {
            Err(MusicUploadError::UnsupportedFileType)
        } else if size == 0 {
            Err(MusicUploadError::EmptyFile)
        } else if size >= Self::MAX_BYTES {
            Err(MusicUploadError::FileTooLarge)
        } else {
            Ok(())
        }
    }

    /// The upload session URL, if it is an HTTPS upload.youtube.com URL
    /// without credentials: it is sent the sign-in.
    fn validated_upload_url(value: &str) -> Option<Url> {
        let url = Url::parse(value).ok()?;
        let is_youtube = url.scheme() == "https"
            && url.host_str() == Some("upload.youtube.com")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && (url.path() == "/" || url.path().starts_with("/upload/"));
        is_youtube.then_some(url)
    }
}

/// How long one file may take to send: 300 MB at 0.7 Mbit/s.
const SEND_TIMEOUT: Duration = Duration::from_secs(60 * 60);

impl InnerTubeClient {
    /// The session can browse and change uploads.
    pub fn can_manage_uploads(&self) -> bool {
        let auth = self.current_auth();
        auth.sapisid.is_some() && !auth.cookies.is_empty()
    }

    /// Every uploaded song as YouTube Music lists them, all pages.
    pub async fn uploaded_songs(&self) -> Result<Vec<UploadedSong>, MusicUploadError> {
        const MAX_PAGES: usize = 50;
        if !self.can_manage_uploads() {
            return Err(MusicUploadError::SignInRequired);
        }
        let truncated =
            |why: &str| MusicUploadError::InnerTube(InnerTubeError::TruncatedResponse(why.into()));
        let mut songs = Vec::new();
        let mut args = BrowseArgs::id(MusicUploads::SONGS_BROWSE_ID);
        let mut seen_tokens = HashSet::new();
        loop {
            args.client = Some(YouTubeClient::WEB_REMIX);
            let page = self.browse(args).await?;
            songs.extend(rows(&page).into_iter().filter_map(uploaded_song));
            let Some(token) = continuation_token(&page) else {
                break;
            };
            if !seen_tokens.insert(token.to_owned()) {
                return Err(truncated("uploads: repeated continuation token"));
            }
            if seen_tokens.len() >= MAX_PAGES {
                return Err(truncated("uploads: too many pages"));
            }
            args = BrowseArgs {
                continuation: Some(token.to_owned()),
                ..BrowseArgs::default()
            };
        }
        let mut seen = HashSet::new();
        songs.retain(|song: &UploadedSong| seen.insert(song.video_id.clone()));
        Ok(songs)
    }

    /// Uploads an audio file to the account, streamed from disk.
    pub async fn upload_song(&self, path: &Path) -> Result<(), MusicUploadError> {
        if !self.can_manage_uploads() {
            return Err(MusicUploadError::SignInRequired);
        }
        let unreadable = |_| MusicUploadError::FileUnreadable;
        let file = tokio::fs::File::open(path).await.map_err(unreadable)?;
        let size = file.metadata().await.map_err(unreadable)?.len();
        MusicUploads::validate(path, size)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();

        let url = Url::parse("https://upload.youtube.com/upload/usermusic/http?authuser=0")
            .expect("a valid address");
        let mut start = self.upload_request(url);
        let headers = start.headers_mut();
        headers.insert("X-Goog-Upload-Command", "start".parse().unwrap());
        headers.insert("X-Goog-Upload-Protocol", "resumable".parse().unwrap());
        headers.insert("X-Goog-Upload-Header-Content-Length", size.into());
        *start.body_mut() = Some(format!("filename={}", form_encoded(&name)).into());
        let started = HttpClient::data(start, self.session()).await?;
        self.absorb_rotated_cookies(&started.headers);
        if !(200..=299).contains(&started.status) {
            return Err(MusicUploadError::Http(started.status));
        }
        let url = (started.headers.get("X-Goog-Upload-URL"))
            .and_then(|url| MusicUploads::validated_upload_url(url.to_str().ok()?))
            .ok_or(MusicUploadError::NoUploadUrl)?;

        let mut send = self.upload_request(url);
        *send.timeout_mut() = Some(SEND_TIMEOUT);
        let headers = send.headers_mut();
        headers.insert("X-Goog-Upload-Command", "upload, finalize".parse().unwrap());
        headers.insert("X-Goog-Upload-Offset", "0".parse().unwrap());
        headers.insert(reqwest::header::CONTENT_LENGTH, size.into());
        *send.body_mut() = Some(file.into());
        let sent = HttpClient::data(send, self.session()).await?;
        self.absorb_rotated_cookies(&sent.headers);
        match sent.status {
            200..=299 => Ok(()),
            409 => Err(MusicUploadError::AlreadyUploaded),
            status => Err(MusicUploadError::Http(status)),
        }
    }

    /// Deletes an uploaded song by its `entity_id`. Can't be undone.
    pub async fn delete_upload(&self, entity_id: &str) -> Result<(), MusicUploadError> {
        if !self.can_manage_uploads() {
            return Err(MusicUploadError::SignInRequired);
        }
        let client = YouTubeClient::WEB_REMIX;
        let mut body = JsonDict::new();
        body.insert("context".into(), self.context_dict(Some(&client), None));
        body.insert("entityId".into(), entity_id.into());
        let endpoint = "music/delete_privately_owned_entity";
        self.post(endpoint, body, Some(client), RetryPolicy::SINGLE_ATTEMPT)
            .await?;
        Ok(())
    }

    /// The WEB_REMIX headers music.youtube.com sends to upload.youtube.com.
    fn upload_request(&self, url: Url) -> Request {
        let mut request = Request::new(Method::POST, url);
        let headers = request.headers_mut();
        let form = "application/x-www-form-urlencoded;charset=utf-8";
        headers.insert(reqwest::header::CONTENT_TYPE, form.parse().unwrap());
        headers.insert("X-Goog-Api-Format-Version", "1".parse().unwrap());
        headers.insert("X-Goog-AuthUser", "0".parse().unwrap());
        let config = self.config();
        headers.insert("Origin", config.service.origin().parse().unwrap());
        let auth = self.current_auth();
        RequestBuilder::apply_headers(headers, &config, &YouTubeClient::WEB_REMIX, &auth, None);
        request
    }
}

/// Only unreserved characters stay as they are.
fn form_encoded(value: &str) -> String {
    const KEPT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(value, KEPT).to_string()
}

// MARK: - The uploaded songs page

fn shelves(page: &JsonDict) -> Vec<&JsonDict> {
    let contents = as_dict(page.get("contents")).into_iter();
    let mut found: Vec<&JsonDict> = contents
        .flat_map(|contents| {
            ["musicShelfRenderer", "musicPlaylistShelfRenderer"]
                .into_iter()
                .flat_map(|key| objects(key, contents))
        })
        .collect();
    if let Some(more) = as_dict(page.get("continuationContents")) {
        let keys = ["musicShelfContinuation", "musicPlaylistShelfContinuation"];
        found.extend(keys.iter().filter_map(|key| as_dict(more.get(*key))));
    }
    found
}

fn items(shelf: &JsonDict) -> Vec<&JsonDict> {
    (as_dict_list(shelf.get("contents")).or_else(|| as_dict_list(shelf.get("items"))))
        .unwrap_or_default()
}

/// Rows from `onResponseReceivedActions` continuations.
fn appended(page: &JsonDict) -> Vec<&JsonDict> {
    (as_dict_list(page.get("onResponseReceivedActions")).unwrap_or_default())
        .into_iter()
        .filter_map(|action| as_dict(action.get("appendContinuationItemsAction")))
        .filter_map(|append| as_dict_list(append.get("continuationItems")))
        .flatten()
        .collect()
}

fn rows(page: &JsonDict) -> Vec<&JsonDict> {
    let mut rows: Vec<&JsonDict> = shelves(page).into_iter().flat_map(items).collect();
    rows.extend(appended(page));
    rows
}

/// The next page's token, from either continuation style.
fn continuation_token(page: &JsonDict) -> Option<&str> {
    let of_row = |row| {
        let path = [
            "continuationItemRenderer",
            "continuationEndpoint",
            "continuationCommand",
            "token",
        ];
        InnerTubeDecode::string(&path, row)
    };
    (shelves(page).into_iter())
        .find_map(|shelf| InnerTubeDecode::continuation_token(Some(shelf)))
        .or_else(|| rows(page).into_iter().find_map(of_row))
}

/// One uploaded song's row; None for the "Shuffle all" row, which has no menu,
/// and rows that aren't songs.
fn uploaded_song(item: &JsonDict) -> Option<UploadedSong> {
    let row = as_dict(item.get("musicResponsiveListItemRenderer"))?;
    row.get("menu")?;
    let title = InnerTubeJSON::runs_text(column(row, 0)).filter(|title| !title.is_empty())?;
    let duration = InnerTubeJSON::runs_text(fixed_column(row)).unwrap_or_default();
    let delete = objects("musicDeletePrivatelyOwnedEntityCommand", row);
    Some(UploadedSong {
        video_id: video_id(row)?.to_owned(),
        entity_id: (delete.first())
            .and_then(|command| as_string(command.get("entityId")))
            .map(str::to_owned),
        title,
        artists: names(column(row, 1)),
        album: names(column(row, 2)).into_iter().next(),
        duration: DurationFormat::parse_clock(duration.trim()).unwrap_or(0),
        thumbnail_url: InnerTubeJSON::music_thumbnail_url(row),
    })
}

fn column(row: &JsonDict, index: usize) -> Option<&JsonDict> {
    let column = as_dict_list(row.get("flexColumns"))?
        .into_iter()
        .nth(index)?;
    let flex = as_dict(column.get("musicResponsiveListItemFlexColumnRenderer"))
        .or_else(|| as_dict(column.get("musicResponsiveListItemColumnRenderer")))?;
    as_dict(flex.get("text"))
}

fn fixed_column(row: &JsonDict) -> Option<&JsonDict> {
    let column = as_dict_list(row.get("fixedColumns"))?.into_iter().next()?;
    let path = ["musicResponsiveListItemFixedColumnRenderer", "text"];
    InnerTubeDecode::dict(&path, column)
}

/// From the queue-add command, the row data or a play endpoint.
fn video_id(row: &JsonDict) -> Option<&str> {
    let queue = objects("queueAddEndpoint", row);
    let watch = objects("watchEndpoint", row);
    (queue.first())
        .and_then(|add| InnerTubeDecode::string(&["queueTarget", "videoId"], add))
        .or_else(|| InnerTubeDecode::string(&["playlistItemData", "videoId"], row))
        .or_else(|| as_string(watch.first()?.get("videoId")))
}

/// Run texts, separators left out.
fn names(text: Option<&JsonDict>) -> Vec<String> {
    const SEPARATORS: [&str; 6] = ["", "•", "·", "&", ",", "and"];
    (InnerTubeJSON::raw_runs(text).into_iter())
        .filter_map(|run| Some(as_string(run.get("text"))?.trim()))
        .filter(|name| !SEPARATORS.contains(&name.to_lowercase().as_str()))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::auth::auth_state::AuthState;
    use crate::core::swiftytube_config::SwiftyTubeConfig;
    use crate::networking::http_client::{HttpResponse, Session};

    const SESSION: &str = "https://upload.youtube.com/upload/usermusic/http?upload_id=1";

    type Sent = Arc<Mutex<Vec<(Url, reqwest::header::HeaderMap, Vec<u8>)>>>;

    /// Answers the nth request (from 1) with `reply(n)`, and keeps them all.
    fn client(
        signed_in: bool,
        reply: impl Fn(usize) -> HttpResponse + Send + Sync + 'static,
    ) -> (InnerTubeClient, Sent) {
        let sent: Sent = Arc::default();
        let log = sent.clone();
        let session = Session::mock(move |request| {
            let body = request.body().and_then(|body| body.as_bytes());
            let body = body.unwrap_or_default().to_vec();
            let mut log = log.lock().unwrap();
            log.push((request.url().clone(), request.headers().clone(), body));
            reply(log.len())
        });
        let auth = if signed_in {
            AuthState {
                sapisid: Some("stub".into()),
                cookies: [("SAPISID".to_owned(), "stub".to_owned())].into(),
                ..AuthState::default()
            }
        } else {
            AuthState::guest()
        };
        let client = InnerTubeClient::with_session(SwiftyTubeConfig::music(), auth, session);
        (client, sent)
    }

    fn answer(status: u16, upload_url: Option<&str>) -> HttpResponse {
        let mut response = HttpResponse {
            status,
            data: b"{}".to_vec(),
            ..HttpResponse::default()
        };
        if let Some(url) = upload_url {
            (response.headers).insert("X-Goog-Upload-URL", url.parse().unwrap());
        }
        response
    }

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("woof-uploads-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn only_what_youtube_music_takes_passes() {
        let check = |name: &str, size| MusicUploads::validate(Path::new(name), size);
        assert!(check("song.mp3", 10).is_ok() && check("mix.song.OpUs", 10).is_ok());
        for name in ["song.wav", "song.opus.wav", "song"] {
            assert!(check(name, 10).is_err(), "{name}");
        }
        assert!(check("song.mp3", 0).is_err());
        assert!(check("song.mp3", MusicUploads::MAX_BYTES).is_err());
        assert!(check("song.mp3", MusicUploads::MAX_BYTES - 1).is_ok());
    }

    #[test]
    fn only_youtubes_upload_address_is_followed() {
        let ok = |url| MusicUploads::validated_upload_url(url).is_some();
        assert!(ok(SESSION) && ok("https://upload.youtube.com/?upload_id=a"));
        for url in [
            "http://upload.youtube.com/upload/x",
            "https://upload.youtube.com.evil.test/upload/x",
            "https://user:pass@upload.youtube.com/upload/x",
            "https://upload.youtube.com:8443/upload/x",
            "https://upload.youtube.com/elsewhere",
        ] {
            assert!(!ok(url), "{url}");
        }
    }

    #[tokio::test]
    async fn an_upload_opens_a_session_then_sends_the_file() {
        let song = file("Demo Track & Co+1.mp3", &[7; 200]);
        let (client, sent) = client(true, |n| answer(200, (n == 1).then_some(SESSION)));
        client.upload_song(&song).await.unwrap();
        let sent = sent.lock().unwrap();
        let [(_, start, name), (url, send, _)] = &sent[..] else {
            panic!("two requests, not {}", sent.len());
        };
        assert_eq!(start["X-Goog-Upload-Header-Content-Length"], "200");
        assert_eq!(start["Origin"], "https://music.youtube.com");
        assert!(start.contains_key("Authorization"));
        assert_eq!(name, b"filename=Demo%20Track%20%26%20Co%2B1.mp3");
        assert_eq!(url.as_str(), SESSION);
        assert_eq!(send["X-Goog-Upload-Command"], "upload, finalize");
        assert_eq!(send["Content-Length"], "200");
    }

    #[tokio::test]
    async fn a_refused_upload_says_why() {
        let song = file("refused.mp3", &[1]);
        let (twice, _) = client(true, |n| {
            answer(if n == 1 { 200 } else { 409 }, (n == 1).then_some(SESSION))
        });
        let error = twice.upload_song(&song).await.unwrap_err();
        assert!(matches!(error, MusicUploadError::AlreadyUploaded));

        let (foreign, sent) = client(true, |_| {
            answer(200, Some("https://collector.test/upload/x"))
        });
        let error = foreign.upload_song(&song).await.unwrap_err();
        assert!(matches!(error, MusicUploadError::NoUploadUrl));
        assert_eq!(
            sent.lock().unwrap().len(),
            1,
            "the sign-in goes nowhere else"
        );

        let (guest, sent) = client(false, |_| answer(200, None));
        assert!(guest.upload_song(&song).await.is_err());
        assert!(guest.uploaded_songs().await.is_err());
        assert!(guest.delete_upload("t_po_x").await.is_err());
        assert!(sent.lock().unwrap().is_empty());
    }

    fn row(id: &str, title: &str) -> Value {
        let text = |text: &str| {
            json!({ "musicResponsiveListItemFlexColumnRenderer": {
                "text": { "runs": [{ "text": text }] } } })
        };
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": id },
            "flexColumns": [text(title), text("Me"), text("Album")],
            "fixedColumns": [{ "musicResponsiveListItemFixedColumnRenderer": {
                "text": { "runs": [{ "text": "1:05" }] } } }],
            "menu": { "items": [{ "musicDeletePrivatelyOwnedEntityCommand": {
                "entityId": format!("t_po_{id}") } }] },
        } })
    }

    #[tokio::test]
    async fn every_page_of_uploads_once() {
        let first = json!({ "contents": { "a": { "musicShelfRenderer": {
            "contents": [
                { "musicResponsiveListItemRenderer": { "flexColumns": [] } },
                row("one", "One"),
            ],
            "continuations": [{ "nextContinuationData": { "continuation": "page-2" } }],
        } } } });
        let second = json!({ "continuationContents": { "musicShelfContinuation": {
            "contents": [row("one", "One"), row("two", "Two")],
        } } });
        let pages = [first, second].map(|page| page.to_string().into_bytes());
        let (client, sent) = client(true, move |n| HttpResponse {
            status: 200,
            data: pages[n.min(2) - 1].clone(),
            ..HttpResponse::default()
        });
        let songs = client.uploaded_songs().await.unwrap();
        let expected = |id: &str, title: &str| UploadedSong {
            video_id: id.into(),
            entity_id: Some(format!("t_po_{id}")),
            title: title.into(),
            artists: vec!["Me".into()],
            album: Some("Album".into()),
            duration: 65,
            thumbnail_url: None,
        };
        assert_eq!(songs, [expected("one", "One"), expected("two", "Two")]);
        let last: Value = serde_json::from_slice(&sent.lock().unwrap()[1].2).unwrap();
        assert_eq!(last["continuation"], "page-2");
    }
}
