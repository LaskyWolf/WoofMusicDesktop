//! The Updates section.

use super::*;

impl State {
    pub(super) fn update_updates(&mut self, message: Message) -> Task<crate::Message> {
        match message {
            Message::CheckUpdate => {
                self.update = Update::Checking;
                check_update(false)
            }
            Message::UpdateChecked(result, at_start) => {
                let (update, notice) = match result {
                    Ok(Some(release)) => (
                        Update::Available(release.clone()),
                        Some(format!(
                            "WoofMusic {} is out: account page → Diagnostics",
                            release.version
                        )),
                    ),
                    Ok(None) => (Update::UpToDate, None),
                    Err(error) => {
                        log::warn!("Update check failed: {error}");
                        (
                            Update::Failed(format!("Couldn't check for updates: {error}")),
                            None,
                        )
                    }
                };
                // The check at start stays quiet unless there is something new.
                if at_start && notice.is_none() {
                    return Task::none();
                }
                self.update = update;
                notice.map_or(Task::none(), |n| Task::done(crate::Message::Notify(n)))
            }
            Message::InstallUpdate => {
                let Update::Available(release) = std::mem::take(&mut self.update) else {
                    return Task::none();
                };
                self.update = Update::Installing(release.clone());
                Task::perform(updater::install_update(release), |result| {
                    crate::Message::Settings(Message::UpdateInstalled(result))
                })
            }
            Message::UpdateInstalled(result) => {
                let Update::Installing(release) = std::mem::take(&mut self.update) else {
                    return Task::none();
                };
                match result {
                    Ok(Installed::Restart) => self.update = Update::Restart(release),
                    // The installer replaces the files once the app is closed.
                    Ok(Installed::Quit) => return iced::exit(),
                    Err(error) => {
                        log::warn!("Update failed: {error}");
                        self.update = Update::Failed(error);
                    }
                }
                Task::none()
            }
            Message::UpdateCheck(on) => match updater::set_check_enabled(on) {
                Ok(()) => {
                    self.update_check = on;
                    Task::none()
                }
                Err(error) => Task::done(crate::Message::Notify(format!(
                    "Couldn't save the setting: {error}"
                ))),
            },
            Message::OpenReleases => {
                match integrations::integrations::open_in_browser(updater::RELEASES_PAGE) {
                    Err(error) => Task::done(crate::Message::Notify(format!(
                        "Couldn't open the browser: {error}"
                    ))),
                    Ok(()) => Task::none(),
                }
            }
            _ => unreachable!("`update` sends only these here"),
        }
    }

    /// The version, the "Check for Updates" switch, and what the last check found.
    pub(super) fn updates(&self) -> Element<'_, crate::Message> {
        let check_now = |label| Some(quiet_button(label, Some(Message::CheckUpdate)));
        let releases = || {
            Some(quiet_button(
                "Open Releases Page",
                Some(Message::OpenReleases),
            ))
        };
        let (detail, control) = match &self.update {
            Update::Idle => (caption(""), check_now("Check Now")),
            Update::Checking => (caption("Checking…"), Some(quiet_button("Check Now", None))),
            Update::UpToDate => (
                caption("This is the latest version."),
                check_now("Check Now"),
            ),
            Update::Available(release) => match (&self.install, &release.package) {
                (updater::Install::Manual(reason), _) => (
                    caption(format!("Version {} is out. {reason}", release.version)),
                    releases(),
                ),
                (_, None) => (
                    caption(format!(
                        "Version {} is out, without a package for this system.",
                        release.version
                    )),
                    releases(),
                ),
                (_, Some(_)) => (
                    caption(format!("Version {} is out.", release.version)),
                    Some(ui::accent_button(
                        "Update",
                        None,
                        Some(crate::Message::Settings(Message::InstallUpdate)),
                    )),
                ),
            },
            Update::Installing(release) => (
                caption(format!("Downloading version {}…", release.version)),
                None,
            ),
            Update::Restart(release) => (
                caption(format!(
                    "Version {} is installed. Quit and reopen WoofMusic to use it.",
                    release.version
                )),
                None,
            ),
            Update::Failed(error) => (error_text(error), check_now("Check Again")),
        };
        group(vec![
            setting(
                concat!("WoofMusic ", env!("CARGO_PKG_VERSION")),
                detail,
                control,
            ),
            divider(),
            setting(
                "Check for Updates at Start",
                caption(
                    "Only where this copy can install them: the AppImage, or the Windows installer.",
                ),
                Some(toggle(self.update_check, |on| {
                    crate::Message::Settings(Message::UpdateCheck(on))
                })),
            ),
        ])
    }
}
