//! The tray icon and its menu.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, HICON, HMENU, LR_DEFAULTCOLOR,
    MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::{HSTRING, PCWSTR};

use crate::ico;
use crate::shell::{Command, Entry, Item};
use crate::tooltip::MAX_UNITS;

/// The icon's number in the tray; there is only one.
pub const ICON_ID: u32 = 1;

/// An icon made from an .ico file in the program. Destroyed when it drops.
pub struct Icon(pub HICON);

impl Icon {
    pub fn new(file: &[u8], size: i32) -> Result<Icon, String> {
        let data = ico::image(file, size.max(1) as u32).ok_or("not an icon file")?;
        // SAFETY: the bytes outlive the call; Windows copies them.
        unsafe { CreateIconFromResourceEx(data, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }
            .map(Icon)
            .map_err(|e| format!("icon: {e}"))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: made here, destroyed once.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

fn data(owner: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: owner,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Put the icon into the tray, or change the one that is there. False when
/// Explorer does not answer (it is starting, or gone): try again later.
pub fn show(owner: HWND, callback: u32, icon: &Icon, tip: &str) -> bool {
    let mut d = data(owner);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = callback;
    d.hIcon = icon.0;
    let mut units = [0u16; MAX_UNITS + 1];
    for (to, from) in units[..MAX_UNITS].iter_mut().zip(tip.encode_utf16()) {
        *to = from;
    }
    d.szTip = units;
    // SAFETY: a sized structure that outlives the calls.
    unsafe {
        if Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            return true;
        }
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            return false;
        }
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &d).as_bool()
    }
}

pub fn remove(owner: HWND) {
    // SAFETY: a sized structure that outlives the call.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(owner));
    }
}

/// Destroys the menu and its submenus.
struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: made in `build`, destroyed once.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn flags(item: &Item) -> MENU_ITEM_FLAGS {
    let mut flags = MF_STRING;
    if !item.enabled {
        flags |= MF_GRAYED;
    }
    if item.checked {
        flags |= MF_CHECKED;
    }
    flags
}

/// `commands` collects what each number in the menu stands for, from 1.
fn build(entries: &[Entry], commands: &mut Vec<Command>) -> windows::core::Result<Menu> {
    let add = |menu: &Menu, item: &Item, commands: &mut Vec<Command>| {
        let id = item.command.map_or(0, |command| {
            commands.push(command);
            commands.len()
        });
        // SAFETY: a menu of ours; Windows copies the text.
        unsafe { AppendMenuW(menu.0, flags(item), id, &HSTRING::from(&item.label)) }
    };
    // SAFETY: menus made here and owned by `Menu`, or by their parent menu.
    unsafe {
        let menu = Menu(CreatePopupMenu()?);
        for entry in entries {
            match entry {
                Entry::Item(item) => add(&menu, item, commands)?,
                Entry::Line => AppendMenuW(menu.0, MF_SEPARATOR, 0, PCWSTR::null())?,
                Entry::Submenu(label, items) => {
                    let sub = Menu(CreatePopupMenu()?);
                    for item in items {
                        add(&sub, item, commands)?;
                    }
                    AppendMenuW(menu.0, MF_POPUP, sub.0.0 as usize, &HSTRING::from(label))?;
                    // The parent destroys it from here on.
                    std::mem::forget(sub);
                }
            }
        }
        Ok(menu)
    }
}

/// Show the menu at `at` and wait for a choice; None when it was closed.
pub fn choose(owner: HWND, at: POINT, entries: &[Entry]) -> Option<Command> {
    let mut commands = Vec::new();
    let menu = build(entries, &mut commands).ok()?;
    // SAFETY: a window of this thread and a live menu.
    unsafe {
        // Without this the menu stays open when the user clicks elsewhere.
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenu(menu.0, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, owner, None);
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        commands.get(usize::try_from(chosen.0).ok()?.checked_sub(1)?).copied()
    }
}
