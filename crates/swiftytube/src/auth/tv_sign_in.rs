//! `SwiftyTube/Shared/Auth/TVSignIn.swift`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Method, Request, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::core::swiftytube_log::SwiftyTubeLog;
use crate::networking::http_client::{HttpClient, HttpError, Session};
use crate::networking::inner_tube_decode::{JsonDict, as_string};
use crate::networking::retry_policy::random_u64;

/// Signs in as the YouTube TV app with a code the user enters on another
/// device; the app keeps the tokens.
#[derive(Clone)]
pub struct TVSignIn {
    session: Session,
}

/// What to show the user while they approve the sign-in on another device.
#[derive(Clone, Debug)]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_url: Url,
    device_code: String,
    pub interval: Duration,
    pub expires_at: Instant,
}

/// Swift `Tokens`; `Debug` is left out so they can't reach a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TVTokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Seconds since 1970.
    pub expires_at: u64,
}

impl TVTokens {
    /// Fewer than 60 seconds are left.
    pub fn is_expiring(&self) -> bool {
        self.expires_at < unix_now() + 60
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TVSignInError {
    #[error("The sign-in was declined")]
    Denied,
    #[error("The code expired before it was entered")]
    CodeExpired,
    /// The refresh token no longer works, so the user has to sign in again.
    #[error("The TV sign-in ended; sign in again")]
    SignedOut,
    #[error("TV sign-in failed: {0}")]
    Unexpected(String),
    /// An outage's error page.
    #[error("TV sign-in failed: unreadable reply")]
    Unreadable,
    #[error("TV sign-in failed: {0}")]
    Http(#[from] HttpError),
}

// The YouTube TV app's public OAuth client, as YouTube's own TV page and
// yt-dlp use it. Not a secret of this app's.
const CLIENT_ID: &str = "861556708454-d6dlm3lh05idd8npek18k6be8ba3oc68.apps.googleusercontent.com";
const CLIENT_SECRET: &str = "SboVhoG9s0rNafixCSGGKXAT";
const SCOPE: &str = "http://gdata.youtube.com https://www.googleapis.com/auth/youtube";
const CODE_URL: &str = "https://www.youtube.com/o/oauth2/device/code";
const TOKEN_URL: &str = "https://www.youtube.com/o/oauth2/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

impl Default for TVSignIn {
    fn default() -> Self {
        Self::new(Session::shared())
    }
}

impl TVSignIn {
    pub fn new(session: Session) -> Self {
        Self { session }
    }

    /// Asks for a code to show the user.
    pub async fn request_code(&self) -> Result<DeviceCode, TVSignInError> {
        let body = json!({
            "client_id": CLIENT_ID,
            "scope": SCOPE,
            "device_id": format!("{:016x}{:016x}", random_u64(), random_u64()),
            "device_model": "ytlr::",
        });
        let reply = self.post(CODE_URL, body).await?;
        let text = |key| as_string(reply.get(key)).map(str::to_owned);
        // The page is opened in the user's browser.
        let page = text("verification_url")
            .and_then(|url| Url::parse(&url).ok())
            .filter(|url| url.scheme() == "https");
        let (Some(user_code), Some(device_code), Some(verification_url)) =
            (text("user_code"), text("device_code"), page)
        else {
            let error = text("error").unwrap_or_else(|| "no code".into());
            return Err(TVSignInError::Unexpected(error));
        };
        Ok(DeviceCode {
            user_code,
            verification_url,
            device_code,
            interval: seconds(reply.get("interval"), 5.0, 1.0, 60.0),
            expires_at: Instant::now() + seconds(reply.get("expires_in"), 1800.0, 1.0, 86400.0),
        })
    }

    /// Waits until the user approves or declines the code; drop the future to
    /// stop waiting.
    pub async fn wait_for_tokens(&self, code: &DeviceCode) -> Result<TVTokens, TVSignInError> {
        let mut interval = code.interval;
        while Instant::now() < code.expires_at {
            tokio::time::sleep(interval).await;
            let body = json!({
                "client_id": CLIENT_ID,
                "client_secret": CLIENT_SECRET,
                "code": code.device_code,
                "grant_type": "http://oauth.net/grant_type/device/1.0",
            });
            let reply = match self.post(TOKEN_URL, body).await {
                Ok(reply) => reply,
                // A dropped connection or an outage isn't the user's answer.
                Err(error) => {
                    SwiftyTubeLog::debug(&format!("TV sign-in poll failed, asking again: {error}"));
                    continue;
                }
            };
            match as_string(reply.get("error")) {
                None => return tokens(&reply, None),
                Some("authorization_pending") => {}
                Some("slow_down") => interval += Duration::from_secs(5),
                Some("access_denied") => return Err(TVSignInError::Denied),
                Some("expired_token") => return Err(TVSignInError::CodeExpired),
                Some(error) => return Err(TVSignInError::Unexpected(error.to_owned())),
            }
        }
        Err(TVSignInError::CodeExpired)
    }

    /// A fresh access token for the same sign-in.
    pub async fn refresh(&self, old: &TVTokens) -> Result<TVTokens, TVSignInError> {
        let body = json!({
            "client_id": CLIENT_ID,
            "client_secret": CLIENT_SECRET,
            "refresh_token": old.refresh_token,
            "grant_type": "refresh_token",
        });
        let reply = self.post(TOKEN_URL, body).await?;
        match as_string(reply.get("error")) {
            None => tokens(&reply, Some(&old.refresh_token)),
            Some("invalid_grant") => Err(TVSignInError::SignedOut),
            Some(error) => Err(TVSignInError::Unexpected(error.to_owned())),
        }
    }

    /// Ends the sign-in on Google's side. Failures are ignored, since the app
    /// forgets the tokens anyway.
    pub async fn revoke(&self, tokens: &TVTokens) {
        let token: String = percent_encoding::utf8_percent_encode(
            &tokens.refresh_token,
            percent_encoding::NON_ALPHANUMERIC,
        )
        .collect();
        // In the body, not the address: addresses end up in logs.
        let mut request = request(REVOKE_URL, "application/x-www-form-urlencoded");
        *request.body_mut() = Some(format!("token={token}").into());
        let _ = HttpClient::data(request, &self.session).await;
    }

    async fn post(&self, url: &str, body: Value) -> Result<JsonDict, TVSignInError> {
        let mut request = request(url, "application/json");
        *request.body_mut() = Some(body.to_string().into());
        let response = HttpClient::data(request, &self.session).await?;
        // Google answers OAuth errors with a 4xx and a JSON body, so the body
        // decides.
        serde_json::from_slice(&response.data).map_err(|_| TVSignInError::Unreadable)
    }
}

fn request(url: &str, content_type: &'static str) -> Request {
    let url = Url::parse(url).expect("the addresses above are valid");
    let mut request = Request::new(Method::POST, url);
    *request.timeout_mut() = Some(Duration::from_secs(20));
    let value = reqwest::header::HeaderValue::from_static(content_type);
    (request.headers_mut()).insert(reqwest::header::CONTENT_TYPE, value);
    request
}

fn tokens(reply: &JsonDict, refresh_token: Option<&str>) -> Result<TVTokens, TVSignInError> {
    let access = as_string(reply.get("access_token")).filter(|token| !token.is_empty());
    let refresh = as_string(reply.get("refresh_token")).or(refresh_token);
    let (Some(access), Some(refresh)) = (access, refresh) else {
        return Err(TVSignInError::Unexpected("no token".into()));
    };
    let lifetime = seconds(reply.get("expires_in"), 3600.0, 0.0, 86400.0);
    Ok(TVTokens {
        access_token: access.to_owned(),
        refresh_token: refresh.to_owned(),
        expires_at: unix_now() + lifetime.as_secs(),
    })
}

/// Seconds from a reply, kept between `least` and `most`; `fallback` when
/// absent, not a number or not finite.
fn seconds(value: Option<&Value>, fallback: f64, least: f64, most: f64) -> Duration {
    let number = value.and_then(|value| match value {
        Value::String(text) => text.parse().ok(),
        value => value.as_f64(),
    });
    let number = number.filter(|it: &f64| it.is_finite()).unwrap_or(fallback);
    Duration::from_secs_f64(number.clamp(least, most))
}

fn unix_now() -> u64 {
    (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |now| now.as_secs())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::networking::http_client::HttpResponse;

    const CODE: &str = r#"{"device_code":"dev-1","user_code":"ABC-DEF","verification_url":"https://www.google.com/device","expires_in":1800,"interval":5}"#;

    /// Answers with `replies` in turn, and keeps what was sent.
    fn sign_in(replies: &[&str]) -> (TVSignIn, Arc<Mutex<Vec<Value>>>) {
        let mut replies: Vec<String> = replies.iter().rev().map(|it| (*it).into()).collect();
        let sent: Arc<Mutex<Vec<Value>>> = Arc::default();
        let log = sent.clone();
        let replies = Mutex::new(std::mem::take(&mut replies));
        let session = Session::mock(move |request| {
            let body = request.body().unwrap().as_bytes().unwrap();
            log.lock()
                .unwrap()
                .push(serde_json::from_slice(body).unwrap());
            HttpResponse {
                status: 200,
                data: replies.lock().unwrap().pop().unwrap().into_bytes(),
                ..HttpResponse::default()
            }
        });
        (TVSignIn::new(session), sent)
    }

    #[tokio::test(start_paused = true)]
    async fn a_code_then_tokens_once_approved() {
        let (sign_in, sent) = sign_in(&[
            CODE,
            r#"{"error":"authorization_pending"}"#,
            "<html>Service Unavailable</html>",
            r#"{"error":"slow_down"}"#,
            r#"{"access_token":"at-1","refresh_token":"rt-1","expires_in":3599}"#,
        ]);
        let code = sign_in.request_code().await.unwrap();
        assert_eq!(code.user_code, "ABC-DEF");
        let tokens = sign_in.wait_for_tokens(&code).await.ok().unwrap();
        assert_eq!(
            (&*tokens.access_token, &*tokens.refresh_token),
            ("at-1", "rt-1")
        );
        assert!(!tokens.is_expiring());
        assert_eq!(sent.lock().unwrap().last().unwrap()["code"], "dev-1");
    }

    #[tokio::test(start_paused = true)]
    async fn a_declined_or_expired_code_stops_the_wait() {
        let (declined, _) = sign_in(&[CODE, r#"{"error":"access_denied"}"#]);
        let code = declined.request_code().await.unwrap();
        let answer = declined.wait_for_tokens(&code).await;
        assert!(matches!(answer, Err(TVSignInError::Denied)));
        let (expired, _) = sign_in(&[CODE, r#"{"error":"expired_token"}"#]);
        let code = expired.request_code().await.unwrap();
        let answer = expired.wait_for_tokens(&code).await;
        assert!(matches!(answer, Err(TVSignInError::CodeExpired)));
    }

    #[tokio::test]
    async fn refreshing_keeps_the_refresh_token() {
        let old = TVTokens {
            access_token: "old".into(),
            refresh_token: "rt-1".into(),
            expires_at: 0,
        };
        assert!(old.is_expiring());
        let (works, _) = sign_in(&[r#"{"access_token":"at-2","expires_in":3599}"#]);
        let fresh = works.refresh(&old).await.ok().unwrap();
        assert_eq!(
            (&*fresh.access_token, &*fresh.refresh_token),
            ("at-2", "rt-1")
        );
        let (revoked, _) = sign_in(&[r#"{"error":"invalid_grant"}"#]);
        assert!(matches!(
            revoked.refresh(&old).await,
            Err(TVSignInError::SignedOut)
        ));
    }

    #[test]
    fn hostile_numbers_are_kept_in_range() {
        let interval = |value: Value| seconds(Some(&value), 5.0, 1.0, 60.0).as_secs();
        assert_eq!(interval(json!(1e300)), 60);
        assert_eq!(interval(json!(-3)), 1);
        assert_eq!(interval(json!("nan")), 5);
        assert_eq!(seconds(None, 5.0, 1.0, 60.0).as_secs(), 5);
    }
}
