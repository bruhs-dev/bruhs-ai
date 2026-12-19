mod alert;
mod controls;
mod document;
mod drawing;
mod gutter;
mod style;

use crate::{App, Completion, Key, Session, Shortcut, ShortcutKey, ShortcutRelease};
use controls::Mounted;
use std::{
    cell::RefCell,
    collections::HashMap,
    io,
    ptr::{null, null_mut},
    rc::Rc,
    sync::mpsc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::*,
        UI::{
            Controls::{DRAWITEMSTRUCT, ODT_BUTTON},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
};

const READY: u32 = WM_APP + 1;
const LOCAL: u32 = WM_APP + 2;
enum Event<'a> {
    Row(crate::RowPointer),
    ScrollbarHover(HWND, bool),
    Range(crate::ViewportPointer),
    ListRow(HWND, usize, bool, &'a mut Option<(Key, crate::Item)>),
    TextAction(HWND, usize, &'a mut Option<(Key, u64)>),
    RowInput(Key, crate::Input),
    Shortcut(HWND, Shortcut, u16, bool),
    Release(ShortcutRelease),
    Wheel(HWND, POINT, i16),
    Character(HWND, char),
    Document(&'a MSG, &'a mut document::Decoder),
    Layout,
    Local,
    Active(bool),
    Alert(String),
    Command(HWND, u32),
    Key(HWND, u32),
    Move(HWND, u16),
    Divider(HWND, crate::DividerEvent),
    Ready,
    Color(HWND, HDC),
    Canvas(HWND),
    Draw(HWND, crate::DrawEvent),
    DrawHit(&'a DRAWITEMSTRUCT),
    Erase(HDC),
}
type Handler = Rc<dyn Fn(Event<'_>) -> Option<LRESULT>>;
thread_local! {
    static HANDLER:RefCell<Option<Handler>>=const{RefCell::new(None)};
}
fn send(event: Event<'_>) -> Option<LRESULT> {
    HANDLER.with_borrow(Clone::clone).and_then(|f| f(event))
}

fn named_key(code: u16) -> Option<ShortcutKey> {
    Some(match code {
        VK_RETURN => ShortcutKey::Enter,
        VK_TAB => ShortcutKey::Tab,
        VK_ESCAPE => ShortcutKey::Escape,
        VK_BACK => ShortcutKey::Backspace,
        VK_HOME => ShortcutKey::Home,
        VK_END => ShortcutKey::End,
        VK_INSERT => ShortcutKey::Insert,
        VK_DELETE => ShortcutKey::Delete,
        VK_UP => ShortcutKey::Up,
        VK_DOWN => ShortcutKey::Down,
        VK_LEFT => ShortcutKey::Left,
        VK_RIGHT => ShortcutKey::Right,
        VK_PRIOR => ShortcutKey::PageUp,
        VK_NEXT => ShortcutKey::PageDown,
        VK_F1..=VK_F24 => ShortcutKey::Function(u8::try_from(code - VK_F1).ok()? + 1),
        _ => return None,
    })
}

fn shortcut(window: HWND, msg: &MSG) -> Option<Shortcut> {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return None;
    }
    // SAFETY: Inspect the current UI thread's message and its key state.
    // Exclude AltGr, which Windows can report as Control plus right Alt.
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key)) < 0 };
    let primary = down(VK_CONTROL);
    if (!primary && !down(VK_MENU)) || down(VK_RMENU) || down(VK_LWIN) || down(VK_RWIN)
        // SAFETY: Both handles come from this window's message loop.
        || (msg.hwnd != window && unsafe { IsChild(window, msg.hwnd) } == 0)
        || controls::composing(msg.hwnd)
    {
        return None;
    }
    let shift = down(VK_SHIFT);
    let alt = down(VK_MENU);
    let code = u16::try_from(msg.wParam).ok()?;
    if code == VK_F4 && alt {
        return None;
    }
    let Some(key) = named_key(code) else {
        // SAFETY: This mapping queries the active keyboard layout without
        // consuming a dead key. Its high bit disqualifies a dead key.
        let ch = char::from_u32(unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_CHAR) })?;
        return (!ch.is_control()).then(|| Shortcut {
            primary,
            ..Shortcut::character(ch, shift, alt)
        });
    };
    Some(Shortcut {
        primary,
        key,
        shift,
        alt,
    })
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16()
        .map(|u| if u == 0 { 0xfffd } else { u })
        .chain([0])
        .collect()
}

fn choose_files(window: HWND, title: &str, name: Option<&str>) -> crate::FileSelection {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let title = wide(title);
    let mut files = vec![0u16; 65536];
    if let Some(name) = name {
        let suggestion = wide(name);
        if suggestion.len() > files.len() {
            return Err(io::Error::other("Destination name is too long"));
        }
        files[..suggestion.len()].copy_from_slice(&suggestion);
    }
    let mut picker = OPENFILENAMEW {
        lStructSize: u32::try_from(std::mem::size_of::<OPENFILENAMEW>()).expect("structure size"),
        hwndOwner: window,
        lpstrTitle: title.as_ptr(),
        lpstrFile: files.as_mut_ptr(),
        nMaxFile: u32::try_from(files.len()).expect("buffer length"),
        Flags: OFN_EXPLORER
            | if name.is_some() {
                OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT
            } else {
                OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST
            }
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: Both UTF-16 buffers outlive the modal call. The output limit
    // counts code units and the owner is the active window on this thread.
    unsafe {
        let accepted = if name.is_some() {
            GetSaveFileNameW(&mut picker)
        } else {
            GetOpenFileNameW(&mut picker)
        };
        if accepted == 0 {
            return if CommDlgExtendedError() == 0 {
                Ok(Vec::new())
            } else {
                Err(io::Error::other("Could not select files"))
            };
        }
    }
    if name.is_some() {
        if let Some(end) = files.iter().position(|u| *u == 0) {
            files.truncate(end + 1)
        }
    }
    Ok(selected_paths(&files))
}

fn selected_paths(files: &[u16]) -> Vec<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    let mut parts = files
        .split(|c| *c == 0)
        .take_while(|p| !p.is_empty())
        .map(OsString::from_wide);
    let Some(first) = parts.next().map(PathBuf::from) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = parts.map(|name| first.join(name)).collect();
    if paths.is_empty() {
        paths.push(first);
    }
    paths
}

#[test]
fn file_prompt_decodes_explorer_paths() {
    use std::path::PathBuf;
    let root = r"C:\test files";
    let one = PathBuf::from(root).join("café 🟠.txt");
    assert_eq!(
        selected_paths(&wide(one.to_str().unwrap())),
        std::slice::from_ref(&one)
    );
    let many = format!("{root}\0café 🟠.txt\0two.png\0\0ignored");
    assert_eq!(
        selected_paths(&many.encode_utf16().collect::<Vec<_>>()),
        [one, PathBuf::from(root).join("two.png")]
    );
}
fn copy_text(window: HWND, value: &str) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};
    let units = wide(&value.replace("\r\n", "\n").replace('\n', "\r\n"));
    // SAFETY: Allocate enough movable storage for the UTF-16 text including
    // its terminator. Only an unlocked handle may pass to SetClipboardData.
    // After success the system owns it. All failure paths free our handle.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(units.as_slice()));
        if memory.is_null() {
            return false;
        }
        let data = GlobalLock(memory).cast::<u16>();
        if data.is_null() {
            GlobalFree(memory);
            return false;
        }
        data.copy_from_nonoverlapping(units.as_ptr(), units.len());
        GlobalUnlock(memory);
        if OpenClipboard(window) == 0 {
            GlobalFree(memory);
            return false;
        }
        let copied =
            EmptyClipboard() != 0 && !SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null();
        CloseClipboard();
        if !copied {
            GlobalFree(memory);
        }
        copied
    }
}

fn text(hwnd: HWND) -> String {
    // SAFETY: Read a local control into a buffer sized in UTF-16 units.
    unsafe {
        let size = GetWindowTextLengthW(hwnd).saturating_add(1);
        let mut buf = vec![0; usize::try_from(size).expect("text length")];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), size);
        String::from_utf16_lossy(&buf[..usize::try_from(n).expect("text length")])
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows supplies the handles and message parameters for the
    // registered window. The suggested DPI rectangle lives through this call.
    unsafe {
        match msg {
            WM_ACTIVATEAPP => {
                send(Event::Active(w != 0));
            }
            alert::MESSAGE => {
                if let Some(target) = alert::clicked(hwnd, l) {
                    if send(Event::Alert(target)).is_some() {
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        SetForegroundWindow(hwnd);
                    }
                }
                return 0;
            }
            WM_ACTIVATE if w & 0xffff == 0 => {
                send(Event::Range(crate::ViewportPointer::Cancel));
                send(Event::Row(crate::RowPointer::Cancel));
                send(Event::Release(ShortcutRelease::Deactivated));
            }
            WM_DRAWITEM if l != 0 => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_BUTTON {
                    if let Some(result) = send(Event::DrawHit(item)) {
                        return result;
                    }
                }
            }
            WM_ERASEBKGND => {
                if let Some(r) = send(Event::Erase(w as HDC)) {
                    return r;
                }
            }
            WM_SIZE => {
                send(Event::Layout);
                return 0;
            }
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                send(Event::Layout);
                return 0;
            }
            WM_COMMAND if l != 0 => {
                if let Some(result) = send(Event::Command(
                    l as HWND,
                    u32::try_from((w >> 16) & 65535).expect("notification"),
                )) {
                    return result;
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                if let Some(result) = send(Event::Color(l as HWND, w as HDC)) {
                    return result;
                }
            }
            LOCAL => {
                send(Event::Local);
                return 0;
            }
            READY => {
                send(Event::Ready);
                return 0;
            }
            WM_DESTROY => {
                alert::remove(hwnd);
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

struct Host<M: App> {
    preview: Option<(HWND, f64)>,
    suspended: crate::runtime::SuspendedEditors<Mounted>,
    window: HWND,
    session: Session<M>,
    controls: HashMap<Key, Mounted>,
    covered: Option<HashMap<Key, Mounted>>,
    fills: Vec<crate::Background>,
    style: style::Appearance,
    tx: mpsc::Sender<Completion<M::Action>>,
    rx: mpsc::Receiver<Completion<M::Action>>,
    error: Option<io::Error>,
}

impl<M: App> Host<M> {
    fn event(&mut self, event: Event<'_>) -> Option<LRESULT> {
        match event {
            Event::ListRow(hwnd, index, menu, result) => {
                let (&key, _) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                let crate::Control::List {
                    rows,
                    context,
                    transfer,
                    check,
                    ..
                } = &self.session.node(key)?.control
                else {
                    return None;
                };
                if (menu && context.is_none()) || (!menu && check.is_none() && transfer.is_none()) {
                    return None;
                }
                *result = Some((key, rows.items().get(index)?.clone()));
                return Some(0);
            }
            Event::TextAction(hwnd, offset, result) => {
                let (&key, _) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                let crate::Control::Document { actions, .. } = &self.session.node(key)?.control
                else {
                    return None;
                };
                let action = actions.iter().find(|a| a.utf16.contains(&offset))?;
                *result = Some((key, action.id()));
                return Some(0);
            }
            Event::ScrollbarHover(hwnd, over) => {
                let (&key, _) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                if self.session.hover_scrollbar(key, over) {
                    self.sync_fills();
                }
                return Some(0);
            }
            Event::Range(pointer) => {
                let revision = self.session.revision();
                let handled = self.session.viewport_pointer(pointer);
                if revision == self.session.revision() {
                    if handled {
                        self.sync_fills();
                    }
                    return handled.then_some(0);
                }
            }
            Event::Row(pointer) => {
                let revision = self.session.revision();
                let previous = self.session.row_drop_target();
                let consumed = self.session.row_pointer(pointer);
                self.sync_preview();
                if revision == self.session.revision() {
                    if previous != self.session.row_drop_target() {
                        self.sync_fills();
                    }
                    return consumed.then_some(0);
                }
            }
            Event::RowInput(key, input) => {
                if !self.session.input(key, input) {
                    return None;
                }
            }
            Event::Release(key) => {
                if !self.session.release_shortcut(key) {
                    return None;
                }
            }
            Event::Wheel(hwnd, mut point, ticks) => {
                let lines = f64::from(ticks) / 120.;
                let scale = style::scale(self.window);
                // SAFETY: Convert the wheel message's screen location to
                // client coordinates only for this window and its children.
                let local = unsafe {
                    (hwnd == self.window || IsChild(self.window, hwnd) != 0)
                        && ScreenToClient(self.window, &mut point) != 0
                };
                if !local
                    || !self.session.scroll_at(
                        f64::from(point.x) / scale,
                        f64::from(point.y) / scale,
                        -lines * 40.,
                    )
                {
                    let key = self
                        .controls
                        .iter()
                        .find_map(|(&key, c)| (c.hwnd == hwnd).then_some(key))?;
                    if !self.session.scroll_document(key, lines, false) {
                        return None;
                    }
                }
            }
            Event::Document(msg, decoder) => {
                let key = self
                    .controls
                    .iter()
                    .find_map(|(&key, c)| (c.hwnd == msg.hwnd).then_some(key))?;
                let crate::Control::Document {
                    key_input: Some(_),
                    text,
                    ..
                } = &self.session.node(key)?.control
                else {
                    return None;
                };
                if controls::composing(msg.hwnd) {
                    return None;
                }
                let Some(input) = decoder.decode(msg, text) else {
                    return (msg.message == WM_CHAR && (0xd800..=0xdfff).contains(&msg.wParam))
                        .then_some(0);
                };
                if !self.session.input(key, crate::Input::DocumentKey(input)) {
                    return None;
                }
            }
            Event::Character(hwnd, _) | Event::Shortcut(hwnd, ..) => {
                let focus = self
                    .controls
                    .iter()
                    .find_map(|(&key, c)| (c.hwnd == hwnd).then_some(key));
                let handled = match event {
                    Event::Character(_, ch) => self.session.character(ch, focus),
                    Event::Shortcut(_, shortcut, code, repeat) => {
                        self.session
                            .press_shortcut(shortcut, focus, code, repeat, |editor| {
                                self.controls.get(editor)?.editor_selection()
                            })
                    }
                    _ => unreachable!(),
                };
                if !handled {
                    return None;
                }
            }
            Event::Layout => {
                let mut bounds = RECT::default();
                // SAFETY: The parent is live while handling layout.
                unsafe { GetClientRect(self.window, &mut bounds) };
                let scale = style::scale(self.window);
                self.session.resize(
                    f64::from(bounds.right) / scale,
                    f64::from(bounds.bottom) / scale,
                );
            }
            Event::Local => {}
            Event::Active(active) => self.session.set_active(active),
            Event::Alert(target) => {
                if !self.session.activate_alert(&target) {
                    return None;
                }
            }
            Event::Ready => {
                let mut changed = false;
                for completed in self.rx.try_iter() {
                    changed |= self.session.complete_with_focus(completed, |key| {
                        // SAFETY: Read this window thread's current keyboard focus.
                        let focus = unsafe { GetFocus() };
                        self.controls
                            .get(key)
                            .is_some_and(|control| control.hwnd == focus)
                    });
                }
                if !changed {
                    return Some(0);
                }
            }
            Event::DrawHit(item) => {
                self.controls
                    .values()
                    .find(|c| c.hit_area && c.hwnd == item.hwndItem)?;
                self.style.draw_hit(self.window, item, &self.fills);
                return Some(1);
            }
            Event::Erase(dc) => return self.style.erase(self.window, dc, &self.fills),
            Event::Color(hwnd, dc) => {
                if self.preview.is_some_and(|(label, _)| label == hwnd) {
                    return self.style.color(dc, crate::Role::Button);
                }
                let control = self.controls.values().find(|c| c.hwnd == hwnd)?;
                return self.style.color(dc, control.role);
            }
            Event::Draw(hwnd, event) => {
                let (&key, _) = self
                    .controls
                    .iter()
                    .find(|(_, c)| c.hwnd == hwnd && c.layer.is_some())?;
                if !self.session.draw_input(key, event) {
                    return None;
                }
            }
            Event::Canvas(hwnd) => {
                let (&key, view) = self.controls.iter_mut().find(|(_, c)| c.hwnd == hwnd)?;
                if let Some(layer) = &mut view.layer {
                    layer.paint(hwnd);
                    return Some(0);
                }
                if let crate::Control::Canvas { scene, .. } = &self.session.node(key)?.control {
                    style::paint(hwnd, scene);
                    return Some(0);
                }
                return None;
            }
            Event::Divider(hwnd, event) => {
                let (&key, _) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                if !self.session.input(key, crate::Input::Divider(event)) {
                    return None;
                }
            }
            Event::Move(hwnd, code) => {
                let (&key, control) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                if control.role == crate::Role::Editor && !controls::composing(hwnd) {
                    return self.event(Event::Key(hwnd, u32::from(code)));
                }
                if control.role != crate::Role::Button {
                    return None;
                }
                let revision = self.session.revision();
                if !self.session.input(key, control.keystroke(u32::from(code))?) {
                    return None;
                }
                if revision == self.session.revision() {
                    let target = self.controls.get(self.session.take_focus()?)?;
                    // SAFETY: The focus target is a mounted button belonging to this window.
                    unsafe { SetFocus(target.hwnd) };
                    return Some(0);
                }
            }
            Event::Command(hwnd, _) | Event::Key(hwnd, _) => {
                let (&key, control) = self.controls.iter().find(|(_, c)| c.hwnd == hwnd)?;
                let input = match event {
                    Event::Command(_, code) => control.command(code)?,
                    Event::Key(_, code) => control.keystroke(code)?,
                    _ => unreachable!(),
                };
                if !self.session.input_with_selection(key, input, |editor| {
                    self.controls.get(editor)?.editor_selection()
                }) {
                    return None;
                }
            }
        }
        if let Err(error) = self.sync() {
            self.error = Some(error);
            // SAFETY: Only close this host's own window on a failed mount.
            unsafe { PostMessageW(self.window, WM_CLOSE, 0, 0) };
        }
        Some(0)
    }

    fn sync_fills(&mut self) {
        if self.fills != self.session.backgrounds() {
            self.session.backgrounds().clone_into(&mut self.fills);
            // SAFETY: Invalidate the live parent client area for the next paint.
            unsafe {
                InvalidateRect(self.window, std::ptr::null(), 1);
                for child in self.controls.values().filter(|c| c.hit_area) {
                    InvalidateRect(child.hwnd, std::ptr::null(), 0);
                }
            }
        }
    }

    fn sync(&mut self) -> io::Result<()> {
        let parent = self.window.addr();
        self.session.poll_frame(move || {
            // SAFETY: As for READY, only post a wake-up with no data pointers.
            unsafe { PostMessageW(parent as HWND, LOCAL, 0, 0) };
        });
        let dpi = style::scale(self.window);
        self.sync_fills();
        self.sync_preview();
        if self.session.dialog_bounds().is_some() {
            if self.covered.is_none() {
                for control in self.controls.values() {
                    // SAFETY: Controls are still live and owned by this host.
                    unsafe {
                        ShowWindow(control.hwnd, SW_HIDE);
                    }
                }
                self.covered = Some(std::mem::take(&mut self.controls));
            }
        } else if let Some(previous) = self.covered.take() {
            self.controls = previous;
            for control in self.controls.values() {
                // SAFETY: Controls remained mounted under the dialog.
                unsafe {
                    ShowWindow(control.hwnd, SW_SHOWNA);
                }
            }
        }
        self.session.sync_suspended_editor(
            &mut self.suspended,
            &mut self.controls,
            Mounted::editor_id,
            // SAFETY: The retained child HWND belongs to this host throughout.
            |m| unsafe {
                ShowWindow(m.hwnd, SW_HIDE);
            },
            // SAFETY: The same editor is returning to the same owner.
            |m| unsafe {
                ShowWindow(m.hwnd, SW_SHOWNA);
            },
        );
        self.controls.retain(|key, control| {
            self.session
                .node(key)
                .is_some_and(|node| control.matches(&node.control))
        });
        for node in self.session.nodes() {
            let control = match self.controls.entry(node.key) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(Mounted::new(self.window, &node.control)?)
                }
            };
            control.sync(node, dpi, &mut self.style)?;
        }
        let request = self.session.take_editor_selection();
        let focus = request.as_ref().map(|(key, _)| *key);
        if let Some(control) = focus.and_then(|key| self.controls.get(key)) {
            // SAFETY: This is a freshly mounted child of the active window.
            unsafe {
                SetFocus(control.hwnd);
                if let Some((key, Some(range))) = request {
                    if let Some(crate::Control::Editor { value, .. }) =
                        self.session.node(key).map(|n| &n.control)
                    {
                        let units =
                            |byte: usize| controls::native(&value[..byte]).encode_utf16().count();
                        SendMessageW(
                            control.hwnd,
                            windows_sys::Win32::UI::Controls::EM_SETSEL,
                            units(range.start),
                            isize::try_from(units(range.end)).expect("native caret"),
                        );
                        SendMessageW(
                            control.hwnd,
                            windows_sys::Win32::UI::Controls::EM_SCROLLCARET,
                            0,
                            0,
                        );
                    }
                }
                if matches!(
                    focus
                        .and_then(|key| self.session.node(key))
                        .map(|n| &n.control),
                    Some(crate::Control::Field {
                        select_on_focus: true,
                        ..
                    })
                ) {
                    SendMessageW(
                        control.hwnd,
                        windows_sys::Win32::UI::Controls::EM_SETSEL,
                        0,
                        -1,
                    );
                }
            }
        }
        if let Some((key, id)) = self.session.take_row_menu() {
            if let (Some(control), Some(crate::Control::List { rows, .. })) = (
                self.controls.get(key),
                self.session.node(key).map(|node| &node.control),
            ) {
                if let Some(index) = rows.position(id) {
                    controls::post_row_menu(control.hwnd, index);
                }
            }
        }
        for request in self.session.take_requests() {
            let tx = self.tx.clone();
            let parent = self.window.addr();
            std::thread::spawn(move || {
                if let Some(value) = request.run_on_worker() {
                    if tx.send(value).is_ok() {
                        // SAFETY: This is only a wakeup. No pointer to application
                        // data is posted, including after the window closes.
                        unsafe { PostMessageW(parent as HWND, READY, 0, 0) };
                    }
                }
            });
        }
        Ok(())
    }
}

struct Platform {
    previous: DPI_AWARENESS_CONTEXT,
    rich: HMODULE,
}
impl Drop for Platform {
    fn drop(&mut self) {
        // SAFETY: The application loop has released all rich edit controls.
        unsafe {
            if !self.rich.is_null() {
                FreeLibrary(self.rich);
            }
            if !self.previous.is_null() {
                SetThreadDpiAwarenessContext(self.previous);
            }
        }
    }
}

pub(super) fn run<M: App>(title: &str, width: u16, height: u16, model: M) -> io::Result<()> {
    if HANDLER.with_borrow(Option::is_some) {
        return Err(io::Error::other("Peel is already running"));
    }
    // SAFETY: Restore the calling thread's DPI context on return. Load the
    // OS rich edit control exclusively from the system directory.
    let platform = unsafe {
        Platform {
            previous: SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2),
            rich: LoadLibraryExW(w!("msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32),
        }
    };
    if platform.rich.is_null() {
        return Err(io::Error::last_os_error());
    }
    let style = style::Appearance::new(model.theme())?;
    let class = w!("PeelRustWindow");
    // SAFETY: The class uses a static name and procedure. The window copies
    // its title during creation and runs on this same thread until destroyed.
    let window = unsafe {
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(io::Error::last_os_error());
        }
        let flags = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let dpi = GetDpiForSystem();
        let mut r = RECT {
            right: style::pixels(f64::from(width) * f64::from(dpi) / 96.),
            bottom: style::pixels(f64::from(height) * f64::from(dpi) / 96.),
            ..Default::default()
        };
        AdjustWindowRectExForDpi(&mut r, flags, 0, 0, dpi);
        CreateWindowExW(
            0,
            class,
            wide(title).as_ptr(),
            flags,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    let (tx, rx) = mpsc::channel();
    let mut session = Session::new(model, width.into(), height.into());
    session.set_clipboard_reader(move || document::paste(window));
    let name = title.to_owned();
    session.set_alert_sink(move |alert| alert::post(window, &name, alert));
    session.set_announcer(|_| {});
    session.set_clipboard_writer(move |text| copy_text(window, text));
    let host = Rc::new(RefCell::new(Host {
        window,
        session,
        controls: HashMap::new(),
        preview: None,
        suspended: Default::default(),
        covered: None,
        fills: Vec::new(),
        style,
        tx,
        rx,
        error: None,
    }));
    let target = host.clone();
    HANDLER.replace(Some(Rc::new(move |event| {
        target.try_borrow_mut().ok()?.event(event)
    })));
    send(Event::Layout);
    // SAFETY: This thread owns the window. No host borrow is held across
    // the dispatch loop, including calls that re-enter the window procedure.
    let result = unsafe {
        ShowWindow(window, SW_SHOW);
        let mut msg = MSG::default();
        let mut decoder = document::Decoder::default();
        loop {
            let prompt = host.borrow_mut().session.take_file_prompt();
            if let Some(prompt) = prompt {
                let paths = choose_files(window, prompt.title, prompt.suggested_name);
                if let Some(result) = prompt.finish(paths) {
                    host.borrow_mut().session.complete(result);
                    send(Event::Local);
                }
                continue;
            }
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => break Err(io::Error::last_os_error()),
                0 => break Ok(()),
                _ => {
                    if matches!(msg.message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
                        let target = WindowFromPoint(msg.pt);
                        let mut local = msg.pt;
                        if !target.is_null()
                            && IsChild(window, target) != 0
                            && ScreenToClient(target, &mut local) != 0
                        {
                            let scale = style::scale(target);
                            let bytes = msg.wParam.to_le_bytes();
                            let amount = f64::from(i16::from_le_bytes([bytes[2], bytes[3]])) / 3.;
                            let (dx, dy) = if msg.message == WM_MOUSEHWHEEL {
                                (amount, 0.)
                            } else {
                                (0., -amount)
                            };
                            let event = crate::DrawEvent::Scroll {
                                x: f64::from(local.x) / scale,
                                y: f64::from(local.y) / scale,
                                dx,
                                dy,
                                zoom: GetKeyState(i32::from(VK_CONTROL)) < 0,
                            };
                            if send(Event::Draw(target, event)).is_some() {
                                continue;
                            }
                        }
                    }
                    if msg.message == WM_MOUSEWHEEL {
                        let bytes = msg.wParam.to_le_bytes();
                        let ticks = i16::from_le_bytes([bytes[2], bytes[3]]);
                        if send(Event::Wheel(WindowFromPoint(msg.pt), msg.pt, ticks)).is_some() {
                            continue;
                        }
                    }
                    if msg.message == WM_CHAR
                        && msg.lParam & (1 << 30) == 0
                        && u8::try_from(msg.wParam).is_ok_and(|b| b.is_ascii_graphic())
                        && (msg.hwnd == window || IsChild(window, msg.hwnd) != 0)
                        && [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                            .iter()
                            .all(|key| GetKeyState(i32::from(*key)) >= 0)
                        && !controls::composing(msg.hwnd)
                        && send(Event::Character(
                            msg.hwnd,
                            char::from(u8::try_from(msg.wParam).expect("ASCII character")),
                        ))
                        .is_some()
                    {
                        continue;
                    }
                    if let Ok(code) = u16::try_from(msg.wParam) {
                        if matches!(msg.message, WM_KEYUP | WM_SYSKEYUP) {
                            send(Event::Release(match code {
                                VK_CONTROL | VK_LCONTROL | VK_RCONTROL => ShortcutRelease::Primary,
                                VK_MENU | VK_LMENU | VK_RMENU => ShortcutRelease::Alt,
                                VK_SHIFT | VK_LSHIFT | VK_RSHIFT => ShortcutRelease::Shift,
                                _ => ShortcutRelease::Key(code),
                            }));
                        }
                        if msg.message == WM_KEYDOWN
                            && GetFocus() == msg.hwnd
                            && [VK_MENU, VK_LWIN, VK_RWIN]
                                .iter()
                                .all(|k| GetKeyState(i32::from(*k)) >= 0)
                            && host
                                .borrow()
                                .controls
                                .values()
                                .any(|m| m.hwnd == msg.hwnd && m.layer.is_some())
                        {
                            let primary = GetKeyState(i32::from(VK_CONTROL)) < 0;
                            let shift = GetKeyState(i32::from(VK_SHIFT)) < 0;
                            let key = named_key(code).or_else(|| {
                                char::from_u32(MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_CHAR))
                                    .map(ShortcutKey::Character)
                            });
                            let mut buf = [0; 4];
                            if let Some(k) = key.and_then(|key| key.name(&mut buf)) {
                                if send(Event::Draw(
                                    msg.hwnd,
                                    crate::DrawEvent::Key {
                                        key: k.into(),
                                        primary,
                                        shift,
                                    },
                                ))
                                .is_some()
                                {
                                    continue;
                                }
                            }
                        }
                        if shortcut(window, &msg).is_some_and(|key| {
                            send(Event::Shortcut(
                                msg.hwnd,
                                key,
                                code,
                                msg.lParam & (1 << 30) != 0,
                            ))
                            .is_some()
                        }) {
                            continue;
                        }
                    }
                    if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR)
                        && GetFocus() == msg.hwnd
                        && send(Event::Document(&msg, &mut decoder)).is_some()
                    {
                        continue;
                    }
                    if msg.message == WM_KEYDOWN
                        && GetFocus() == msg.hwnd
                        && u16::try_from(msg.wParam).is_ok_and(|code| match code {
                            VK_ESCAPE if !controls::composing(msg.hwnd) => {
                                send(Event::Key(msg.hwnd, u32::from(code))).is_some()
                            }
                            VK_UP | VK_DOWN | VK_HOME | VK_END | VK_LEFT | VK_RIGHT => {
                                send(Event::Move(msg.hwnd, code)).is_some()
                            }
                            _ => false,
                        })
                    {
                        continue;
                    }
                    if IsDialogMessageW(window, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    };
    HANDLER.take();
    // SAFETY: A quit message may precede WM_DESTROY on startup failure.
    unsafe {
        if IsWindow(window) != 0 {
            DestroyWindow(window);
        }
    }
    let error = host.borrow_mut().error.take();
    error.map_or(result, Err)
}
