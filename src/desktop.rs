//! What is open on screen, and reusing it: Ouro looks at the windows' titles
//! (a browser's title is its current tab), so "ouvre YouTube" brings back
//! the YouTube already open instead of opening a second one, and "cherche X
//! sur YouTube" types the search into that tab.

use crate::words::fold;
use std::time::Duration;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, SW_RESTORE,
};

/// Visible top-level windows with a title.
pub fn windows() -> Vec<(HWND, String)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut Vec<(HWND, String)>);
        if IsWindowVisible(h).as_bool() {
            let n = GetWindowTextLengthW(h);
            if n > 0 {
                let mut buf = vec![0u16; n as usize + 1];
                let got = GetWindowTextW(h, &mut buf);
                let t = String::from_utf16_lossy(&buf[..got as usize]);
                if !t.trim().is_empty() && t != "Program Manager" {
                    out.push((h, t));
                }
            }
        }
        BOOL(1)
    }
    let mut out: Vec<(HWND, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// The titles, for the AI to know what is on screen.
pub fn titles() -> Vec<String> {
    windows()
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| !t.contains("Ouro") && t != "Microsoft Text Input Application")
        .take(25)
        .collect()
}

fn is_browser(title: &str) -> bool {
    let t = fold(title);
    ["brave", "chrome", "edge", "firefox", "opera", "vivaldi"]
        .iter()
        .any(|b| t.ends_with(b) || t.contains(&format!("- {b}")) || t.contains(&format!("— {b}")))
}

/// A browser window whose current tab is on this site ("youtube", "gmail").
pub fn browser_tab(site: &str) -> Option<HWND> {
    let s = fold(site);
    windows()
        .into_iter()
        .find(|(_, t)| is_browser(t) && fold(t).contains(&s))
        .map(|(h, _)| h)
}

/// A browser window whose tab has no title yet (a page still loading).
pub fn loading_tab() -> Option<HWND> {
    windows()
        .into_iter()
        .find(|(_, t)| {
            let f = fold(t);
            is_browser(t)
                && ["sans titre", "untitled", "nouvel onglet", "new tab"]
                    .iter()
                    .any(|x| f.starts_with(x))
        })
        .map(|(h, _)| h)
}

/// Bring a window to the front (restored if minimised).
pub fn focus(h: HWND) -> bool {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        // Windows only lets the foreground app hand the focus over; a tap on
        // Alt counts as user input and lifts that lock.
        key(VK_MENU, false);
        key(VK_MENU, true);
        let ok = SetForegroundWindow(h).as_bool();
        std::thread::sleep(Duration::from_millis(250));
        ok
    }
}

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn kb(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) {
    let f = if up {
        KEYEVENTF_KEYUP
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    send(&[kb(vk, 0, f)]);
}

fn type_text(text: &str) {
    let mut v = Vec::new();
    for u in text.encode_utf16() {
        v.push(kb(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
        v.push(kb(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }
    send(&v);
}

/// Load an address in the current tab of a browser window.
pub fn navigate(h: HWND, url: &str) -> bool {
    if !focus(h) {
        return false;
    }
    key(VK_CONTROL, false);
    key(VIRTUAL_KEY(b'L' as u16), false);
    key(VIRTUAL_KEY(b'L' as u16), true);
    key(VK_CONTROL, true);
    std::thread::sleep(Duration::from_millis(120));
    type_text(url);
    std::thread::sleep(Duration::from_millis(60));
    key(VK_RETURN, false);
    key(VK_RETURN, true);
    true
}
