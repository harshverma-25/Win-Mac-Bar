//! WinBar 3.0 Control Center state machine, subpage navigation, and accessible descriptors.
#![allow(dead_code)]

pub mod anim;
pub mod render;

use crate::control_center::anim::CcAnimState;

use crate::media::MediaSnapshot;
use crate::services::audio::{AudioSessionEntry, AudioSnapshot};
use crate::services::battery::BatterySnapshot;
use crate::services::radio::{BluetoothDeviceInfo, RadioStateKind};
use crate::services::wifi::{WifiNetworkEntry, WifiSnapshot};
use crate::services::{RequestTracker, ServiceOutcome};
use crate::ui::ControlId;
use crate::ui::a11y::AccessibleNode;

/// Spacious v4-inspired Control Center popup dimensions (`infinity-v4/views/quick.rs`: `W = 384`).
pub const CC_POPUP_W_DIP: f32 = 384.0;
pub const CC_POPUP_H_DIP: f32 = 458.0;

/// Active Control Center view page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlCenterPage {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    Mixer,
}

/// Pure UI-thread-owned Control Center state populated strictly from real service snapshots.
#[derive(Debug)]
pub struct ControlCenterState {
    pub page: ControlCenterPage,
    pub wifi: ServiceOutcome<WifiSnapshot>,
    pub wifi_radio: ServiceOutcome<RadioStateKind>,
    pub wifi_networks: Vec<WifiNetworkEntry>,
    pub wifi_scanning: bool,
    pub wifi_busy: bool,
    pub connecting_wifi_ssid: Option<String>,
    pub wifi_failed_ssid: Option<String>,
    pub bt_radio: ServiceOutcome<RadioStateKind>,
    pub bt_paired: Vec<BluetoothDeviceInfo>,
    pub bt_nearby: Vec<BluetoothDeviceInfo>,
    pub bt_scanning: bool,
    pub bt_busy: bool,
    pub connecting_bt_id: Option<String>,
    pub bt_failed_id: Option<String>,
    pub bt_connected_count: u32,
    pub slider_drag_ratio: Option<(crate::control_center::render::CcAction, f32)>,
    pub slider_settle_until: Option<std::time::Instant>,
    pub pressed_action: Option<crate::control_center::render::CcAction>,
    pub anim: CcAnimState,
    pub audio: ServiceOutcome<AudioSnapshot>,
    pub audio_outputs: Vec<crate::services::audio::AudioOutputDevice>,
    pub audio_sessions: Vec<AudioSessionEntry>,
    pub brightness: ServiceOutcome<u8>,
    pub battery: ServiceOutcome<BatterySnapshot>,
    pub media: ServiceOutcome<MediaSnapshot>,
    pub dnd_on: bool,
    pub keep_awake_on: bool,
    pub night_light_on: Option<bool>,
    pub status_message: Option<String>,
    pub wifi_password_target: Option<String>,
    pub wifi_password_text: String,
    pub wifi_req: RequestTracker,
    pub bt_req: RequestTracker,
    pub mixer_req: RequestTracker,
}

impl Default for ControlCenterState {
    fn default() -> Self {
        Self {
            page: ControlCenterPage::Main,
            wifi: ServiceOutcome::Pending,
            wifi_radio: ServiceOutcome::Pending,
            wifi_networks: Vec::new(),
            wifi_scanning: false,
            wifi_busy: false,
            connecting_wifi_ssid: None,
            wifi_failed_ssid: None,
            bt_radio: ServiceOutcome::Pending,
            bt_paired: Vec::new(),
            bt_nearby: Vec::new(),
            bt_scanning: false,
            bt_busy: false,
            connecting_bt_id: None,
            bt_failed_id: None,
            bt_connected_count: 0,
            slider_drag_ratio: None,
            slider_settle_until: None,
            pressed_action: None,
            anim: CcAnimState::default(),
            audio: ServiceOutcome::Pending,
            audio_outputs: Vec::new(),
            audio_sessions: Vec::new(),
            brightness: ServiceOutcome::Pending,
            battery: ServiceOutcome::Pending,
            media: ServiceOutcome::Pending,
            dnd_on: false,
            keep_awake_on: false,
            night_light_on: None,
            status_message: None,
            wifi_password_target: None,
            wifi_password_text: String::new(),
            wifi_req: RequestTracker::default(),
            bt_req: RequestTracker::default(),
            mixer_req: RequestTracker::default(),
        }
    }
}

impl ControlCenterState {
    pub fn open_subpage(&mut self, page: ControlCenterPage) {
        self.page = page;
        self.status_message = None;
        self.anim.trigger_page_slide(1);
        if page != ControlCenterPage::Wifi {
            self.wifi_password_target = None;
            self.wifi_password_text.clear();
        }
    }

    /// Resets transient view, busy flags, passwords, and cancels all in-flight CC requests on close.
    pub fn reset_on_close(&mut self) {
        self.wifi_req.cancel_all();
        self.bt_req.cancel_all();
        self.mixer_req.cancel_all();
        self.page = ControlCenterPage::Main;
        self.wifi_scanning = false;
        self.wifi_busy = false;
        self.connecting_wifi_ssid = None;
        self.wifi_failed_ssid = None;
        self.bt_scanning = false;
        self.bt_busy = false;
        self.connecting_bt_id = None;
        self.bt_failed_id = None;
        self.slider_drag_ratio = None;
        self.slider_settle_until = None;
        self.pressed_action = None;
        self.wifi_password_target = None;
        self.wifi_password_text.clear();
        self.status_message = None;
    }

    /// Pops nested subpage back to `Main`; returns `true` when already on `Main` (caller closes).
    pub fn go_back_or_close(&mut self) -> bool {
        if self.wifi_password_target.is_some() {
            self.wifi_password_target = None;
            self.wifi_password_text.clear();
            self.status_message = None;
            return false;
        }
        if self.page != ControlCenterPage::Main {
            self.page = ControlCenterPage::Main;
            self.status_message = None;
            self.anim.trigger_page_slide(-1);
            false
        } else {
            self.reset_on_close();
            true
        }
    }

    /// Generates semantic UI Automation descriptors for the main quick controls.
    pub fn main_a11y_nodes(&self) -> Vec<AccessibleNode> {
        let wifi_on = self.wifi.ok_ref().map(|w| w.connected).unwrap_or(false)
            || matches!(self.wifi_radio.ok_ref(), Some(RadioStateKind::On));
        let bt_on = matches!(self.bt_radio.ok_ref(), Some(RadioStateKind::On));
        let vol_pct = self.audio.ok_ref().map(|a| a.volume_pct).unwrap_or(0);
        let br_pct = self.brightness.ok_ref().copied().unwrap_or(0);
        let br_ok = self.brightness.is_ok();
        vec![
            AccessibleNode::toggle(ControlId(101), "Wi-Fi", wifi_on, self.wifi.is_ok()),
            AccessibleNode::toggle(ControlId(102), "Bluetooth", bt_on, self.bt_radio.is_ok()),
            AccessibleNode::toggle(ControlId(103), "Focus / Do Not Disturb", self.dnd_on, true),
            AccessibleNode::toggle(ControlId(104), "Keep Awake", self.keep_awake_on, true),
            AccessibleNode::slider(ControlId(105), "Display Brightness", br_pct, br_ok),
            AccessibleNode::slider(ControlId(106), "Sound Volume", vol_pct, self.audio.is_ok()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subpage_navigation_and_password_prompt_back_stack() {
        let mut st = ControlCenterState::default();
        assert_eq!(st.page, ControlCenterPage::Main);
        st.open_subpage(ControlCenterPage::Wifi);
        st.wifi_password_target = Some("GuestNet".to_owned());
        st.wifi_password_text = "secret123".to_owned();
        // First back cancels password prompt, stays on Wi-Fi page, clears password.
        assert!(!st.go_back_or_close());
        assert_eq!(st.wifi_password_target, None);
        assert!(st.wifi_password_text.is_empty());
        assert_eq!(st.page, ControlCenterPage::Wifi);
        // Second back returns to Main.
        assert!(!st.go_back_or_close());
        assert_eq!(st.page, ControlCenterPage::Main);
        // Third back closes & cancels in-flight requests.
        let tok_w = st.wifi_req.begin();
        let tok_b = st.bt_req.begin();
        let tok_m = st.mixer_req.begin();
        // Beginning a BT or Mixer op must NOT cancel Wi-Fi.
        let _tok_m2 = st.mixer_req.begin();
        assert!(st.wifi_req.is_fresh(tok_w));
        assert!(st.bt_req.is_fresh(tok_b));
        assert!(!st.mixer_req.is_fresh(tok_m));
        st.wifi_busy = true;
        st.bt_scanning = true;
        assert!(st.go_back_or_close());
        assert!(!st.wifi_req.is_fresh(tok_w));
        assert!(!st.bt_req.is_fresh(tok_b));
        assert!(!st.wifi_busy);
        assert!(!st.bt_scanning);
        assert_eq!(st.page, ControlCenterPage::Main);
    }

    #[test]
    fn a11y_nodes_reflect_unavailable_brightness_honestly() {
        let st = ControlCenterState {
            brightness: ServiceOutcome::Unavailable("unsupported".to_owned()),
            ..Default::default()
        };
        let nodes = st.main_a11y_nodes();
        let br = nodes
            .iter()
            .find(|n| n.name == "Display Brightness")
            .unwrap();
        assert!(!br.enabled);
    }
}
