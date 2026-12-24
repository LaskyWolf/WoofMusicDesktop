//! `Trop/Core/Account/TVSignInStore.swift` and its view: the TV sign-in on
//! the account page. The tokens live in the keyring.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use iced::widget::{Space, column, container, row, text};
use iced::{Element, Length, Task, font::Weight};
use swiftytube::auth::secure_store::SecureStore;
use swiftytube::auth::tv_sign_in::{DeviceCode, TVSignIn, TVSignInError, TVTokens};
use swiftytube::streaming::stream_cache::StreamCache;

use crate::{Message, recap, settings, theme, ui};

const KEY: &str = "tvSignInTokens";

/// The tokens; stream resolution asks it for a current access token.
pub struct Store {
    sign_in: TVSignIn,
    /// `None` in tests, which must not touch the real keyring.
    keyring: Option<SecureStore>,
    tokens: Mutex<Option<TVTokens>>,
    /// One refresh at a time.
    refreshing: tokio::sync::Mutex<()>,
}

static SHARED: LazyLock<Store> = LazyLock::new(|| {
    let keyring = (!cfg!(test)).then(|| SecureStore::new(crate::APP_ID));
    Store::new(TVSignIn::default(), keyring)
});

impl Store {
    fn new(sign_in: TVSignIn, keyring: Option<SecureStore>) -> Self {
        Self {
            sign_in,
            keyring,
            tokens: Mutex::default(),
            refreshing: tokio::sync::Mutex::default(),
        }
    }

    pub fn shared() -> &'static Self {
        &SHARED
    }

    /// Reads the saved sign-in; the keyring can take a moment.
    pub fn load(&self) {
        let Some(data) = (self.keyring.as_ref()).and_then(|keyring| keyring.load(KEY).ok()) else {
            return;
        };
        if let Ok(saved) = serde_json::from_slice(&data) {
            self.tokens().get_or_insert(saved);
        }
    }

    fn tokens(&self) -> MutexGuard<'_, Option<TVTokens>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_signed_in(&self) -> bool {
        self.tokens().is_some()
    }

    /// A current access token, refreshed shortly before it expires; `None`
    /// when signed out.
    pub async fn access_token(&self) -> Option<String> {
        let current = |tokens: &Option<TVTokens>| match tokens {
            Some(tokens) if tokens.is_expiring() => None,
            tokens => Some(tokens.as_ref().map(|it| it.access_token.clone())),
        };
        if let Some(answer) = current(&self.tokens()) {
            return answer;
        }
        let _turn = self.refreshing.lock().await;
        if let Some(answer) = current(&self.tokens()) {
            return answer;
        }
        let old = self.tokens().clone()?;
        let fresh = self.sign_in.refresh(&old).await;
        // A sign-out or a new sign-in while this was in flight wins.
        let is_same =
            (self.tokens().as_ref()).is_some_and(|it| it.refresh_token == old.refresh_token);
        if !is_same {
            return None;
        }
        match fresh {
            Ok(fresh) => {
                let token = fresh.access_token.clone();
                self.keep(fresh);
                Some(token)
            }
            Err(TVSignInError::SignedOut) => {
                log::info!("Google ended the TV sign-in");
                self.forget();
                None
            }
            Err(error) => {
                log::error!("Refreshing the TV sign-in failed: {error}");
                None
            }
        }
    }

    /// Signed in with a code the user approved.
    async fn finish(&self, code: DeviceCode) -> Result<(), String> {
        let tokens = self.sign_in.wait_for_tokens(&code).await;
        self.keep(tokens.map_err(|error| error.to_string())?);
        // Streams cached for an earlier TV account aren't this one's.
        StreamCache::shared().remove_signed_in_streams();
        Ok(())
    }

    fn keep(&self, tokens: TVTokens) {
        let json = serde_json::to_vec(&tokens).expect("tokens always serialize");
        *self.tokens() = Some(tokens);
        let saved = self
            .keyring
            .as_ref()
            .map(|keyring| keyring.save(&json, KEY));
        if let Some(Err(error)) = saved {
            log::error!("Saving the TV sign-in failed: {error}");
        }
    }

    fn forget(&self) -> Option<TVTokens> {
        let tokens = self.tokens().take();
        let deleted = self.keyring.as_ref().map(|keyring| keyring.delete(KEY));
        if let Some(Err(error)) = deleted {
            log::error!("Deleting the TV sign-in failed: {error}");
        }
        StreamCache::shared().remove_signed_in_streams();
        tokens
    }
}

#[derive(Default)]
pub struct State {
    phase: Phase,
    error: Option<String>,
}

#[derive(Default)]
enum Phase {
    /// Signed in or out, as the store says.
    #[default]
    Idle,
    /// Asking for a code, or waiting for the user to enter it. The handle
    /// stops that when the phase changes.
    Waiting(
        Option<DeviceCode>,
        #[allow(dead_code)] Option<iced::task::Handle>,
    ),
}

#[derive(Clone, Debug)]
pub enum Msg {
    Start,
    Code(Result<DeviceCode, String>),
    Finished(Result<(), String>),
    Cancel,
    SignOut,
    CopyCode,
    OpenPage,
}

fn message(message: Msg) -> Message {
    Message::Profile(recap::Msg::Tv(message))
}

impl State {
    pub fn update(&mut self, msg: Msg) -> Task<Message> {
        let store = Store::shared();
        match msg {
            Msg::Start => {
                self.error = None;
                let code = async {
                    let code = store.sign_in.request_code().await;
                    code.map_err(|error| error.to_string())
                };
                self.wait(None, Task::perform(code, |code| message(Msg::Code(code))))
            }
            Msg::Code(Ok(code)) => {
                let finish = store.finish(code.clone());
                let finish = Task::perform(finish, |result| message(Msg::Finished(result)));
                self.wait(Some(code), finish)
            }
            Msg::Code(Err(error)) | Msg::Finished(Err(error)) => {
                log::error!("TV sign-in failed: {error}");
                self.phase = Phase::Idle;
                self.error = Some(error);
                Task::none()
            }
            Msg::Finished(Ok(())) | Msg::Cancel => {
                self.phase = Phase::Idle;
                Task::none()
            }
            Msg::SignOut => match store.forget() {
                Some(tokens) => {
                    let revoke = async move { store.sign_in.revoke(&tokens).await };
                    Task::perform(revoke, |()| Message::Noop)
                }
                None => Task::none(),
            },
            Msg::CopyCode => match &self.phase {
                Phase::Waiting(Some(code), _) => iced::clipboard::write(code.user_code.clone()),
                _ => Task::none(),
            },
            Msg::OpenPage => {
                if let Phase::Waiting(Some(code), _) = &self.phase {
                    crate::comments::comments::open_link(code.verification_url.as_str());
                }
                Task::none()
            }
        }
    }

    fn wait(&mut self, code: Option<DeviceCode>, task: Task<Message>) -> Task<Message> {
        let (task, handle) = task.abortable();
        self.phase = Phase::Waiting(code, Some(handle.abort_on_drop()));
        task
    }

    /// The card under Sign Out.
    pub fn card<'a>(&'a self) -> Element<'a, Message> {
        const EXPLANATION: &str = "Woof Music also asks the YouTube TV app for each song and \
            plays its stream when it sounds better. A YouTube Premium account can get \
            higher-quality audio this way.";
        let body: Element<'a, Message> = match &self.phase {
            Phase::Waiting(None, _) => line(
                "Getting a code…",
                ui::pill_button("Cancel", message(Msg::Cancel)),
            ),
            Phase::Waiting(Some(code), _) => waiting(code),
            Phase::Idle if Store::shared().is_signed_in() => line(
                "Signed In",
                ui::pill_button("Sign Out", message(Msg::SignOut)),
            ),
            Phase::Idle => line(
                "For YouTube Premium audio quality",
                ui::pill_button("Sign In with a Code", message(Msg::Start)),
            ),
        };
        let error = (self.error.as_ref()).map(|error| {
            let color = theme::readable(theme::CLOSE);
            container(text(error).size(13).color(color)).padding([8, 18])
        });
        column![
            Space::new().height(24),
            ui::section_title("TV Sign-In"),
            Space::new().height(12),
            settings::group(vec![container(body).padding([12, 18]).into()]),
        ]
        .push(error)
        .push(container(settings::caption(EXPLANATION)).padding([8, 18]))
        .into()
    }
}

fn line<'a>(title: &'a str, action: Element<'a, Message>) -> Element<'a, Message> {
    row![text(title).size(15).width(Length::Fill), action]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .into()
}

fn waiting(code: &DeviceCode) -> Element<'_, Message> {
    let url = &code.verification_url;
    let address = format!("{}{}", url.host_str().unwrap_or_default(), url.path());
    column![
        text(code.user_code.as_str())
            .size(32)
            .font(theme::weight(Weight::Bold)),
        text(format!(
            "Open {address} on any device, sign in to your Google account, and enter this code."
        ))
        .size(14)
        .color(theme::secondary()),
        row![
            ui::accent_button("Open Sign-In Page", None, Some(message(Msg::OpenPage))),
            ui::pill_button("Copy Code", message(Msg::CopyCode)),
            ui::pill_button("Cancel", message(Msg::Cancel)),
        ]
        .spacing(8)
        .wrap(),
    ]
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftytube::networking::http_client::{HttpResponse, Session};

    fn store(reply: &'static str) -> Store {
        let session = Session::mock(move |_| HttpResponse {
            status: 200,
            data: reply.into(),
            ..HttpResponse::default()
        });
        let store = Store::new(TVSignIn::new(session), None);
        store.keep(TVTokens {
            access_token: "old".into(),
            refresh_token: "refresh".into(),
            expires_at: 0,
        });
        store
    }

    #[test]
    fn an_expired_token_is_renewed_and_a_revoked_one_signs_out() {
        let wait = iced::futures::executor::block_on::<std::pin::Pin<Box<dyn Future<Output = _>>>>;
        let renewed = store(r#"{"access_token":"new","expires_in":3600}"#);
        assert_eq!(
            wait(Box::pin(renewed.access_token())).as_deref(),
            Some("new")
        );
        assert!(renewed.is_signed_in());
        let revoked = store(r#"{"error":"invalid_grant"}"#);
        assert_eq!(wait(Box::pin(revoked.access_token())), None);
        assert!(!revoked.is_signed_in());
        let outage = store("<html>");
        assert_eq!(wait(Box::pin(outage.access_token())), None);
        assert!(outage.is_signed_in(), "an outage keeps the sign-in");
    }
}
