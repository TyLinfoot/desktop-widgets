//! Desktop Widgets: small, private, open-source widgets for Windows.
//!
//! * [`widgets`] holds every widget. Start there to add one.
//! * [`canvas`] draws, [`platform`] talks to Windows, [`jobs`] does slow work off-thread.
//! * [`app`] passes input and time to widgets, [`window`] is the raw Windows side of that,
//!   and [`arrange`] is moving, resizing and removing.

pub mod app;
pub mod arrange;
pub mod canvas;
pub mod editor;
pub mod geom;
pub mod icon;
pub mod jobs;
pub mod options;
pub mod panel;
pub mod platform;
pub mod store;
pub mod theme;
pub mod time;
pub mod tray;
pub mod widgets;
pub mod window;
