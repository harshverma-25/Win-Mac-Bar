//! Infinity Bar Win32/WinRT platform crate: COM/DPI/lifecycle, taskbar journal & watchdog, AppBar, monitors, and tray icon.

pub(crate) use ib_core::{config, error};

pub mod platform;
pub mod taskbar;
pub mod window;

