//! Infinity Bar media crate: YouTube Music (`yt-dlp`), SMTC, WinRT `MediaPlayer`, stream proxy, history, radio, and player popup rendering.

pub(crate) use ib_core::{await_winrt_op, error};
pub(crate) use ib_render::{render, theme, ui};

pub(crate) mod services {
    pub use ib_core::service::ServiceOutcome;
}

pub(crate) mod app {
    pub use ib_core::service::DEV_DATA_DIR_NAME;
}

pub mod media;
