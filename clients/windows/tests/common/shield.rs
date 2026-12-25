//! Esc for a test, seen by the hooks under test and by no app.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use freefall_windows::hooks::WM_KEYDOWN;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_ESCAPE,
    VK_F24,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT,
};

/// Injected Esc presses the shield below kept from every app.
static SHIELDED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn shield(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let ours = [VK_ESCAPE.0 as u32, VK_F24.0 as u32].contains(&k.vkCode);
        if ours && k.flags.contains(LLKHF_INJECTED) {
            if wparam.0 as u32 == WM_KEYDOWN {
                SHIELDED.fetch_add(1, Ordering::SeqCst);
            }
            return LRESULT(1);
        }
    }
    // SAFETY: every other key is passed on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Keeps the test's own Esc presses from the app in front: Esc cancels things
/// in most apps, also in the one that started this test. Windows calls the
/// newest hook first, so a monitor started after the shield still sees them.
pub struct Shield {
    thread: u32,
}

impl Shield {
    pub fn start() -> Shield {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // SAFETY: the hook is installed and removed on this thread, which
            // runs the message loop it needs.
            unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(shield), None, 0).expect("the shield's hook");
                tx.send(GetCurrentThreadId()).unwrap();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        let shield = Shield {
            thread: rx
                .recv_timeout(Duration::from_secs(5))
                .expect("the shield did not start"),
        };
        // Prove it with a key no app uses before any Esc is sent.
        shield.press(VK_F24, 0);
        shield
    }

    /// Press and release `key` with `extra` as its dwExtraInfo (0: as the user).
    pub fn press(&self, key: VIRTUAL_KEY, extra: usize) {
        let before = SHIELDED.load(Ordering::SeqCst);
        let record = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: extra,
                },
            },
        };
        let inputs = [record(KEYBD_EVENT_FLAGS(0)), record(KEYEVENTF_KEYUP)];
        // SAFETY: two initialized keyboard records.
        unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(SHIELDED.load(Ordering::SeqCst), before + 1, "the shield missed a key");
    }

    pub fn escape(&self, extra: usize) {
        self.press(VK_ESCAPE, extra);
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        // SAFETY: ends the shield thread's message loop; it unhooks itself.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
