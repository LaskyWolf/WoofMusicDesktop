//! The window's background: the desktop blurred behind a dark tint where the
//! system offers a blur (KWin's blur on Wayland, Mica on Windows 11), plain
//! black elsewhere. `WOOF_BLUR=0` keeps it black.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::{Color, Task};

/// Set once the system blurs what is behind the window.
static BLURRED: AtomicBool = AtomicBool::new(false);

fn allowed() -> bool {
    std::env::var("WOOF_BLUR").map_or(true, |v| v != "0")
}

/// The window is made transparent (decided before it opens).
pub fn transparent() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        // Linux: see-through even without a blur, for the rounded corners.
        let answer = allowed() && (cfg!(windows) || cfg!(target_os = "linux"));
        log::info!(
            "Window background: {}",
            if answer { "see-through" } else { "black" }
        );
        answer
    })
}

/// The colour under everything: see-through over a blur, else black.
pub fn color() -> Color {
    if BLURRED.load(Ordering::Relaxed) {
        // Two thirds: exact even where the window's only format keeps 2 bits
        // of alpha (Rgb10a2 on Vulkan). Light text colours need more of it
        // to stay readable over a dark desktop.
        let a = if crate::theme::light() {
            0.85
        } else {
            2.0 / 3.0
        };
        Color {
            a,
            ..crate::theme::background()
        }
    } else {
        crate::theme::background()
    }
}

/// `color` as iced clears the window with it: times its own alpha, like all
/// that's drawn over it. The compositor expects that of a see-through window.
pub fn clear() -> Color {
    let color = color();
    Color {
        r: color.r * color.a,
        g: color.g * color.a,
        b: color.b * color.a,
        a: color.a,
    }
}

/// Wayland: the compositor offers `ext-background-effect-v1` with its blur
/// (KDE Plasma 6.7+, GNOME 51, niri 26.04). winit speaks only KWin's older
/// blur protocol, which Plasma 6.8 no longer lists, so the app asks itself.
#[cfg(target_os = "linux")]
mod wayland {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    use std::sync::{Mutex, PoisonError};
    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_compositor, wl_region, wl_registry, wl_surface};

    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
    use wayland_protocols::ext::background_effect::v1::client::{
        ext_background_effect_manager_v1::{self as manager, ExtBackgroundEffectManagerV1},
        ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
    };
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

    /// Whether the compositor said it can blur.
    #[derive(Default)]
    struct State {
        blur: bool,
    }

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ExtBackgroundEffectManagerV1, ()> for State {
        fn event(
            state: &mut Self,
            _: &ExtBackgroundEffectManagerV1,
            event: manager::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let manager::Event::Capabilities {
                flags: WEnum::Value(flags),
            } = event
            {
                state.blur = flags.contains(manager::Capability::Blur);
            }
        }
    }

    delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);
    delegate_noop!(State: ignore wl_compositor::WlCompositor);
    delegate_noop!(State: ignore wl_region::WlRegion);
    delegate_noop!(State: ignore wl_surface::WlSurface);
    delegate_noop!(State: ignore XdgActivationV1);

    /// Binds the manager on `connection` and waits for its capabilities.
    fn manager(
        connection: &Connection,
    ) -> Option<(
        ExtBackgroundEffectManagerV1,
        wayland_client::globals::GlobalList,
        wayland_client::EventQueue<State>,
        State,
    )> {
        let (globals, mut queue) = registry_queue_init::<State>(connection).ok()?;
        let manager = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        let mut state = State::default();
        queue.roundtrip(&mut state).ok()?;
        state.blur.then_some((manager, globals, queue, state))
    }

    /// The window's surface, on winit's own connection.
    fn surface(window: &dyn iced::window::Window) -> Option<(Connection, wl_surface::WlSurface)> {
        let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle()) else {
            return None;
        };
        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(handle)) =
            (display.as_raw(), handle.as_raw())
        else {
            return None;
        };
        // Safety: both pointers come from winit, which keeps the display and
        // the surface alive as long as the window.
        let connection = Connection::from_backend(unsafe {
            Backend::from_foreign_display(display.display.as_ptr().cast())
        });
        let id = unsafe {
            ObjectId::from_ptr(
                wl_surface::WlSurface::interface(),
                handle.surface.as_ptr().cast(),
            )
        };
        let surface = wl_surface::WlSurface::from_id(&connection, id.ok()?).ok()?;
        Some((connection, surface))
    }

    /// Brings the window forward. `token` is from the program the user used.
    pub fn activate(window: &dyn iced::window::Window, token: String) -> bool {
        let Some((connection, surface)) = surface(window) else {
            return false;
        };
        let Ok((globals, queue)) = registry_queue_init::<State>(&connection) else {
            return false;
        };
        let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ())
        else {
            return false;
        };
        activation.activate(token, &surface);
        activation.destroy();
        connection.flush().is_ok()
    }

    /// Asks for the blur behind the whole of the window's surface. The
    /// window's next frame applies it.
    pub fn blur(window: &dyn iced::window::Window) -> bool {
        let Some((connection, surface)) = surface(window) else {
            return false;
        };
        let Some((manager, globals, queue, _)) = manager(&connection) else {
            return false;
        };
        let handle = queue.handle();
        let Ok(compositor) = globals.bind::<wl_compositor::WlCompositor, _, _>(&handle, 1..=6, ())
        else {
            return false;
        };
        let blur = Blur {
            effect: manager.get_background_effect(&surface, &handle, ()),
            compositor,
            handle,
            connection,
        };
        // The window's first size arrives as a resize; until then, all of it.
        blur.set(&[(0, 0, i32::MAX, i32::MAX)]);
        let flushed = blur.connection.flush().is_ok();
        *BLUR.lock().unwrap_or_else(PoisonError::into_inner) = Some(blur);
        // ponytail: the queue stays alive with the window (the compositor
        // may still send capabilities); it is never read again.
        std::mem::forget(queue);
        flushed
    }

    /// The blur's objects, kept to reshape it when the window changes size.
    struct Blur {
        effect: ExtBackgroundEffectSurfaceV1,
        compositor: wl_compositor::WlCompositor,
        handle: QueueHandle<State>,
        connection: Connection,
    }

    static BLUR: Mutex<Option<Blur>> = Mutex::new(None);

    impl Blur {
        fn set(&self, rows: &[(i32, i32, i32, i32)]) {
            let region = self.compositor.create_region(&self.handle, ());
            for &(x, y, width, height) in rows {
                region.add(x, y, width, height);
            }
            self.effect.set_blur_region(Some(&region));
            region.destroy();
        }
    }

    /// Blurs the rounded rectangle `rows` from now on. The window's next frame applies it.
    pub fn reshape(rows: &[(i32, i32, i32, i32)]) {
        if let Some(blur) = BLUR.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            blur.set(rows);
            let _ = blur.connection.flush();
        }
    }
}

#[cfg(target_os = "linux")]
pub use wayland::activate;

/// Asks for the blur once the window exists: the compositor on Wayland, DWM
/// (Mica) on Windows. Where it is refused, the background stays black.
pub fn apply<T: Send + 'static>() -> Task<T> {
    #[cfg(target_os = "linux")]
    if transparent() {
        return iced::window::latest()
            .and_then(|id| {
                iced::window::run(id, |window| {
                    let applied = wayland::blur(window);
                    log::info!("Window blur applied: {applied}");
                    BLURRED.store(applied, Ordering::Relaxed);
                })
            })
            .discard();
    }
    #[cfg(windows)]
    if transparent() {
        return iced::window::latest()
            .and_then(|id| {
                iced::window::run(id, |window| {
                    round_corners(window);
                    let applied = window_vibrancy::apply_mica(window, Some(true)).is_ok();
                    BLURRED.store(applied, Ordering::Relaxed);
                })
            })
            .discard();
    }
    Task::none()
}

/// The window's shape: rounded unless it fills the screen. Linux reshapes the
/// blur behind it; the corners themselves are cut by `corners::layer`.
pub fn shape(size: iced::Size, maximized: bool) {
    #[cfg(target_os = "linux")]
    {
        let radius = if maximized {
            0.0
        } else {
            crate::corners::RADIUS
        };
        wayland::reshape(&crate::corners::region(
            size.width.ceil() as i32,
            size.height.ceil() as i32,
            radius as i32,
        ));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (size, maximized);
}

/// Windows 11 rounds a window without a title bar only when asked.
#[cfg(windows)]
fn round_corners(window: &dyn iced::window::Window) {
    use iced::window::raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    if let Ok(handle) = window.window_handle()
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        let preference = DWMWCP_ROUND;
        // Safety: a live window handle from winit and a 4-byte value, as the call expects.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                DWMWA_WINDOW_CORNER_PREFERENCE as _,
                std::ptr::from_ref(&preference).cast(),
                size_of_val(&preference) as u32,
            );
        }
    }
}
