use super::*;
use crate::updates::{self, PendingUpdate};
use std::sync::Mutex;

pub(super) type PendingUpdateSlot = Arc<Mutex<Option<(PendingUpdate, bool)>>>;

impl WanGpView {
    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_busy || self.pending_update.lock().unwrap().is_some() {
            return;
        }
        self.update_busy = true;
        self.update_message = "Checking GitHub for updates…".into();
        let task = cx.background_spawn(async { updates::check() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.update_busy = false;
                view.available_update = None;
                view.update_message = match result {
                    Ok(Some(update)) => {
                        let message = format!("Version {} is available.", update.version);
                        view.available_update = Some(update);
                        message
                    }
                    Ok(None) => "You’re on the latest release.".into(),
                    Err(error) => error,
                };
                if view.preferences.automatic_updates {
                    view.download_update(false, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn download_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        let Some(update) = self.available_update.clone().filter(updates::can_install) else {
            return;
        };
        if self.update_busy || self.pending_update.lock().unwrap().is_some() {
            return;
        }
        self.update_busy = true;
        let version = update.version.clone();
        self.update_message = format!("Downloading version {version}…");
        let task = cx.background_spawn(async move { updates::download(&update) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.update_busy = false;
                view.update_message = match result {
                    Ok(pending) if manual || view.preferences.automatic_updates => {
                        *view.pending_update.lock().unwrap() = Some((pending, manual));
                        let message =
                            format!("Version {version} will install when you close Studio.");
                        view.message = message.clone();
                        message
                    }
                    Ok(_) => format!("Version {version} is available."),
                    Err(error) => error,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn automatic_updates_changed(&mut self, cx: &mut Context<Self>) {
        if self.preferences.automatic_updates {
            self.download_update(false, cx);
        } else {
            let mut pending = self.pending_update.lock().unwrap();
            if pending.as_ref().is_some_and(|(_, manual)| !manual) {
                pending.take();
                if let Some(update) = &self.available_update {
                    self.update_message = format!("Version {} is available.", update.version);
                    self.message = self.update_message.clone();
                }
            }
        }
    }

    pub(super) fn update_settings(&self, automatic: bool, cx: &mut Context<Self>) -> Div {
        let pending = self.pending_update.lock().unwrap().is_some();
        let can_install = self
            .available_update
            .as_ref()
            .is_some_and(updates::can_install);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        control("check-updates", "Check for updates")
                            .when(self.update_busy || pending, |button| button.opacity(0.5))
                            .on_click(cx.listener(|view, _, _, cx| view.check_updates(cx))),
                    )
                    .when(self.available_update.is_some() && !pending, |row| {
                        if can_install {
                            row.child(
                                control("download-update", "Download update")
                                    .when(self.update_busy, |button| button.opacity(0.5))
                                    .on_click(
                                        cx.listener(|view, _, _, cx| {
                                            view.download_update(true, cx)
                                        }),
                                    ),
                            )
                        } else {
                            row.child(
                                control("github-releases", "Open GitHub Releases")
                                    .on_click(|_, _, cx| cx.open_url(updates::RELEASES_URL)),
                            )
                        }
                    }),
            )
            .child(
                div()
                    .text_color(rgb(MUTED))
                    .child(self.update_message.clone()),
            )
            .when(cfg!(windows), |panel| {
                panel.child(super::chrome::preference_row(
                    "automatic-updates",
                    "Automatically download Windows updates",
                    automatic,
                    cx,
                    |prefs| prefs.automatic_updates = !prefs.automatic_updates,
                ))
            })
    }
}
