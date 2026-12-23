//! The app around the pages: startup, the window, the dock and the top bar,
//! deep links, and `App::handle`, one file per group of messages.

pub(crate) mod dock;
mod features;
pub(crate) mod links;
pub(crate) mod menu_actions;
mod menus;
mod navigation;
mod now_playing;
pub(crate) mod services;
pub(crate) mod shell;
pub(crate) mod shortcuts;
pub(crate) mod startup;
pub(crate) mod subscriptions;
pub(crate) mod tab_glyphs;
mod tick;
pub(crate) mod title_bar;
pub(crate) mod welcome;
pub(crate) mod window_view;
