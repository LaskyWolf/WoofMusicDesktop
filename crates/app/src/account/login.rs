//! Google sign-in in a webview, run as its own process (`woofmusic --login`)
//! so tao's GTK loop never shares a process with iced's. Prints the session
//! as `AuthState` JSON on stdout, or exits 1 without one.
//!
//! `woofmusic --refresh` reads a saved `AuthState` on stdin and renews its
//! rotating tokens in a hidden webview (SwiftyTube `SessionTokenRefresher`).

use std::collections::BTreeMap;
use std::process::exit;
use std::time::{Duration, Instant};

use swiftytube::auth::auth_state::AuthState;
use swiftytube::auth::cookie_harvest::{self, Cookie};
use swiftytube::auth::login_webview_harvest as harvest;
use swiftytube::auth::session_token_refresher as refresher;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

/// The sign-in webview and what its polling has seen so far.
struct Login {
    webview: WebView,
    /// The saved session being renewed (`--refresh`), or none for a sign-in.
    base: Option<AuthState>,
    refresh: bool,
    proxy: EventLoopProxy<String>,
    started: Instant,
    landed_at: Option<Instant>,
    attempt: u32,
    session: Option<(BTreeMap<String, String>, String)>,
}

pub fn run(refresh: bool) -> ! {
    let base: Option<AuthState> = refresh
        .then(|| serde_json::from_reader(std::io::stdin()).unwrap_or_else(|error| fail(&error)));
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Sign in to YouTube Music")
        .with_inner_size(LogicalSize::new(480.0, 720.0))
        .with_visible(!refresh)
        .build(&event_loop)
        .unwrap_or_else(|error| fail(&error));
    let webview = webview(&window);
    open(&webview, base.as_ref());

    let started = Instant::now();
    let mut next_tick = started + Duration::from_secs(1);
    let mut login = Login {
        webview,
        base,
        refresh,
        proxy: event_loop.create_proxy(),
        started,
        landed_at: None,
        attempt: 0,
        session: None,
    };
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(next_tick);
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => exit(1),
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) if login.session.is_none() => {
                next_tick += Duration::from_secs(1);
                *flow = ControlFlow::WaitUntil(next_tick);
                login.tick();
            }
            // The page answered with the data sync id: the session is whole.
            Event::UserEvent(result) => login.finish(&result),
            _ => {}
        }
    })
}

/// The incognito webview inside `window`.
fn webview(window: &Window) -> WebView {
    // Incognito: nothing of the sign-in stays on disk, and the next sign-in
    // asks for an account again.
    let builder = WebViewBuilder::new()
        .with_user_agent(harvest::USER_AGENT)
        .with_incognito(true);
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("tao windows have a vbox"))
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(window);
    webview.unwrap_or_else(|error| fail(&error))
}

/// Opens Google's sign-in, or, to renew `base`, its entry page with `base`'s cookies set.
fn open(webview: &WebView, base: Option<&AuthState>) {
    let Some(base) = base else {
        return load(webview, harvest::LOGIN_URL);
    };
    for (name, value) in &base.cookies {
        let cookie = wry::cookie::Cookie::build((name.as_str(), value.as_str()))
            .domain(refresher::seed_domain(name))
            .path("/")
            .secure(true)
            .build();
        let _ = webview.set_cookie(&cookie);
    }
    load(webview, refresher::LOGIN_ENTRY_URL);
}

impl Login {
    /// Once a second until the session is whole.
    fn tick(&mut self) {
        if !self.landed() {
            return;
        }
        let store = cookies(&self.webview);
        if let Some(base) = &self.base {
            return refreshed(base, &store, self.landed_at);
        }
        self.attempt += 1;
        let (cookies, sapisid) = cookie_harvest::select(&store);
        if harvest::is_complete(self.attempt, &cookies, sapisid.as_deref()) {
            self.session = sapisid.map(|sapisid| (cookies, sapisid));
            let proxy = self.proxy.clone();
            let _ = self.webview.evaluate_script_with_callback(
                harvest::DATA_SYNC_ID_SCRIPT,
                move |result| {
                    let _ = proxy.send_event(result);
                },
            );
        } else if self.attempt >= harvest::MAX_ATTEMPTS {
            exit(1);
        }
    }

    /// True once the webview reached YouTube Music.
    fn landed(&mut self) -> bool {
        if self.landed_at.is_some() {
            return true;
        }
        if self.webview.url().is_ok_and(|url| harvest::landed(&url)) {
            self.landed_at = Some(Instant::now());
            return true;
        }
        if self.refresh && self.started.elapsed().as_secs() >= u64::from(refresher::POLL_SECONDS) {
            // Google did not accept the session: a real sign-in is needed.
            exit(1);
        }
        // Signing in takes the user as long as it takes.
        false
    }

    /// Prints the session with the data sync id the page sent back.
    fn finish(&mut self, result: &str) {
        let Some((cookies, sapisid)) = self.session.take() else {
            return;
        };
        // The script's value comes back as JSON: `"id"` or `""`.
        let data_sync_id = serde_json::from_str::<String>(result)
            .ok()
            .filter(|id| !id.is_empty());
        print(AuthState {
            visitor_data: cookies.get("visitor_data").cloned(),
            cookies,
            sapisid: Some(sapisid),
            data_sync_id,
        });
    }
}

/// Prints `base` with the cookies Google reissued, once the page settled.
fn refreshed(base: &AuthState, store: &[Cookie], landed_at: Option<Instant>) {
    if landed_at.is_some_and(|at| at.elapsed().as_secs() >= u64::from(refresher::SETTLE_SECONDS)) {
        let cookies = refresher::reissued(&base.cookies, store);
        if cookies.is_empty() {
            exit(1);
        }
        print(AuthState {
            visitor_data: cookies.get("visitor_data").cloned(),
            cookies,
            ..base.clone()
        });
    }
}

fn load(webview: &WebView, url: &str) {
    webview.load_url(url).unwrap_or_else(|error| fail(&error));
}

fn cookies(webview: &WebView) -> Vec<Cookie> {
    webview
        .cookies()
        .unwrap_or_default()
        .into_iter()
        .map(|cookie| Cookie {
            name: cookie.name().to_owned(),
            value: cookie.value().to_owned(),
            domain: cookie.domain().unwrap_or_default().to_owned(),
        })
        .collect()
}

fn print(auth: AuthState) -> ! {
    println!(
        "{}",
        serde_json::to_string(&auth).expect("AuthState serializes")
    );
    exit(0)
}

fn fail(error: &dyn std::fmt::Display) -> ! {
    eprintln!("{error}");
    exit(1)
}
