//! Infinity Bar Windows service crate: WiFi, Bluetooth, audio, brightness, battery, privacy, stats, and theme probing.

pub(crate) use ib_core::{await_winrt_op, error};
pub(crate) use ib_media::media;
pub(crate) use ib_platform::platform;
pub(crate) use ib_render::{render, theme};

pub mod services;
