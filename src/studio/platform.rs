//! What this kind of device has, in one place. The rest of the studio asks
//! here rather than naming a platform, so a device that lacks something
//! (an iPad: no other programs, updates from the App Store, no Quit) is a
//! few answers changed here, not switches spread through the panels.
//!
//! How the window is laid out isn't here: that's a setting anyone can
//! choose (Settings › General › Layout), whose default is the only part
//! that goes by the device (see [`COMPACT_FIRST`]).

/// The sandboxed Mac build uses the same full desktop layout and menus.
pub const MAC_APP_STORE: bool = cfg!(all(target_os = "macos", feature = "mac-app-store"));

/// External agents and the MCP server are available on direct downloads.
pub const PROGRAMS: bool = !cfg!(target_os = "ios") && !MAC_APP_STORE;

/// Apple supplies updates for both App Store builds.
pub const UPDATES: bool = !cfg!(target_os = "ios") && !MAC_APP_STORE;

/// Whether the app is quit, and keeps crash logs in a folder that can be
/// shown. (An iPad's app is left, not quit, and has no folder window.)
pub const QUITS: bool = !cfg!(target_os = "ios");

/// Whether there's a choice of how stitches are drawn (the GPU or the
/// CPU). An iPad draws them one way for now.
pub const STITCH_RENDERER_CHOICE: bool = !cfg!(target_os = "ios");

/// Whether the window starts in the Compact layout, before Settings says
/// otherwise: under a finger on a small screen, where the canvas wants the
/// room.
pub const COMPACT_FIRST: bool = cfg!(target_os = "ios");

/// The interface size it starts at, in percent, before Settings says
/// otherwise: 100% under a pointer; a size up under a finger, which wants
/// more to land on.
pub const FIRST_UI_SIZE: u32 = if cfg!(target_os = "ios") { 125 } else { 100 };

#[cfg(all(test, target_os = "macos"))]
#[test]
fn desktop_distribution() {
    use crate::commands::{Action, offered};
    let direct = !cfg!(feature = "mac-app-store");
    assert_eq!(offered(Action::CheckForUpdates), direct);
    assert_eq!(offered(Action::AskAgent), direct);
    assert!(offered(Action::Quit) && STITCH_RENDERER_CHOICE);
    assert!(!COMPACT_FIRST);
    assert_eq!(FIRST_UI_SIZE, 100);
}
