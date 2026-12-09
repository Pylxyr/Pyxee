//! Pure logic for the system integration (sleep timer, flyout placement, window geometry, resume/network detection,
//! taskbar progress, the Android media session, fetching ahead on metered connections, settings). No Windows, Android
//! or Tauri calls live here, so all of it is tested on any OS.

pub mod anchor;
pub mod atomic;
pub mod audiodev;
pub mod cli;
pub mod datadir;
pub mod fetch_ahead;
pub mod geometry;
pub mod media_session;
pub mod power;
pub mod progress;
pub mod schema;
pub mod settings;
pub mod sleep;
pub mod toast;
pub mod tray_controls;
pub mod uiprefs;
pub mod update;

/// A rectangle in physical (device) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x + self.w
    }
    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }
    #[must_use]
    pub const fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    #[must_use]
    pub fn intersection(&self, o: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }
    #[must_use]
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom()
    }
}
