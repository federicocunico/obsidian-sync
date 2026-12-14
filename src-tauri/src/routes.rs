//! Which screen the main window shows (tray-ui spec: system notifications, design D5). Pure,
//! so it is unit-tested; `startup_flow` applies the result to the window.
//!
//! Desktop notification clicks are not delivered to the app as events. A click activates the
//! app instead: a second launch on Windows, a reopen on macOS. So a notification remembers its
//! screen, and the next *reopen* shows it once. Any other way of showing the window (tray
//! actions, flows) asks for its own screen and drops the notification's, so an old
//! notification never wins over a later action.

#[derive(Debug, Default)]
pub struct Routes {
    /// Route for a window that has not loaded yet (read once by `route_ready`).
    pending: Option<String>,
    /// Screen of the latest notification, until the app is reopened or shown otherwise.
    notification: Option<String>,
}

impl Routes {
    /// A notification was shown for `route`.
    pub fn notified(&mut self, route: String) {
        self.notification = Some(route);
    }

    /// An explicit action shows `route`: it wins over any notification.
    pub fn show(&mut self, route: &str) -> String {
        self.notification = None;
        self.pending = Some(route.to_string());
        route.to_string()
    }

    /// The app was reopened (notification click, dock, second launch): the latest
    /// notification's screen if any, else `default`.
    pub fn reopen(&mut self, default: &str) -> String {
        let r = self
            .notification
            .take()
            .unwrap_or_else(|| default.to_string());
        self.pending = Some(r.clone());
        r
    }

    /// Whether a notification's screen is waiting for a reopen.
    pub fn has_notification(&self) -> bool {
        self.notification.is_some()
    }

    /// The window finished loading: the route it should show, once.
    pub fn ready(&mut self) -> Option<String> {
        self.pending.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopen_after_a_notification_shows_its_screen_once() {
        let mut r = Routes::default();
        r.notified("#/vault?vault=v".into());
        assert_eq!(r.reopen("#/library"), "#/vault?vault=v");
        assert_eq!(r.ready().as_deref(), Some("#/vault?vault=v"));
        assert_eq!(r.ready(), None);
        // A later reopen goes to the default screen.
        assert_eq!(r.reopen("#/library"), "#/library");
    }

    #[test]
    fn explicit_actions_win_over_an_old_notification() {
        let mut r = Routes::default();
        r.notified("#/vault?vault=v".into());
        assert_eq!(r.show("#/logs"), "#/logs");
        assert!(!r.has_notification());
        assert_eq!(r.reopen("#/library"), "#/library");
    }

    #[test]
    fn latest_notification_wins() {
        let mut r = Routes::default();
        r.notified("#/vault?vault=a".into());
        r.notified("#/recovery?vault=b".into());
        assert_eq!(r.reopen("#/library"), "#/recovery?vault=b");
    }
}
