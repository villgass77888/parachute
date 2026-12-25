//! The controls inside a Parachute window. They are Windows' own, so Tab,
//! Enter, Esc and a screen reader work; only colours and buttons are ours.

use std::cell::RefCell;

use freefall_windows::hooks::WM_KEYDOWN;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect};
use windows::Win32::UI::Controls::{
    COMBOBOXINFO, DRAWITEMSTRUCT, EM_SCROLLCARET, EM_SETLIMITTEXT, EM_SETSEL, GetComboBoxInfo, ODS_DISABLED, ODS_FLAGS,
    ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, VK_RETURN, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BM_SETDONTCLICK, BN_CLICKED, BN_DOUBLECLICKED, BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON,
    BS_OWNERDRAW, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CB_SETITEMHEIGHT, CBS_DROPDOWNLIST, CS_DROPSHADOW,
    CreateWindowExW, DestroyWindow, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, ES_READONLY, GCL_STYLE,
    GetClassLongPtrW, GetDlgCtrlID, GetWindowTextLengthW, GetWindowTextW, HMENU, IDCANCEL, IDOK, IsDialogMessageW, MSG,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetClassLongPtrW, SetWindowDisplayAffinity, SetWindowPos,
    SetWindowTextW, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPY, WM_SETFONT, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::paint::{self, Button, Canvas, Font, Look};
use super::window;
use crate::theme::{Style, Tokens};

/// Text that shows `&` as it is (SS_NOPREFIX in winuser.h).
const NO_PREFIX: u32 = 0x80;
/// Text without an id.
const PLAIN: i32 = -1;
/// A field's frame is this much larger than the field, at 96 DPI.
const FRAME: i32 = 7;

/// Where the field itself goes in its frame `r`.
fn inside_frame(look: &Look, r: RECT) -> RECT {
    let (across, line) = (look.px(FRAME), look.px(18));
    let top = r.top + (r.bottom - r.top - line) / 2;
    RECT {
        left: r.left + across,
        top,
        right: r.right - across,
        bottom: top + line,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text(Style),
    Button(Button),
    Field,
    /// Text to read and copy.
    Area,
    Other,
}

struct Control {
    hwnd: HWND,
    id: i32,
    kind: Kind,
    label: String,
    rect: RECT,
}

/// The controls of one window. They go when it clears them or goes itself.
pub struct Controls {
    parent: HWND,
    all: RefCell<Vec<Control>>,
}

/// What WM_COMMAND says.
pub enum Told {
    /// This button was pressed, with the mouse or the keyboard.
    Pressed(i32),
    /// Esc.
    Escape,
    /// Control and notification code.
    Other(i32, u32),
}

pub fn told(wparam: WPARAM, controls: &Controls) -> Told {
    let (id, code) = ((wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32);
    if id == IDCANCEL.0 {
        return Told::Escape;
    }
    // Enter: the button that has the keyboard, never another one.
    let id = if id == IDOK.0 { controls.focused() } else { id };
    // A quick second click arrives as a double click; it is a click too.
    if controls.is_button(id) && [BN_CLICKED, BN_DOUBLECLICKED].contains(&code) {
        return Told::Pressed(id);
    }
    Told::Other(id, code)
}

impl Controls {
    pub fn new(parent: HWND) -> Controls {
        Controls {
            parent,
            all: RefCell::default(),
        }
    }

    pub fn clear(&self) {
        self.clear_but(&[]);
    }

    /// Remove all but these.
    pub fn clear_but(&self, keep: &[i32]) {
        let (kept, gone) = self.all.take().into_iter().partition(|c| keep.contains(&c.id));
        self.all.replace(kept);
        let gone: Vec<Control> = gone;
        for c in gone {
            // SAFETY: a control of our own window.
            unsafe {
                let _ = DestroyWindow(c.hwnd);
            }
        }
    }

    fn make(
        &self,
        (class, kind): (PCWSTR, Kind),
        label: &str,
        style: u32,
        id: i32,
        r: RECT,
        font: &Font,
    ) -> Option<HWND> {
        // SAFETY: a system class and a string that outlives the call; the
        // control goes with our window, and before the font does.
        let hwnd = unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                &HSTRING::from(label),
                WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                Some(self.parent),
                Some(HMENU(id as isize as *mut _)),
                Some(window::instance()),
                None,
            )
            .ok()?;
            let font = WPARAM(font.handle().0 as usize);
            SendMessageW(hwnd, WM_SETFONT, Some(font), Some(LPARAM(0)));
            hwnd
        };
        self.all.borrow_mut().push(Control {
            hwnd,
            id,
            kind,
            label: label.into(),
            rect: r,
        });
        Some(hwnd)
    }

    /// Text at the top of `r`, wrapped to its width; the height it took.
    pub fn text(&self, look: &Look, style: Style, text: &str, r: RECT) -> i32 {
        self.text_with_id(look, style, text, r, PLAIN)
    }

    /// Text that changes later ([`Controls::set`]).
    pub fn text_with_id(&self, look: &Look, style: Style, text: &str, mut r: RECT, id: i32) -> i32 {
        let font = look.font(style);
        let height = paint::text_height(self.parent, text, font, r.right - r.left);
        if id == PLAIN || r.bottom < r.top + height {
            r.bottom = r.top + height;
        }
        self.make((w!("STATIC"), Kind::Text(style)), text, NO_PREFIX, id, r, font);
        height
    }

    pub fn button(&self, look: &Look, kind: Button, label: &str, id: i32, r: RECT) {
        let style = BS_OWNERDRAW as u32 | WS_TABSTOP.0;
        self.make((w!("BUTTON"), Kind::Button(kind)), label, style, id, r, &look.body);
    }

    /// A field for one line. `password` shows dots.
    pub fn field(&self, look: &Look, text: &str, id: i32, r: RECT, password: bool) {
        let mut style = ES_AUTOHSCROLL as u32 | WS_TABSTOP.0;
        if password {
            style |= ES_PASSWORD as u32;
        }
        let inside = inside_frame(look, r);
        if let Some(hwnd) = self.make((w!("EDIT"), Kind::Field), text, style, id, inside, &look.body) {
            // SAFETY: our own control; no pointers.
            unsafe {
                SendMessageW(hwnd, EM_SETLIMITTEXT, Some(WPARAM(2000)), None);
            }
            if let Some(c) = self.all.borrow_mut().last_mut() {
                c.rect = r;
            }
        }
    }

    /// Give a field another frame, with what is typed in it.
    pub fn move_field(&self, look: &Look, id: i32, r: RECT) {
        let Some(hwnd) = self.get(id) else { return };
        if let Some(c) = self.all.borrow_mut().iter_mut().find(|c| c.id == id) {
            c.rect = r;
        }
        let r = inside_frame(look, r);
        // SAFETY: our own control.
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
        }
    }

    /// Lines to read, select and copy, in a frame.
    pub fn area(&self, look: &Look, text: &str, id: i32, r: RECT, scrolls: bool) {
        let mut style = (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_TABSTOP.0;
        if scrolls {
            style |= WS_VSCROLL.0;
        }
        let (across, down) = (look.px(FRAME), look.px(FRAME));
        let inside = RECT {
            left: r.left + across,
            top: r.top + down,
            right: r.right - if scrolls { look.px(3) } else { across },
            bottom: r.bottom - down,
        };
        if self
            .make((w!("EDIT"), Kind::Area), text, style, id, inside, &look.body)
            .is_some()
            && let Some(c) = self.all.borrow_mut().last_mut()
        {
            c.rect = r;
        }
    }

    /// Show the last lines of an area.
    pub fn to_the_end(&self, id: i32) {
        let Some(hwnd) = self.get(id) else { return };
        // SAFETY: our own control; no pointers.
        unsafe {
            let end = GetWindowTextLengthW(hwnd).max(0) as usize;
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(end)), Some(LPARAM(end as isize)));
            SendMessageW(hwnd, EM_SCROLLCARET, None, None);
        }
    }

    /// Put all of an area on the clipboard, as Ctrl+C does.
    pub fn copy_all(&self, id: i32) {
        let Some(hwnd) = self.get(id) else { return };
        // SAFETY: our own control; no pointers.
        unsafe {
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            SendMessageW(hwnd, WM_COPY, None, None);
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(usize::MAX)), Some(LPARAM(0)));
        }
    }

    /// Choose a line of a list. Nobody is told, as when the user does it.
    pub fn choose(&self, id: i32, n: Option<usize>) {
        if let Some(hwnd) = self.get(id) {
            // SAFETY: our own control; no pointers. -1 is none.
            unsafe {
                SendMessageW(hwnd, CB_SETCURSEL, Some(WPARAM(n.unwrap_or(usize::MAX))), None);
            }
        }
    }

    pub fn list(&self, look: &Look, choices: &[String], chosen: Option<usize>, id: i32, r: RECT) {
        let style = CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0;
        // A list's height is that of the part that drops down.
        let r = RECT {
            bottom: r.top + look.px(260),
            ..r
        };
        let Some(hwnd) = self.make((w!("COMBOBOX"), Kind::Other), "", style, id, r, &look.body) else {
            return;
        };
        let mut info = COMBOBOXINFO {
            cbSize: size_of::<COMBOBOXINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: our own control, strings that outlive each call, a sized out structure.
        unsafe {
            // The part that always shows, as high as a field.
            let inside = LPARAM(look.px(26) as isize);
            SendMessageW(hwnd, CB_SETITEMHEIGHT, Some(WPARAM(usize::MAX)), Some(inside));
            for choice in choices {
                let text = HSTRING::from(choice.as_str());
                SendMessageW(hwnd, CB_ADDSTRING, None, Some(LPARAM(text.as_ptr() as isize)));
            }
            if let Some(chosen) = chosen {
                SendMessageW(hwnd, CB_SETCURSEL, Some(WPARAM(chosen)), None);
            }
            // What drops down is a window of its own on the desktop, and its
            // shadow another one that nothing keeps out of a capture.
            if GetComboBoxInfo(hwnd, &mut info).is_ok() {
                let style = GetClassLongPtrW(info.hwndList, GCL_STYLE);
                SetClassLongPtrW(info.hwndList, GCL_STYLE, (style & !(CS_DROPSHADOW.0 as usize)) as isize);
                let _ = SetWindowDisplayAffinity(info.hwndList, WDA_EXCLUDEFROMCAPTURE);
            }
        }
    }

    /// `radio`: one of a group, which the caller keeps to one.
    pub fn check(&self, look: &Look, label: &str, on: bool, id: i32, r: RECT, radio: bool) {
        let style = if radio { BS_AUTORADIOBUTTON } else { BS_AUTOCHECKBOX };
        let style = style as u32 | WS_TABSTOP.0;
        if let Some(hwnd) = self.make((w!("BUTTON"), Kind::Other), label, style, id, r, &look.body) {
            // Tab must not choose: without this, the keyboard arriving at a
            // round button counts as a click on it.
            // SAFETY: our own control; no pointers.
            unsafe {
                SendMessageW(hwnd, BM_SETDONTCLICK, Some(WPARAM(1)), None);
            }
        }
        self.set_checked(id, on);
    }

    /// Grey, and nothing to press.
    pub fn disable(&self, id: i32) {
        if let Some(hwnd) = self.get(id) {
            // SAFETY: our own control.
            unsafe {
                let _ = EnableWindow(hwnd, false);
            }
        }
    }

    pub fn get(&self, id: i32) -> Option<HWND> {
        let is = |c: &&Control| c.id == id && id != PLAIN;
        self.all.borrow().iter().find(is).map(|c| c.hwnd)
    }

    pub fn is_button(&self, id: i32) -> bool {
        let is = |c: &Control| c.id == id && matches!(c.kind, Kind::Button(_));
        self.all.borrow().iter().any(is)
    }

    /// The id of the control that has the keyboard; -1 when it is none of ours.
    pub fn focused(&self) -> i32 {
        // SAFETY: no arguments.
        let focus = unsafe { GetFocus() };
        let all = self.all.borrow();
        all.iter().find(|c| c.hwnd == focus).map_or(PLAIN, |c| c.id)
    }

    pub fn focus(&self, id: i32) {
        if let Some(hwnd) = self.get(id) {
            // SAFETY: our own control; no pointers. A field selects what it holds.
            unsafe {
                let _ = SetFocus(Some(hwnd));
                if self.field_rect(id).is_some() {
                    SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
            }
        }
    }

    fn field_rect(&self, id: i32) -> Option<RECT> {
        let all = self.all.borrow();
        all.iter().find(|c| c.id == id && c.kind == Kind::Field).map(|c| c.rect)
    }

    pub fn set(&self, id: i32, text: &str) {
        if let Some(hwnd) = self.get(id) {
            // A button is painted with its label.
            if let Some(c) = self.all.borrow_mut().iter_mut().find(|c| c.id == id)
                && let Kind::Button(_) = c.kind
            {
                c.label = text.into();
            }
            // SAFETY: our own control and a string that outlives the call.
            unsafe {
                let _ = SetWindowTextW(hwnd, &HSTRING::from(text));
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }

    /// The text of a field, as Windows keeps it. For a key: wipe it.
    pub fn units(&self, id: i32) -> Vec<u16> {
        let Some(hwnd) = self.get(id) else { return Vec::new() };
        // SAFETY: our own control and a buffer with its length.
        unsafe {
            let mut units = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
            let n = GetWindowTextW(hwnd, &mut units).max(0) as usize;
            units.truncate(n);
            units
        }
    }

    pub fn typed(&self, id: i32) -> String {
        String::from_utf16_lossy(&self.units(id))
    }

    pub fn chosen(&self, id: i32) -> Option<usize> {
        // SAFETY: our own control; no pointers.
        let n = unsafe { SendMessageW(self.get(id)?, CB_GETCURSEL, None, None) }.0;
        usize::try_from(n).ok()
    }

    pub fn checked(&self, id: i32) -> bool {
        let Some(hwnd) = self.get(id) else { return false };
        // SAFETY: our own control; no pointers.
        unsafe { SendMessageW(hwnd, BM_GETCHECK, None, None) }.0 == 1
    }

    pub fn set_checked(&self, id: i32, on: bool) {
        if let Some(hwnd) = self.get(id) {
            // SAFETY: our own control; no pointers.
            unsafe {
                SendMessageW(hwnd, BM_SETCHECK, Some(WPARAM(on.into())), None);
            }
        }
    }

    /// In WM_PAINT: the frames of the fields. The one in use is emerald.
    pub fn frames(&self, c: &Canvas) {
        let p = &c.look.palette;
        let focused = self.focused();
        let framed = |c: &&Control| matches!(c.kind, Kind::Field | Kind::Area);
        for field in self.all.borrow().iter().filter(framed) {
            let (line, width) = if field.id == focused {
                (p.action, 2)
            } else {
                (p.line_strong, 1)
            };
            c.rounded(field.rect, Tokens::get().radius_control, p.card, line, width);
        }
    }

    /// Answer WM_CTLCOLORSTATIC and WM_CTLCOLOREDIT.
    pub fn colors(&self, look: &Look, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let control = HWND(lparam.0 as *mut _);
        let kind = self.all.borrow().iter().find(|c| c.hwnd == control).map(|c| c.kind);
        let p = &look.palette;
        let (ink, behind) = match kind {
            Some(Kind::Text(Style::Muted)) => (p.text_muted, p.canvas),
            Some(Kind::Text(Style::Problem)) => (p.stopped, p.canvas),
            Some(Kind::Field | Kind::Area) => (p.text, p.card),
            _ => (p.text, p.canvas),
        };
        LRESULT(paint::control_colors(HDC(wparam.0 as *mut _), ink, behind).0 as isize)
    }

    /// Answer WM_DRAWITEM.
    pub fn draw(&self, look: &Look, lparam: LPARAM) {
        // SAFETY: Windows passes the structure, which lives during the message.
        let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
        let is = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        let all = self.all.borrow();
        if let Some(c) = all.iter().find(|c| c.hwnd == item.hwndItem)
            && let Kind::Button(kind) = c.kind
        {
            let state = paint::Pressed {
                focus: is(ODS_FOCUS) && !is(ODS_NOFOCUSRECT),
                down: is(ODS_SELECTED),
                disabled: is(ODS_DISABLED),
            };
            paint::button(item.hDC, look, item.rcItem, &c.label, kind, state);
        }
    }

    /// Tab, Enter and Esc. True when `msg` is done with.
    pub fn takes(&self, msg: &MSG) -> bool {
        let held = msg.message == WM_KEYDOWN && msg.lParam.0 & (1 << 30) != 0;
        let presses = [VK_RETURN, VK_SPACE].iter().any(|k| msg.wParam.0 == usize::from(k.0));
        // SAFETY: any handle may be asked.
        if held && presses && self.is_button(unsafe { GetDlgCtrlID(msg.hwnd) }) {
            // A key held down does not walk through the pages.
            return true;
        }
        // SAFETY: a message of this thread and our own window.
        unsafe { IsDialogMessageW(self.parent, msg) }.as_bool()
    }
}
