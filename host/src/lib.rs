//! Platform-independent rules of the WinApril host, unit-tested on any OS.

pub mod battery;
pub mod canvas;
pub mod capture;
pub mod clipboard;
#[cfg(windows)]
pub mod dpapi;
pub mod displays;
pub mod hotkey;
pub mod original;
pub mod plan;
pub mod settings;
pub mod icons;
pub mod search;
pub mod text;
pub mod theme;
pub mod ui;
pub mod update;
pub mod files;
pub mod screen;
pub mod library;
pub mod downloads;
#[path = "../../winrust/common/src/zones.rs"]
pub mod zones;
pub mod artwork;
