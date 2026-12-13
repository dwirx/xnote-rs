//! XNote: a lightweight, Windows-first text editor. Rust port of
//! [dwirx/xnote](https://github.com/dwirx/xnote) (originally C + Win32).
//!
//! * [`core`] holds every feature as plain, testable Rust (no GUI types).
//! * [`gui`] draws it with egui/eframe.

#![forbid(unsafe_code)]

pub mod core;
pub mod gui;
