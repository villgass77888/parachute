//! The controls inside a Parachute window. They are Windows' own, so Tab,
//! Enter, Esc and a screen reader work; only colours and buttons are ours.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use freefall_windows::hooks::WM_KEYDOWN;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, HFONT, InvalidateRect};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME};
use windows::Win32::UI::Controls::{
    BST_CHECKED, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_LINEINDEX, EM_LINESCROLL, EM_POSFROMCHAR, EM_SCROLL,
    EM_SCROLLCARET, EM_SETLIMITTEXT, EM_SETSEL, WM_MOUSELEAVE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, SetFocus, TME_LEAVE, TME_NONCLIENT, TME_QUERY, TRACKMOUSEEVENT, TrackMouseEvent,
    VIRTUAL_KEY, VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_GETSTATE, BM_SETCHECK, BM_SETDONTCLICK, BM_SETSTATE, BN_CLICKED, BN_DOUBLECLICKED, BS_AUTOCHECKBOX,
    BS_AUTORADIOBUTTON, BS_OWNERDRAW, CHILDID_SELF, CreateWindowExW, DLGC_WANTALLKEYS, DestroyWindow, ES_AUTOHSCROLL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, ES_READONLY, GWL_STYLE, GetClientRect, GetDlgCtrlID, GetParent,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, HMENU, HWND_TOP, IDCANCEL, IDOK, IsDialogMessageW,
    LWA_ALPHA, MSG, OBJID_CLIENT, SB_PAGEDOWN, SB_PAGEUP, SWP_NOACTIVATE, SendMessageW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, UIS_CLEAR, UISF_HIDEFOCUS, WHEEL_DELTA, WINDOW_STYLE,
    WM_CAPTURECHANGED, WM_CHANGEUISTATE, WM_CHAR, WM_CLEAR, WM_COPY, WM_CUT, WM_DESTROY, WM_ENABLE, WM_ERASEBKGND,
    WM_GETDLGCODE, WM_GETFONT, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_PASTE, WM_QUERYUISTATE, WM_SETFOCUS,
    WM_SETFONT, WM_SETTEXT, WM_UNDO, WM_UPDATEUISTATE, WS_CHILD, WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_GROUP,
    WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{HSTRING, w};

use super::paint::{self, Font};
use super::parts::{Line, State};
use super::window;
use crate::layout::{Kind, PLAIN, Page, Part, STRIP};
use crate::theme::{Glass, Rgb, scale};

/// Text that shows `&` as it is (SS_NOPREFIX in winuser.h).
const NO_PREFIX: u32 = 0x80;
/// In the answer to BM_GETSTATE (BST_PUSHED in winuser.h).
const PUSHED: u32 = 4;
struct Control {
    hwnd: HWND,
    id: i32,
    part: Part,
    /// Of a field: how solid it is, to 255.
    solid: Cell<u8>,
}

/// The controls of one window. They go when it clears them or goes itself.
pub struct Controls {
    parent: HWND,
    all: RefCell<Vec<Control>>,
    glass: RefCell<Option<GlassStyle>>,
    /// Enter pressed this one. Windows does not press it down for that.
    entered: Cell<i32>,
}

/// The letters and colours of what is typed on glass: these controls draw
/// themselves.
pub struct GlassStyle {
    dpi: u32,
    font: Font,
    large: Font,
    text: Rgb,
    muted: Rgb,
    well: Rgb,
}

impl GlassStyle {
    pub fn new(dpi: u32, glass: &Glass) -> GlassStyle {
        GlassStyle {
            dpi,
            font: paint::font(glass.types.body.size, 400, dpi),
            large: paint::font(glass.types.field.size, 400, dpi),
            text: glass.text,
            muted: glass.muted,
            well: glass.well,
        }
    }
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
    let enter = id == IDOK.0;
    let id = if enter { controls.focused() } else { id };
    // A quick second click arrives as a double click; it is a click too.
    if controls.is_button(id) && [BN_CLICKED, BN_DOUBLECLICKED].contains(&code) {
        if enter {
            controls.entered.set(id);
            super::sheet::wake(controls.parent);
        }
        return Told::Pressed(id);
    }
    Told::Other(id, code)
}

impl Controls {
    pub fn new(parent: HWND) -> Controls {
        Controls {
            parent,
            all: RefCell::default(),
            glass: RefCell::default(),
            entered: Cell::new(PLAIN),
        }
    }

    /// What Enter pressed since the last time.
    pub fn entered(&self) -> Option<i32> {
        Some(self.entered.replace(PLAIN)).filter(|id| *id != PLAIN)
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

    pub fn get(&self, id: i32) -> Option<HWND> {
        let is = |c: &&Control| c.id == id && id != PLAIN;
        self.all.borrow().iter().find(is).map(|c| c.hwnd)
    }

    pub fn is_button(&self, id: i32) -> bool {
        self.all.borrow().iter().any(|c| c.id == id && c.part.kind.is_button())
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
                if self.is_field(id) {
                    SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
            }
        }
    }

    fn is_field(&self, id: i32) -> bool {
        let is = |c: &Control| c.id == id && matches!(c.part.kind, Kind::Field(_));
        self.all.borrow().iter().any(is)
    }

    pub fn set(&self, id: i32, text: &str) {
        if let Some(hwnd) = self.get(id) {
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

    pub fn checked(&self, id: i32) -> bool {
        let Some(hwnd) = self.get(id) else { return false };
        // SAFETY: our own control; no pointers.
        unsafe { SendMessageW(hwnd, BM_GETCHECK, None, None) }.0 == 1
    }

    /// Letters and colours for [`Controls::show`]. Call it before, and again
    /// when the scale or the look changes.
    pub fn style(&self, new: GlassStyle) {
        let old = self.glass.replace(Some(new));
        let all = self.all.borrow();
        for c in all.iter() {
            self.dress(c);
        }
        // The controls have the new letters now.
        drop(old);
    }

    /// Give a field its letters, its hint and the colours of that.
    fn dress(&self, c: &Control) {
        let glass = self.glass.borrow();
        let Some(g) = glass.as_ref() else { return };
        let (font, hint, name) = match &c.part.kind {
            Kind::Field(f) if f.large => (&g.large, f.hint.as_str(), c.part.text.as_str()),
            Kind::Field(f) => (&g.font, f.hint.as_str(), c.part.text.as_str()),
            Kind::Area(name) => (&g.font, "", *name),
            _ => return,
        };
        spoken(c.hwnd, Some(name));
        let hint = Hint {
            text: hint.into(),
            font: font.handle(),
            ink: g.muted,
            ground: g.well,
        };
        HINTS.with_borrow_mut(|all| all.insert(c.hwnd.0 as isize, hint));
        // SAFETY: our own control; the font lives until `style` gives another
        // or the window is gone.
        unsafe {
            let font = WPARAM(font.handle().0 as usize);
            SendMessageW(c.hwnd, WM_SETFONT, Some(font), Some(LPARAM(1)));
        }
    }

    /// Make the window's controls those of `page`. What stays keeps what is
    /// typed in it, and the keyboard.
    pub fn show(&self, page: &Page) {
        let dpi = self.glass.borrow().as_ref().map_or(96, |g| g.dpi);
        let mut old = self.all.take();
        let mut all: Vec<Control> = Vec::new();
        let mut before = 0;
        for part in page.parts.iter().filter(|p| p.kind.is_control()) {
            let fits = |c: &Control| c.id == part.id && c.part.kind.same_control(&part.kind);
            let kept = old.iter().position(fits).map(|n| old.remove(n));
            let choice = part.kind.is_choice();
            // The first of a few choices begins a group; so does what follows.
            let group = !choice || before != part.kind.choices();
            before = part.kind.choices();
            let (c, was) = match kept {
                Some(mut c) => {
                    let was = std::mem::replace(&mut c.part, part.clone());
                    (Some(c), Some(was))
                }
                None => (self.make(part, group), None),
            };
            let Some(c) = c else { continue };
            let [x, y, w, h] = part.inside().map(|v| scale(v, dpi));
            let after = all.last().map(|c| c.hwnd);
            // SAFETY: our own controls, and strings that outlive the calls.
            unsafe {
                // Tab goes by this order.
                let _ = SetWindowPos(c.hwnd, after.or(Some(HWND_TOP)), x, y, w, h, SWP_NOACTIVATE);
                let _ = EnableWindow(c.hwnd, !part.off);
                let typed = matches!(part.kind, Kind::Field(_));
                if !typed && was.as_ref().map(|p| &p.text) != Some(&part.text) {
                    // Windows breaks lines in a field as it does in `\r\n` text.
                    let mut text = part.text.replace("\r\n", "\n").replace('\n', "\r\n");
                    if matches!(part.kind, Kind::Model(_)) {
                        // Else it makes the next letter a shortcut.
                        text = text.replace('&', "&&");
                    }
                    let _ = SetWindowTextW(c.hwnd, &HSTRING::from(text));
                }
                if !part.name.is_empty() && was.as_ref().map(|p| &p.name) != Some(&part.name) {
                    spoken(c.hwnd, Some(&part.name));
                    NAMED.with_borrow_mut(|all| all.insert(c.hwnd.0 as isize));
                }
                if choice || part.kind == Kind::Switch {
                    SendMessageW(c.hwnd, BM_SETCHECK, Some(WPARAM(part.on.into())), None);
                }
            }
            if was.map(|p| p.kind) != Some(part.kind.clone()) {
                self.dress(&c);
            }
            all.push(c);
        }
        walkable(&all);
        self.all.replace(all);
        for c in old {
            // SAFETY: a control of our own window.
            unsafe {
                let _ = DestroyWindow(c.hwnd);
            }
        }
        repaint(self.parent);
    }

    /// By itself Windows asks no field in a window like ours to paint: one
    /// that was made while the window was hidden never did.
    pub fn came_on_screen(&self) {
        for c in self.all.borrow().iter() {
            if matches!(c.part.kind, Kind::Field(_) | Kind::Area(_)) {
                repaint(c.hwnd);
            }
        }
    }

    fn make(&self, part: &Part, group: bool) -> Option<Control> {
        // Windows cuts a hole into the picture where a control is that does
        // not let it through.
        let mut ex = WS_EX_TRANSPARENT;
        let mut style = WS_CHILD | WS_VISIBLE;
        if group {
            style |= WS_GROUP;
        }
        if part.kind.is_used() {
            style |= WS_TABSTOP;
        }
        let (class, own, typed) = match &part.kind {
            k if k.is_button() => (w!("BUTTON"), BS_OWNERDRAW as u32, false),
            k if k.is_choice() => (w!("BUTTON"), BS_AUTORADIOBUTTON as u32, false),
            Kind::Switch => (w!("BUTTON"), BS_AUTOCHECKBOX as u32, false),
            Kind::Field(f) => {
                let dots = if f.secret { ES_PASSWORD } else { 0 };
                (w!("EDIT"), (ES_AUTOHSCROLL | dots) as u32, true)
            }
            Kind::Area(_) => (w!("EDIT"), (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, true),
            _ => (w!("STATIC"), NO_PREFIX, false),
        };
        if typed {
            // It draws itself, on a surface of its own above the picture.
            ex = WS_EX_LAYERED;
        }
        // SAFETY: a system class and a string that outlives the call; the
        // procedures are static, and the control goes with our window.
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                class,
                None,
                style | WINDOW_STYLE(own),
                0,
                0,
                0,
                0,
                Some(self.parent),
                Some(HMENU(part.id as isize as *mut _)),
                Some(window::instance()),
                None,
            )
            .ok()?;
            if typed {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                SendMessageW(hwnd, EM_SETLIMITTEXT, Some(WPARAM(LONGEST)), None);
                let _ = SetWindowSubclass(hwnd, Some(field_proc), 1, 0);
            } else if part.kind.is_used() {
                // Tab must not choose: without this, the keyboard arriving at a
                // round button counts as a click on it.
                SendMessageW(hwnd, BM_SETDONTCLICK, Some(WPARAM(1)), None);
                let _ = SetWindowSubclass(hwnd, Some(button_proc), 1, 0);
            }
            Some(Control {
                hwnd,
                id: part.id,
                part: part.clone(),
                solid: Cell::new(255),
            })
        }
    }

    /// What each part of `page`, as shown last, is like now.
    /// `under`: the window that the pointer is over.
    pub fn states(&self, page: &Page, under: Option<HWND>) -> Vec<State> {
        let focus = self.focused_hwnd();
        let all = self.all.borrow();
        let mut controls = all.iter();
        let state = |part: &Part| {
            if !part.kind.is_control() {
                return State::default();
            }
            let Some(c) = controls.next() else {
                return State::default();
            };
            let ask = |msg: u32| {
                // SAFETY: our own control; no pointers.
                unsafe { SendMessageW(c.hwnd, msg, None, None) }.0 as u32
            };
            let typed = matches!(part.kind, Kind::Field(_) | Kind::Area(_));
            let button = part.kind.is_used() && !typed;
            State {
                focus: part.kind.is_used() && focus == c.hwnd && (typed || ask(WM_QUERYUISTATE) & UISF_HIDEFOCUS == 0),
                down: button && ask(BM_GETSTATE) & PUSHED != 0,
                over: button && under == Some(c.hwnd),
                on: button && ask(BM_GETCHECK) == BST_CHECKED.0,
                seen: if matches!(part.kind, Kind::Area(_)) {
                    seen(c.hwnd)
                } else {
                    None
                },
                stand_in: None,
            }
        };
        page.parts.iter().map(state).collect()
    }

    /// [`Controls::states`] with the words in the fields: Windows paints those
    /// itself, and in no picture of ours. Never those of a field for a key.
    pub fn stand_ins(&self, page: &Page, under: Option<HWND>) -> Vec<State> {
        let mut states = self.states(page, under);
        for (part, state) in page.parts.iter().zip(&mut states) {
            state.stand_in = match &part.kind {
                Kind::Field(f) if f.secret => None,
                Kind::Field(_) | Kind::Area(_) => Some(self.lines(part)),
                _ => None,
            };
        }
        states
    }

    /// The lines that can be seen in a field, where Windows has them.
    fn lines(&self, part: &Part) -> Vec<Line> {
        let (glass, units) = (self.glass.borrow(), self.units(part.id));
        let Some((hwnd, glass)) = self.get(part.id).zip(glass.as_ref()) else {
            return Vec::new();
        };
        // They answer with 32 bits, and with -1 for what is not there.
        // SAFETY: our own control; no pointers.
        let ask = |msg: u32, n: usize| unsafe { SendMessageW(hwnd, msg, Some(WPARAM(n)), None) }.0 as i32;
        let place = |n: usize| match ask(EM_POSFROMCHAR, n) {
            -1 => None,
            at => Some((at as i16, (at >> 16) as i16)),
        };
        let part_of = |v: f32| v * 96.0 / glass.dpi as f32;
        let middle = paint::line_height(hwnd, HFONT(ask_font(hwnd))) as f32 / 2.0;
        let line = |from: usize, to: usize| {
            let text = String::from_utf16_lossy(units.get(from..to)?);
            let (x, y) = place(from)?;
            let at = (part_of(x.into()), part_of(f32::from(y) + middle));
            Some(Line {
                at,
                text: text.trim_end().to_owned(),
            })
        };
        if !matches!(part.kind, Kind::Area(_)) {
            return line(0, units.len()).filter(|_| !units.is_empty()).into_iter().collect();
        }
        let low = part.inside()[3] as f32;
        let mut lines = Vec::new();
        for n in ask(EM_GETFIRSTVISIBLELINE, 0).max(0) as usize..ask(EM_GETLINECOUNT, 0).max(0) as usize {
            let start = |n| usize::try_from(ask(EM_LINEINDEX, n)).ok();
            let Some(from) = start(n) else { break };
            let line = line(from, start(n + 1).unwrap_or(units.len()));
            if line.as_ref().is_some_and(|l| l.at.1 > low + middle) {
                break;
            }
            lines.extend(line.filter(|l| !l.text.is_empty()));
        }
        lines
    }

    /// Let each field be so solid, to 255. It is never quite gone: then a
    /// click would go through it.
    pub fn fade(&self, solid: impl Fn(i32) -> u8) {
        for c in self.all.borrow().iter() {
            if matches!(c.part.kind, Kind::Field(_) | Kind::Area(_)) {
                let now = solid(c.id).max(1);
                if c.solid.replace(now) != now {
                    // SAFETY: our own layered control.
                    let _ = unsafe { SetLayeredWindowAttributes(c.hwnd, COLORREF(0), now, LWA_ALPHA) };
                }
            }
        }
    }

    fn focused_hwnd(&self) -> HWND {
        // SAFETY: no arguments.
        unsafe { GetFocus() }
    }

    /// Answer WM_CTLCOLORSTATIC and WM_CTLCOLOREDIT.
    pub fn colors(&self, wparam: WPARAM) -> LRESULT {
        let glass = self.glass.borrow();
        let Some(g) = glass.as_ref() else { return LRESULT(0) };
        LRESULT(paint::control_colors(HDC(wparam.0 as *mut _), g.text, g.well).0 as isize)
    }

    /// The left button went down at this place of the window: beside the lines
    /// of an area it scrolls them a page. True when it was there.
    pub fn strip(&self, page: &Page, (x, y): (i32, i32)) -> bool {
        let dpi = self.glass.borrow().as_ref().map_or(96, |g| g.dpi);
        for part in page.parts.iter().filter(|p| matches!(p.kind, Kind::Area(_))) {
            let [left, top, w, h] = part.at.map(|v| scale(v, dpi));
            let strip = scale(STRIP + 6, dpi);
            let there = (left + w - strip..left + w).contains(&x) && (top..top + h).contains(&y);
            if let (true, Some(hwnd)) = (there, self.get(part.id)) {
                let half = seen(hwnd).map_or(0.5, |(from, to)| (from + to) / 2.0);
                let up = ((y - top) as f32) < half * h as f32;
                // SAFETY: our own control; no pointers.
                unsafe {
                    let page = if up { SB_PAGEUP } else { SB_PAGEDOWN };
                    SendMessageW(hwnd, EM_SCROLL, Some(WPARAM(page.0 as usize)), None);
                }
                repaint(self.parent);
                return true;
            }
        }
        false
    }

    /// An arrow key on a company or a model goes to the next one and chooses
    /// nothing. True when it was one.
    fn walk(&self, msg: &MSG) -> bool {
        let key = VIRTUAL_KEY(msg.wParam.0 as u16);
        let on = match key {
            VK_LEFT | VK_UP => false,
            VK_RIGHT | VK_DOWN => true,
            _ => return false,
        };
        let next = {
            let all = self.all.borrow();
            let Some(at) = all.iter().position(|c| c.hwnd == msg.hwnd) else {
                return false;
            };
            let kind = &all[at].part.kind;
            if !kind.is_walked() {
                return false;
            }
            let same = |c: &&Control| c.part.kind.choices() == kind.choices();
            let used = |c: &&Control| !c.part.off;
            let next = if on {
                all[at + 1..].iter().take_while(same).find(used)
            } else {
                all[..at].iter().rev().take_while(same).find(used)
            };
            next.map(|c| c.hwnd)
        };
        if let Some(next) = next {
            // SAFETY: our own controls; no pointers.
            unsafe {
                // The frame around what has the keyboard shows from now on.
                SendMessageW(
                    self.parent,
                    WM_CHANGEUISTATE,
                    Some(WPARAM((UIS_CLEAR | UISF_HIDEFOCUS << 16) as usize)),
                    None,
                );
                let _ = SetFocus(Some(next));
            }
        }
        true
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
        if msg.message == WM_KEYDOWN && self.walk(msg) {
            return true;
        }
        // SAFETY: a message of this thread and our own window.
        unsafe { IsDialogMessageW(self.parent, msg) }.as_bool()
    }
}

/// Tab comes to a group by the chosen one, and Windows takes that from all the
/// others: where nothing is chosen yet, it comes by the first.
fn walkable(all: &[Control]) {
    let mut rest = all;
    while let Some(first) = rest.first() {
        let kind = first.part.kind.choices();
        let n = rest.iter().take_while(|c| c.part.kind.choices() == kind).count();
        let (group, after) = rest.split_at(n);
        rest = after;
        if !first.part.kind.is_walked() || group.iter().any(|c| c.part.on) {
            continue;
        }
        if let Some(c) = group.iter().find(|c| !c.part.off) {
            // SAFETY: our own control; no pointers.
            unsafe {
                let style = GetWindowLongPtrW(c.hwnd, GWL_STYLE);
                SetWindowLongPtrW(c.hwnd, GWL_STYLE, style | WS_TABSTOP.0 as isize);
            }
        }
    }
}

/// How much fits in a field.
const LONGEST: usize = 2000;

pub fn composing() -> bool {
    COMPOSING.get()
}

struct Hint {
    text: String,
    font: HFONT,
    ink: Rgb,
    ground: Rgb,
}

thread_local! {
    /// An input method has letters in a field that are not chosen yet.
    static COMPOSING: Cell<bool> = const { Cell::new(false) };
    /// By the field it is in.
    static HINTS: RefCell<HashMap<isize, Hint>> = RefCell::default();
    /// Buttons with a name that is not their text.
    static NAMED: RefCell<HashSet<isize>> = RefCell::default();
}

/// The picture under the controls has to change.
fn repaint(parent: HWND) {
    // SAFETY: a window of this thread, or none.
    unsafe {
        let _ = InvalidateRect(Some(parent), None, false);
    }
}

/// `touched`: the user did something to it, so its window is the one that
/// moves. When the pointer or the keyboard goes away from it, another window
/// may have it already.
fn repaint_parent(hwnd: HWND, touched: bool) {
    // SAFETY: any handle may be asked.
    if let Ok(parent) = unsafe { GetParent(hwnd) } {
        match touched {
            true => super::sheet::wake(parent),
            false => repaint(parent),
        }
    }
}

fn goes_away(msg: u32) -> bool {
    [WM_MOUSELEAVE, WM_KILLFOCUS, WM_CAPTURECHANGED].contains(&msg)
}

/// What a screen reader calls a field: the text in it is not its name, and by
/// itself Windows takes the words before it. Without this it still works.
fn spoken(hwnd: HWND, name: Option<&str>) {
    // SAFETY: our own control, a class of Windows, and strings and a list that
    // outlive the calls.
    unsafe {
        let made: windows::core::Result<IAccPropServices> =
            CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER);
        let Ok(props) = made else { return };
        let (object, itself) = (OBJID_CLIENT.0 as u32, CHILDID_SELF);
        let _ = match name {
            Some(name) => props.SetHwndPropStr(hwnd, object, itself, PROPID_ACC_NAME, &HSTRING::from(name)),
            None => props.ClearHwndProps(hwnd, object, itself, &[PROPID_ACC_NAME]),
        };
    }
}

/// Which part of its lines an area shows; None when it shows all.
fn seen(hwnd: HWND) -> Option<(f32, f32)> {
    let mut r = RECT::default();
    // SAFETY: our own control and a valid out pointer; the device context goes
    // back with the old font in it.
    unsafe {
        let ask = |msg: u32| SendMessageW(hwnd, msg, None, None).0 as i32;
        let (first, all) = (ask(EM_GETFIRSTVISIBLELINE), ask(EM_GETLINECOUNT));
        GetClientRect(hwnd, &mut r).ok()?;
        let high = paint::line_height(hwnd, HFONT(ask_font(hwnd)));
        let fit = r.bottom / high.max(1);
        (all > fit && fit > 0).then(|| {
            let part = |n: i32| (n as f32 / all as f32).min(1.0);
            (part(first), part(first + fit))
        })
    }
}

fn ask_font(hwnd: HWND) -> *mut core::ffi::c_void {
    // SAFETY: our own control; no pointers.
    unsafe { SendMessageW(hwnd, WM_GETFONT, None, None) }.0 as *mut _
}

/// Windows says once when the pointer leaves this window, or its frame. True
/// when that is new: the pointer has just come.
pub fn tell_leaving(hwnd: HWND, frame: bool) -> bool {
    let mut ask = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_QUERY,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let wanted = if frame { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE };
    // SAFETY: a sized structure that outlives the calls.
    unsafe {
        let _ = TrackMouseEvent(&mut ask);
        if ask.dwFlags.contains(wanted) {
            return false;
        }
        (ask.dwFlags, ask.hwndTrack) = (wanted, hwnd);
        let _ = TrackMouseEvent(&mut ask);
    }
    true
}

/// Before the procedure of a button, a choice or a switch: whatever changes
/// what it looks like has to be painted by its window.
extern "system" fn button_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            if tell_leaving(hwnd, false) {
                // The pointer has just come.
                repaint_parent(hwnd, true);
            }
        }
        // There is nothing under it to wipe.
        WM_ERASEBKGND => return LRESULT(1),
        WM_DESTROY => {
            let named = NAMED.try_with(|all| all.borrow_mut().remove(&(hwnd.0 as isize)));
            if named == Ok(true) {
                spoken(hwnd, None);
            }
        }
        _ => {}
    }
    // SAFETY: the procedure that was there before.
    let answer = unsafe { DefSubclassProc(hwnd, msg, w, l) };
    let changes = [
        WM_SETFOCUS,
        WM_KILLFOCUS,
        WM_MOUSELEAVE,
        WM_LBUTTONDOWN,
        WM_LBUTTONUP,
        WM_CAPTURECHANGED,
        WM_ENABLE,
        WM_UPDATEUISTATE,
        BM_SETSTATE,
        BM_SETCHECK,
    ];
    if changes.contains(&msg) {
        repaint_parent(hwnd, !goes_away(msg));
    }
    answer
}

/// Before the procedure of a field or an area.
extern "system" fn field_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_DESTROY {
        spoken(hwnd, None);
    }
    match msg {
        WM_MOUSEMOVE => {
            tell_leaving(hwnd, false);
        }
        WM_IME_STARTCOMPOSITION => COMPOSING.set(true),
        WM_IME_ENDCOMPOSITION | WM_KILLFOCUS | WM_DESTROY => COMPOSING.set(false),
        _ => {}
    }
    if msg == WM_MOUSEWHEEL {
        // Without a scroll bar of Windows' own the wheel does nothing.
        let lines = -((w.0 >> 16) as u16 as i16 as isize) * 3 / WHEEL_DELTA as isize;
        // SAFETY: our own control; no pointers.
        unsafe { SendMessageW(hwnd, EM_LINESCROLL, None, Some(LPARAM(lines))) };
        return LRESULT(0);
    }
    // SAFETY: the procedure that was there before.
    let answer = unsafe { DefSubclassProc(hwnd, msg, w, l) };
    match msg {
        // One with a few lines would keep Tab, Enter and Esc for itself.
        WM_GETDLGCODE => return LRESULT(answer.0 & !(DLGC_WANTALLKEYS as isize)),
        WM_PAINT => {
            // SAFETY: our own control.
            let empty = unsafe { GetWindowTextLengthW(hwnd) } == 0;
            // Not there any more when the thread ends.
            let _ = HINTS.try_with(|all| {
                if let Some(hint) = all
                    .borrow()
                    .get(&(hwnd.0 as isize))
                    .filter(|h| empty && !h.text.is_empty())
                {
                    paint::hint(hwnd, &hint.text, hint.font, hint.ink, hint.ground);
                }
            });
        }
        WM_NCDESTROY => {
            let _ = HINTS.try_with(|all| all.borrow_mut().remove(&(hwnd.0 as isize)));
        }
        // A letter wipes only its own place: the rest of the hint would stay.
        WM_CHAR | WM_SETTEXT | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_KEYDOWN | WM_IME_ENDCOMPOSITION => {
            repaint(hwnd);
            repaint_parent(hwnd, true);
        }
        WM_MOUSELEAVE | WM_SETFOCUS | WM_KILLFOCUS | EM_LINESCROLL | EM_SCROLL | EM_SCROLLCARET => {
            repaint_parent(hwnd, !goes_away(msg));
        }
        _ => {}
    }
    answer
}
