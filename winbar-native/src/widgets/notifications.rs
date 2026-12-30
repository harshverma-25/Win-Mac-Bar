//! Pure state model for the PixelPerch-style Notification Center widget.
//! Keeps notification content strictly in RAM (zero disk logging, zero telemetry).

use std::collections::{HashSet, VecDeque};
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
    pub icon_bytes: Option<std::sync::Arc<[u8]>>,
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

    /// Returns `true` for agent/task/completion notifications that show the emerald check ring.
    pub fn is_done_style(&self) -> bool {
        let t = self.title.to_ascii_lowercase();
        let b = self.body.to_ascii_lowercase();
        t.contains("finished")
            || t.contains("complete")
            || t.contains("done")
            || t.contains("succeeded")
            || t.contains("antigravity")
            || b.contains("finished")
            || b.contains("agent finished")
    }

    /// Returns `true` for chat/messaging notifications that show the green bubble glyph & `Reply`.
    pub fn is_chat_style(&self) -> bool {
        let a = self.app_name.to_ascii_lowercase();
        let id = self.app_id.to_ascii_lowercase();
        [
            "whatsapp",
            "telegram",
            "discord",
            "slack",
            "teams",
            "signal",
            "messenger",
        ]
        .iter()
        .any(|k| a.contains(k) || id.contains(k))
    }

    /// Right-side pill action label (`Reply` for messaging apps, `Open` otherwise).
    pub fn action_label(&self) -> &'static str {
        if self.is_chat_style() {
            "Reply"
        } else {
            "Open"
        }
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

/// Maximum retained IDs in `seen_ids`/`dismissed_ids`/`read_ids` after active-snapshot pruning.
const MAX_ID_HISTORY: usize = 256;
/// Maximum queued burst toasts waiting behind the active banner.
const MAX_TOAST_QUEUE: usize = 5;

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
    /// Bounded queue of burst notifications waiting behind `active_toast` so rapid arrivals
    /// never overwrite a banner mid-read.
    toast_queue: VecDeque<NotificationItem>,
    seen_ids: HashSet<u32>,
    dismissed_ids: HashSet<u32>,
    read_ids: HashSet<u32>,
    has_synced: bool,
}

impl NotificationsState {
    /// Merges a fresh poll snapshot from Windows, returning `Some(new_item)` only if a brand-new
    /// notification arrived AND is eligible to trigger a bell swing / toast banner.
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
        // Track whether the first successful snapshot has been received (even if empty)
        // so the first real arrival after an empty boot is never swallowed as old history.
        let first_sync = !self.has_synced;
        self.has_synced = true;
        let mut newest_arrived: Option<NotificationItem> = None;

        let active_raw_ids: HashSet<u32> = incoming.iter().map(|n| n.id).collect();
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
        // Clamp scroll offset after snapshot shrinks (NOTIF-14).
        let max_scroll = (self.items.len() as f32 * 94.0 - 372.0).max(0.0);
        if self.scroll_px > max_scroll {
            self.scroll_px = max_scroll;
        }
        // Bound lifetime identity sets while preserving all currently active IDs (NOTIF-04).
        if self.seen_ids.len() > MAX_ID_HISTORY {
            self.seen_ids.retain(|id| active_raw_ids.contains(id));
        }
        if self.dismissed_ids.len() > MAX_ID_HISTORY {
            self.dismissed_ids.retain(|id| active_raw_ids.contains(id));
        }
        if self.read_ids.len() > MAX_ID_HISTORY {
            self.read_ids.retain(|id| active_raw_ids.contains(id));
        }

        if let Some(ref toast) = newest_arrived
            && !self.dnd_enabled
            && !suppress_toast
        {
            if self.active_toast.is_some() {
                if self.toast_queue.len() >= MAX_TOAST_QUEUE {
                    self.toast_queue.pop_front();
                }
                if !self.toast_queue.iter().any(|t| t.id == toast.id) {
                    self.toast_queue.push_back(toast.clone());
                }
            } else {
                self.active_toast = Some(toast.clone());
            }
            return newest_arrived;
        } else if newest_arrived.is_some() {
            self.active_toast = None;
            self.toast_queue.clear();
        }
        None
    }

    pub fn unread_count(&self) -> usize {
        self.items
            .iter()
            .filter(|n| !self.read_ids.contains(&n.id))
            .count()
    }

    /// Marks all currently visible notifications as read (NOTIF-02).
    pub fn mark_all_read(&mut self) {
        for n in &self.items {
            self.read_ids.insert(n.id);
        }
    }

    pub fn badge_label(&self) -> Option<String> {
        let n = self.unread_count();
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
            self.toast_queue.clear();
        }
    }

    pub fn dismiss(&mut self, id: u32) {
        self.dismissed_ids.insert(id);
        self.read_ids.remove(&id);
        self.items.retain(|n| n.id != id);
        self.toast_queue.retain(|t| t.id != id);
        let max_scroll = (self.items.len() as f32 * 94.0 - 372.0).max(0.0);
        if self.scroll_px > max_scroll {
            self.scroll_px = max_scroll;
        }
        if self.active_toast.as_ref().is_some_and(|t| t.id == id) {
            self.active_toast = self.toast_queue.pop_front();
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
        self.read_ids.clear();
        self.active_toast = None;
        self.toast_queue.clear();
        self.confirm_clear_all = false;
        self.scroll_px = 0.0;
    }

    pub fn dismiss_toast(&mut self) {
        self.active_toast = self.toast_queue.pop_front();
    }

    pub fn queued_toast_count(&self) -> usize {
        self.toast_queue.len()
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
            icon_bytes: None,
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

        // DND suppresses toast, badge, and arrival trigger (NOTIF-10).
        st.toggle_dnd();
        assert!(st.badge_label().is_none());
        let r2 = st.apply_poll(
            NotifAccessState::Allowed,
            vec![sample(3, "Teams", "Ping", 300)],
            false,
        );
        assert!(r2.is_none());
        assert!(st.active_toast.is_none());

        // Mark-all-read clears unread count and badge while keeping items visible (NOTIF-02).
        st.toggle_dnd();
        assert!(st.unread_count() > 0);
        st.mark_all_read();
        assert_eq!(st.unread_count(), 0);
        assert!(st.badge_label().is_none());
    }

    #[test]
    fn formats_relative_time_cleanly() {
        assert_eq!(format_relative_time(100, 120), "now");
        assert_eq!(format_relative_time(100, 220), "2m");
        assert_eq!(format_relative_time(100, 7300), "2h");
        assert_eq!(format_relative_time(100, 173_000), "2d");
    }

    #[test]
    fn empty_initial_sync_allows_first_arrival_toast() {
        let mut st = NotificationsState::default();
        // Empty first snapshot marks synced without showing any toast.
        assert!(
            st.apply_poll(NotifAccessState::Allowed, Vec::new(), false)
                .is_none()
        );
        // First real message after an empty boot MUST trigger arrival + toast.
        let arrived = st.apply_poll(
            NotifAccessState::Allowed,
            vec![sample(42, "WhatsApp", "Hi", 500)],
            false,
        );
        assert_eq!(arrived.as_ref().map(|n| n.id), Some(42));
        assert_eq!(st.active_toast.as_ref().map(|n| n.id), Some(42));
    }

    #[test]
    fn burst_toasts_queue_without_overwriting_active_banner() {
        let mut st = NotificationsState::default();
        st.apply_poll(NotifAccessState::Allowed, Vec::new(), false);
        st.apply_poll(
            NotifAccessState::Allowed,
            vec![sample(1, "Slack", "First", 100)],
            false,
        );
        // Second arrival while banner 1 is active queues behind it instead of overwriting.
        st.apply_poll(
            NotifAccessState::Allowed,
            vec![
                sample(1, "Slack", "First", 100),
                sample(2, "Mail", "Second", 200),
            ],
            false,
        );
        assert_eq!(st.active_toast.as_ref().map(|n| n.id), Some(1));
        assert_eq!(st.queued_toast_count(), 1);
        // Dismissing banner 1 promotes queued banner 2.
        st.dismiss_toast();
        assert_eq!(st.active_toast.as_ref().map(|n| n.id), Some(2));
        assert_eq!(st.queued_toast_count(), 0);
        st.dismiss_toast();
        assert!(st.active_toast.is_none());
    }
}
