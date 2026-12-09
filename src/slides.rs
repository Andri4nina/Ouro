//! Driving a running PowerPoint slideshow: the keys are posted straight to
//! the slideshow window, so it works even when another window has focus.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_KEYDOWN, WM_KEYUP};

fn window() -> Option<HWND> {
    // "screenClass" is the window class of PowerPoint's full-screen show.
    unsafe {
        FindWindowW(w!("screenClass"), None)
            .ok()
            .filter(|h| !h.is_invalid())
    }
}

/// Is a slideshow on screen right now?
pub fn running() -> bool {
    window().is_some()
}

/// next, previous, first, last or end. Returns false if no show is running.
pub fn go(to: &str) -> bool {
    let Some(h) = window() else { return false };
    let key = match to {
        "next" => VK_RIGHT,
        "previous" => VK_LEFT,
        "first" => VK_HOME,
        "last" => VK_END,
        "end" => VK_ESCAPE,
        _ => return false,
    };
    unsafe {
        let _ = PostMessageW(Some(h), WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(0));
        let _ = PostMessageW(
            Some(h),
            WM_KEYUP,
            WPARAM(key.0 as usize),
            LPARAM(0xC000_0001u32 as isize),
        );
    }
    true
}
