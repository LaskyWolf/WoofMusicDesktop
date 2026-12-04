#[cfg(target_os = "linux")]
// Tests never write the real desktop entry, so its code is unused there.
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod desktop_entry;
pub(crate) mod media_controls;
