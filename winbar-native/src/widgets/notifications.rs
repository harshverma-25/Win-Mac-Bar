//! Pure state model for the PixelPerch-style Notification Center widget.
//! Keeps notification content strictly in RAM (zero disk logging, zero telemetry).

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::render::glass::Rgba;

pub const MAX_NOTIFICATIONS: usize = 50;

/// Permission/availability state reported by Windows `UserNotificationListener`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotifAccessState {
    #[default]
    Pending,
    Allowed,
    Denied,
    Unavailable,
}

/// One mirrored Windows toast notification entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: u32,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub created_epoch_sec: u64,
}

impl NotificationItem {
    /// Deterministic pleasant accent color derived from the app name for avatar badges.
    pub fn accent_color(&self) -> Rgba {
        const PALETTE: &[Rgba] = &[
            Rgba::new(0x60, 0xA5, 0xFA, 255), // Sky Blue
            Rgba::new(0xB7, 0x94, 0xF4, 255), // Lavender
            Rgba::new(0x34, 0xD3, 0x99, 255), // Emerald
            Rgba::new(0xFB, 0xBF, 0x24, 255), // Amber
            Rgba::new(0xF8, 0x71, 0x71, 255), // Coral
            Rgba::new(0x38, 0xBD, 0xF8, 255), // Cyan
            Rgba::new(0xF4, 0x72, 0xB6, 255), // Rose
        ];
        let mut h: u32 = 2166136261;
        for b in self.app_name.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(16777619);
        }
        PALETTE[(h as usize) % PALETTE.len()]
    }

    /// Single uppercase initial for the app icon badge.
    pub fn initial(&self) -> String {
        self.app_name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "•".to_owned())
    }
}

/// Formats elapsed time since `created_epoch_sec` as a calm compact label (`now`, `2m`, `3h`, `2d`).
pub fn format_relative_time(created_epoch_sec: u64, now_epoch_sec: u64) -> String {
    if created_epoch_sec == 0 || now_epoch_sec <= created_epoch_sec {
        return "now".to_owned();
    }
    let diff = now_epoch_sec - created_epoch_sec;
    if diff < 60 {
        "now".to_owned()
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86_400 {
        format!("{}h", diff / 3600)
    } else {
        format!("{}d", diff / 86_400)
    }
}

pub fn now_epoch_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default)]
pub struct NotificationsState {
    pub access: NotifAccessState,
    pub items: Vec<NotificationItem>,
    pub dnd_enabled: bool,
    pub confirm_clear_all: bool,
    pub scroll_px: f32,
    pub hovered_id: Option<u32>,
    pub hovered_dismiss_id: Option<u32>,
    pub hovered_header: Option<&'static str>,
    /// Most recent newly-arrived notification queued for the floating toast banner.
    pub active_toast: Option<NotificationItem>,
    seen_ids: HashSet<u32>,
    dismissed_ids: HashSet<u32>,
}

impl NotificationsState {
    /// Merges a fresh poll snapshot from Windows, returning `Some(new_item)` if a brand-new
    /// notification arrived that should trigger a bell swing / toast banner.
    pub fn apply_poll(
        &mut self,
        access: NotifAccessState,
        incoming: Vec<NotificationItem>,
        suppress_toast: bool,
    ) -> Option<NotificationItem> {
        self.access = access;
        if access != NotifAccessState::Allowed {
            return None;
        }
        let first_sync = self.seen_ids.is_empty() && self.items.is_empty();
        let mut newest_arrived: Option<NotificationItem> = None;

        let mut next: Vec<NotificationItem> = incoming
            .into_iter()
            .filter(|n| !self.dismissed_ids.contains(&n.id))
            .collect();
        // Sort newest first.
        next.sort_by_key(|a| std::cmp::Reverse(a.created_epoch_sec));
        next.truncate(MAX_NOTIFICATIONS);

        for item in &next {
            if self.seen_ids.insert(item.id) && !first_sync && newest_arrived.is_none() {
                newest_arrived = Some(item.clone());
            }
        }
        self.items = next;

        if let Some(ref toast) = newest_arrived
            && !self.dnd_enabled
            && !suppress_toast
        {
            self.active_toast = Some(toast.clone());
        }
        newest_arrived
    }

    pub fn unread_count(&self) -> usize {
        self.items.len()
    }

    pub fn badge_label(&self) -> Option<String> {
        let n = self.items.len();
        if n == 0 || self.dnd_enabled {
            None
        } else if n > 99 {
            Some("99+".to_owned())
        } else {
            Some(n.to_string())
        }
    }

    pub fn toggle_dnd(&mut self) {
        self.dnd_enabled = !self.dnd_enabled;
        if self.dnd_enabled {
            self.active_toast = None;
        }
    }

    pub fn dismiss(&mut self, id: u32) {
        self.dismissed_ids.insert(id);
        self.items.retain(|n| n.id != id);
        if self.active_toast.as_ref().is_some_and(|t| t.id == id) {
            self.active_toast = None;
        }
        if self.hovered_id == Some(id) {
            self.hovered_id = None;
        }
        if self.hovered_dismiss_id == Some(id) {
            self.hovered_dismiss_id = None;
        }
    }

    pub fn clear_all(&mut self) {
        for n in &self.items {
            self.dismissed_ids.insert(n.id);
        }
        self.items.clear();
        self.active_toast = None;
        self.confirm_clear_all = false;
        self.scroll_px = 0.0;
    }

    pub fn dismiss_toast(&mut self) {
        self.active_toast = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: u32, app: &str, title: &str, ts: u64) -> NotificationItem {
        NotificationItem {
            id,
            app_id: app.to_owned(),
            app_name: app.to_owned(),
            title: title.to_owned(),
            body: "Hello".to_owned(),
            created_epoch_sec: ts,
        }
    }

    #[test]
    fn poll_dedups_dismisses_and_suppresses_dnd_toasts() {
        let mut st = NotificationsState::default();
        // First sync populates items without spamming a toast storm.
        let r0 = st.apply_poll(
            NotifAccessState::Allowed,
            vec![sample(1, "Slack", "First", 100)],
            false,
        );
        assert!(r0.is_none());
        assert_eq!(st.unread_count(), 1);
        assert_eq!(st.badge_label().as_deref(), Some("1"));

        // Second sync with a new notification triggers toast.
        let r1 = st.apply_poll(
            NotifAccessState::Allowed,
            vec![
                sample(1, "Slack", "First", 100),
                sample(2, "Mail", "New Email", 200),
            ],
            false,
        );
        assert_eq!(r1.as_ref().map(|n| n.id), Some(2));
        assert_eq!(st.active_toast.as_ref().map(|n| n.id), Some(2));

        // Dismiss keeps item out even if Windows returns it again.
        st.dismiss(2);
        assert_eq!(st.unread_count(), 1);
        st.apply_poll(
            NotifAccessState::Allowed,
            vec![
                sample(1, "Slack", "First", 100),
                sample(2, "Mail", "New Email", 200),
            ],
            false,
        );
        assert_eq!(st.unread_count(), 1);

        // DND suppresses toast & badge.
        st.toggle_dnd();
        assert!(st.badge_label().is_none());
        st.apply_poll(
            NotifAccessState::Allowed,
            vec![sample(3, "Teams", "Ping", 300)],
            false,
        );
        assert!(st.active_toast.is_none());
    }

    #[test]
    fn formats_relative_time_cleanly() {
        assert_eq!(format_relative_time(100, 120), "now");
        assert_eq!(format_relative_time(100, 220), "2m");
        assert_eq!(format_relative_time(100, 7300), "2h");
        assert_eq!(format_relative_time(100, 173_000), "2d");
    }
}
