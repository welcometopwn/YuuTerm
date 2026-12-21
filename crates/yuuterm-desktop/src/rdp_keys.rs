//! Windows key combinations for RDP sessions set to "on the remote computer".
//!
//! The control's own hook (KeyboardHookMode 1) let Win and Alt+Tab reach the
//! local Windows in this host. A
//! low-level hook inside YuuTerm's process was not called while a YuuTerm
//! window was in the foreground, on a dedicated thread and reinstalled every
//! second alike, while a hook in another process saw every key. So a helper
//! process (this executable with `--rdp-key-hook <pid>`) holds the hook. While
//! YuuTerm is the foreground application and the focus is inside a control host
//! marked by `register`, it takes those combinations and posts them to a
//! receiver window on YuuTerm's UI thread, which sends them into the session
//! with the control's SendKeys (rdp::forward_key). Posting key messages to the
//! control's input window was ignored for Win. The helper ends with YuuTerm.
use std::{
    cell::Cell,
    sync::{
        Once,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL,
                VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
                VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_TAB,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
use yuuterm_core::RdpShortcut;

/// Command-line switch that runs the helper instead of the application.
pub const HELPER_ARG: &str = "--rdp-key-hook";
/// Window property on control hosts whose combinations go to the remote.
const PROPERTY: windows::core::PCWSTR = w!("YuuTermRdpRemoteKeys");
const INPUT_HOST: windows::core::PCWSTR = w!("YuuTermRdpInputHost");
const REGISTRATION: windows::core::PCWSTR = w!("YuuTermRdpKeyRegistration");
static NEXT_REGISTRATION: AtomicUsize = AtomicUsize::new(1);
const SHORTCUT_MASK: windows::core::PCWSTR = w!("YuuTermRdpShortcutMask");
static HELPER: Once = Once::new();
/// YuuTerm's process ID, in the helper.
static PARENT: AtomicU32 = AtomicU32::new(0);

/// Only the helper's hook thread owns this state. A Windows-key press in
/// one desktop must never synthesize Ctrl+Esc in a different desktop.
#[derive(Clone, Copy, Default)]
struct HeldKeys {
    host: HWND,
    receiver: HWND,
    generation: usize,
    win_alone: Option<VIRTUAL_KEY>,
    mods_sent: u32,
    pending_win: Option<(VIRTUAL_KEY, u32)>,
    win_sent: Option<u32>,
    // First key of a deferred remote chord, paired with its own key-up.
    companion: Option<(VIRTUAL_KEY, u32)>,
    local_tab: bool,
    win_spent: Option<VIRTUAL_KEY>,
    tab_sent: Option<bool>,
    escape_sent: Option<bool>,
}

impl HeldKeys {
    #[cfg(test)]
    fn for_host(self, host: HWND) -> Self {
        if self.host == host {
            self
        } else {
            Self {
                host,
                ..Self::default()
            }
        }
    }

    fn start_menu(&mut self, vk: VIRTUAL_KEY, up: bool) -> bool {
        let win = matches!(vk, VK_LWIN | VK_RWIN);
        if !up {
            self.win_alone = win.then_some(vk);
        }
        win && up && self.win_alone.take() == Some(vk)
    }

    // Keep repeats and key-up on the path that accepted key-down, even
    // when the user releases Alt or Ctrl before Tab or Esc.
    fn route(&mut self, vk: VIRTUAL_KEY, up: bool, remote: bool) -> bool {
        let sent = match vk {
            VK_TAB => &mut self.tab_sent,
            VK_ESCAPE => &mut self.escape_sent,
            _ => return remote,
        };
        if up {
            return sent.take().unwrap_or(false);
        }
        *sent.get_or_insert(remote)
    }
}

/// Message the helper posts to the receiver: wParam the control host, lParam
/// the forwarded key (`key_data`) with these flags.
const WM_FORWARD_KEY: u32 = WM_APP + 0x79;
const KEY_UP: u32 = 0x1_0000;
/// The Windows key pressed alone: open the Start menu.
const START: u32 = 0x2_0000;
/// Release the MOD_* modifiers instead of sending a key.
const MODS_UP: u32 = 0x4_0000;
const MOD_CTRL: u32 = 0x8_0000;
const MOD_SHIFT: u32 = 0x10_0000;
const MOD_ALT: u32 = 0x20_0000;

thread_local! {
    static HELD: Cell<HeldKeys> = Cell::default();
    /// Message-only window on the UI thread that hands forwarded keys to the
    /// session's control (its COM interfaces live on this thread).
    static RECEIVER: HWND = receiver();
}

fn receiver() -> HWND {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(receive),
            lpszClassName: w!("YuuTermRdpKeys"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("YuuTermRdpKeys"),
            None,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .unwrap_or_default()
    }
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_FORWARD_KEY {
        let host = HWND(wparam.0 as *mut _);
        let data = lparam.0 as u32;
        // Left Ctrl 0x1D, Shift 0x2A, Alt 0x38.
        let mods: Vec<i32> = [(MOD_CTRL, 0x1D), (MOD_SHIFT, 0x2A), (MOD_ALT, 0x38)]
            .into_iter()
            .filter(|(bit, _)| data & bit != 0)
            .map(|(_, scan)| scan)
            .collect();
        if data & MODS_UP != 0 {
            crate::rdp::forward_keys(host, &mods, true);
        } else {
            crate::rdp::forward_key(
                host,
                &mods,
                (data & 0xFFFF) as i32,
                data & KEY_UP != 0,
                data & START != 0,
            );
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Routes the combinations of this control host to the remote computer. The
/// property holds the receiver window the helper posts the keys to.
pub fn register(host: HWND, mut mask: u32, local_task_view: bool) {
    if local_task_view && mask & RdpShortcut::Windows.bit() != 0 {
        mask |= LOCAL_TASK_VIEW;
    }
    let receiver = RECEIVER.with(|r| *r);
    if receiver.is_invalid() {
        eprintln!("rdp: keyboard receiver unavailable; Windows key combinations stay local");
        return;
    }
    unsafe {
        let generation = NEXT_REGISTRATION.fetch_add(1, Ordering::Relaxed);
        if SetPropW(host, REGISTRATION, Some(HANDLE(generation as *mut _))).is_err() {
            return;
        }
        if SetPropW(host, SHORTCUT_MASK, Some(HANDLE(mask as usize as *mut _))).is_err() {
            return;
        }
        let _ = SetPropW(host, PROPERTY, Some(HANDLE(receiver.0)));
    }
    HELPER.call_once(|| {
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg(HELPER_ARG)
                .arg(std::process::id().to_string())
                .spawn()
        });
        if let Err(e) = started {
            eprintln!(
                "rdp: keyboard helper unavailable ({e}); Windows key combinations stay local"
            );
        }
    });
}

fn owned_by(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
    owner == pid
}

pub fn bind_input(host: HWND, input: &mut HWND) {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
        let mut class = [0u16; 32];
        let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
        if class[..len]
            .iter()
            .copied()
            .eq("IHWindowClass".encode_utf16())
            && owned_by(hwnd, std::process::id())
        {
            unsafe { *(data.0 as *mut HWND) = hwnd };
            return false.into();
        }
        true.into()
    }
    unsafe {
        if !input.is_invalid() && GetPropW(*input, INPUT_HOST).0 == host.0 {
            return;
        }
        let mut found = HWND::default();
        let _ = EnumChildWindows(
            Some(host),
            Some(visit),
            LPARAM(std::ptr::from_mut(&mut found) as isize),
        );
        if !found.is_invalid() && SetPropW(found, INPUT_HOST, Some(HANDLE(host.0))).is_ok() {
            *input = found;
        }
    }
}

pub fn unregister(host: HWND, input: HWND) {
    unsafe {
        if !input.is_invalid() && GetPropW(input, INPUT_HOST).0 == host.0 {
            let _ = RemovePropW(input, INPUT_HOST);
        }
        let _ = RemovePropW(host, PROPERTY);
        let _ = RemovePropW(host, SHORTCUT_MASK);
        let _ = RemovePropW(host, REGISTRATION);
    }
}

/// The helper: hooks the keyboard until YuuTerm's process `parent` ends.
pub fn run_helper(parent: &str) {
    let Ok(parent) = parent.parse::<u32>() else {
        return;
    };
    PARENT.store(parent, Ordering::Relaxed);
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent) else {
            return;
        };
        PARENT_HANDLE.store(process.0 as usize, Ordering::Relaxed);
        rehook();
        if HOOK.load(Ordering::Relaxed) != 0 {
            let _ = SetTimer(None, 0, 500, Some(parent_check));
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let _ = CloseHandle(process);
    }
}

static PARENT_HANDLE: AtomicUsize = AtomicUsize::new(0);
/// The helper's installed hook.
static HOOK: AtomicUsize = AtomicUsize::new(0);

/// Installs the hook again so it is the newest. The RDP control installs its
/// own hook when it connects or gets the focus; Windows calls the newest hook
/// first, and the control's did not pass the keys on (27 October 2026).
fn rehook() {
    unsafe {
        let Ok(new) = GetModuleHandleW(None).and_then(|module| {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(module.into()), 0)
        }) else {
            return;
        };
        let old = HOOK.swap(new.0 as usize, Ordering::Relaxed);
        if old != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(old as *mut _));
        }
    }
}

/// Every 500 ms: ends with YuuTerm, and stays the newest hook while YuuTerm is
/// the foreground application.
unsafe extern "system" fn parent_check(_: HWND, _: u32, _: usize, _: u32) {
    let process = HANDLE(PARENT_HANDLE.load(Ordering::Relaxed) as *mut _);
    if unsafe { WaitForSingleObject(process, 0) } == WAIT_OBJECT_0 {
        unsafe { PostQuitMessage(0) };
        return;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    if !HELD.get().host.is_invalid() {
        focused_state(target());
    }
    if pid == PARENT.load(Ordering::Relaxed) {
        rehook();
    }
}

/// The marked control host holding the focus and its receiver window, while
/// YuuTerm is the foreground application.
fn target() -> Option<(HWND, HWND)> {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        if pid != PARENT.load(Ordering::Relaxed) {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // The control's input window (IHWindowClass) runs on its own thread;
        // thread 0 is the foreground input queue.
        GetGUIThreadInfo(0, &mut info).ok()?;
        route(info.hwndFocus, pid)
    }
}

fn route(mut window: HWND, pid: u32) -> Option<(HWND, HWND)> {
    unsafe {
        while !window.is_invalid() && owned_by(window, pid) {
            let host = HWND(GetPropW(window, INPUT_HOST).0);
            if !host.is_invalid() && owned_by(host, pid) {
                let receiver = HWND(GetPropW(host, PROPERTY).0);
                if !receiver.is_invalid() && owned_by(receiver, pid) {
                    return Some((host, receiver));
                }
            }
            let receiver = GetPropW(window, PROPERTY);
            if !receiver.is_invalid() && owned_by(HWND(receiver.0), pid) {
                return Some((window, HWND(receiver.0)));
            }
            window = GetParent(window).unwrap_or_default();
        }
        None
    }
}

#[cfg(feature = "capture")]
pub fn input_routes_to(input: HWND, host: HWND) -> bool {
    route(input, std::process::id()).is_some_and(|(target, _)| target == host)
}

/// Whether this key belongs to a combination the local Windows would take.
fn shortcut(vk: VIRTUAL_KEY, alt: bool, ctrl: bool, shift: bool) -> Option<RdpShortcut> {
    use RdpShortcut::*;
    match vk {
        VK_LWIN | VK_RWIN => Some(Windows),
        VK_TAB if alt => Some(AltTab),
        VK_ESCAPE if alt => Some(AltEsc),
        VK_ESCAPE if ctrl && shift => Some(CtrlShiftEsc),
        VK_ESCAPE if ctrl => Some(CtrlEsc),
        _ => None,
    }
}

/// Forwarded key: scan code, 0x100 for extended keys, KEY_UP for a release.
fn key_data(scan: u32, extended: bool, up: bool) -> u32 {
    let mut data = scan & 0xFF;
    if extended {
        data |= 0x100;
    }
    if up {
        data |= KEY_UP;
    }
    data
}

/// The MOD_* bit of a modifier key, if it is one.
fn modifier(vk: VIRTUAL_KEY) -> u32 {
    match vk {
        VK_LCONTROL | VK_RCONTROL | VK_CONTROL => MOD_CTRL,
        VK_LSHIFT | VK_RSHIFT | VK_SHIFT => MOD_SHIFT,
        VK_LMENU | VK_RMENU | VK_MENU => MOD_ALT,
        _ => 0,
    }
}

/// Modifiers held while a key is pressed.
fn held(alt: bool) -> u32 {
    let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
    let mut mods = 0;
    if down(VK_CONTROL) {
        mods |= MOD_CTRL;
    }
    if down(VK_SHIFT) {
        mods |= MOD_SHIFT;
    }
    if alt {
        mods |= MOD_ALT;
    }
    mods
}

fn post(receiver: HWND, host: HWND, data: u32) -> bool {
    unsafe {
        PostMessageW(
            Some(receiver),
            WM_FORWARD_KEY,
            WPARAM(host.0 as usize),
            LPARAM(data as isize),
        )
    }
    .is_ok()
}

const LOCAL_TASK_VIEW: u32 = 1 << 16;
const TASK_VIEW_INPUT: usize = 0x5954_5456;

// Replay precisely the local Task View shortcut. Both keys are released in
// the same SendInput call. The helper ignores these four tagged events.
fn show_task_view() {
    let events = [
        (VK_LWIN, false),
        (VK_TAB, false),
        (VK_TAB, true),
        (VK_LWIN, true),
    ]
    .map(|(vk, up)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: (if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                }) | (if vk == VK_LWIN {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    Default::default()
                }),
                dwExtraInfo: TASK_VIEW_INPUT,
                ..Default::default()
            },
        },
    });
    unsafe {
        SendInput(&events, size_of::<INPUT>() as i32);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum WinEvent {
    Pass,
    Consume,
    Remote(u32),
    RemotePair(u32, u32),
    TaskView,
}

impl HeldKeys {
    fn deferred_windows_key(
        &mut self,
        vk: VIRTUAL_KEY,
        scan: u32,
        up: bool,
        bare_tab: bool,
    ) -> WinEvent {
        use WinEvent::*;
        if self.local_tab && vk == VK_TAB {
            if up {
                self.local_tab = false;
            }
            return Consume;
        }
        if let Some((key, original)) = self.companion
            && key == vk
        {
            if up {
                self.companion = None;
            }
            return Remote(original | if up { KEY_UP } else { 0 });
        }
        if self.win_spent == Some(vk) {
            if up {
                self.win_spent = None;
            }
            return Consume;
        }
        if let Some((pending, win_scan)) = self.pending_win {
            if vk == pending {
                if up {
                    self.pending_win = None;
                    return Remote(win_scan | START | KEY_UP);
                }
                return Consume;
            }
            if up {
                return Pass;
            }
            self.pending_win = None;
            if vk == VK_TAB && bare_tab {
                self.local_tab = true;
                self.win_spent = Some(pending);
                return TaskView;
            }
            self.win_sent = Some(win_scan);
            self.companion = Some((vk, scan));
            return RemotePair(win_scan, scan);
        }
        if matches!(vk, VK_LWIN | VK_RWIN) {
            if up {
                if self.win_sent == Some(scan) {
                    self.win_sent = None;
                    return Remote(scan | KEY_UP);
                }
            } else if self.win_sent.is_none() {
                self.pending_win = Some((vk, scan));
            }
            return Consume;
        }
        Pass
    }

    fn release_on_blur(self) {
        if self.host.is_invalid() || !owned_by(self.host, PARENT.load(Ordering::Relaxed)) {
            return;
        }
        let receiver = HWND(unsafe { GetPropW(self.host, PROPERTY) }.0);
        // A destroyed or re-used host no longer owns these key releases.
        if receiver != self.receiver
            || receiver.is_invalid()
            || unsafe { GetPropW(self.host, REGISTRATION) }.0 as usize != self.generation
        {
            return;
        }
        for scan in [
            self.companion.map(|(_, scan)| scan),
            self.win_sent,
            self.tab_sent.filter(|&sent| sent).map(|_| 0x0f),
            self.escape_sent.filter(|&sent| sent).map(|_| 0x01),
        ]
        .into_iter()
        .flatten()
        {
            post(receiver, self.host, scan | KEY_UP);
        }
        if self.mods_sent != 0 {
            post(receiver, self.host, MODS_UP | self.mods_sent);
        }
    }
}

fn focused_state(focus: Option<(HWND, HWND)>) -> HeldKeys {
    let (host, receiver) = focus.unwrap_or_default();
    let generation = if host.is_invalid() {
        0
    } else {
        unsafe { GetPropW(host, REGISTRATION) }.0 as usize
    };
    let old = HELD.get();
    if old.host == host && old.receiver == receiver && old.generation == generation {
        return old;
    }
    old.release_on_blur();
    let current = HeldKeys {
        host,
        receiver,
        generation,
        ..Default::default()
    };
    HELD.set(current);
    current
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let focus = target();
        let mut state = focused_state(focus);
        let Some((host, receiver)) = focus else {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        };
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = VIRTUAL_KEY(key.vkCode as u16);
        let alt = key.flags.0 & LLKHF_ALTDOWN.0 != 0;
        let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
        let up = key.flags.0 & LLKHF_UP.0 != 0;
        let win = matches!(vk, VK_LWIN | VK_RWIN);
        if key.dwExtraInfo == TASK_VIEW_INPUT && key.flags.0 & LLKHF_INJECTED.0 != 0 {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        let shift = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
        let mask = unsafe { GetPropW(host, SHORTCUT_MASK) }.0 as usize as u32;
        let scan = key_data(key.scanCode, key.flags.0 & LLKHF_EXTENDED.0 != 0, false);
        if mask & LOCAL_TASK_VIEW != 0 {
            let action = state.deferred_windows_key(vk, scan, up, !alt && !ctrl && !shift);
            if action != WinEvent::Pass {
                HELD.set(state);
                match action {
                    WinEvent::Remote(data) => {
                        post(receiver, host, data);
                    }
                    WinEvent::RemotePair(first, second) => {
                        post(receiver, host, first);
                        post(receiver, host, second);
                    }
                    WinEvent::TaskView => show_task_view(),
                    WinEvent::Consume | WinEvent::Pass => {}
                }
                return LRESULT(1);
            }
        }
        let start = state.start_menu(vk, up);
        // The held modifiers reach the session through the normal input path,
        // which did not keep them in order with SendKeys: Ctrl+Shift+Esc and
        // Alt+Tab did nothing (28 October 2026). So they are sent along with
        // the key, and released again when the physical key is released.
        let released = modifier(vk) & state.mods_sent;
        if up && released != 0 {
            state.mods_sent &= !released;
            post(receiver, host, MODS_UP | released);
        }
        let mut routed = state;
        let remote = shortcut(vk, alt, ctrl, shift).is_some_and(|s| mask & s.bit() != 0);
        if routed.route(vk, up, remote) {
            let extended = key.flags.0 & LLKHF_EXTENDED.0 != 0;
            let mut data = key_data(key.scanCode, extended, up);
            if start {
                data |= START;
            }
            if !up && !win {
                let mods = held(alt);
                data |= mods;
            }
            if post(receiver, host, data) {
                routed.mods_sent |= data & (MOD_CTRL | MOD_SHIFT | MOD_ALT);
                if win {
                    routed.win_sent = (!up).then_some(scan);
                }
                HELD.set(routed);
                return LRESULT(1);
            }
            if up {
                state = routed;
            }
            state.win_alone = None;
        } else {
            state = routed;
        }
        HELD.set(state);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_desktops_cancels_the_start_menu_and_modifier_state() {
        let first = HWND(std::ptr::without_provenance_mut(1));
        let second = HWND(std::ptr::without_provenance_mut(2));
        let mut state = HeldKeys::default().for_host(first);
        state.mods_sent = MOD_ALT;
        assert!(!state.start_menu(VK_LWIN, false));
        assert!(state.for_host(first).start_menu(VK_LWIN, true));
        let mut switched = state.for_host(second);
        assert!(!switched.start_menu(VK_LWIN, true));
        assert_eq!(switched.mods_sent, 0);
    }

    #[test]
    fn only_a_matching_standalone_windows_key_opens_start() {
        let mut state = HeldKeys::default();
        assert!(!state.start_menu(VK_RWIN, false));
        assert!(!state.start_menu(VIRTUAL_KEY(b'R' as u16), false));
        assert!(!state.start_menu(VK_RWIN, true));
        assert!(!state.start_menu(VK_LWIN, false));
        assert!(!state.start_menu(VK_RWIN, true));
        assert!(!state.start_menu(VK_RWIN, false));
        assert!(state.start_menu(VK_RWIN, true));
        assert!(!state.start_menu(VK_RWIN, true));
    }
    #[test]
    fn only_system_combinations_are_taken() {
        use RdpShortcut::*;
        assert_eq!(shortcut(VK_RWIN, false, false, false), Some(Windows));
        assert_eq!(shortcut(VK_TAB, true, false, false), Some(AltTab));
        assert_eq!(shortcut(VK_ESCAPE, true, false, false), Some(AltEsc));
        assert_eq!(shortcut(VK_ESCAPE, false, true, true), Some(CtrlShiftEsc));
        assert_eq!(shortcut(VK_ESCAPE, false, true, false), Some(CtrlEsc));
        assert_eq!(shortcut(VK_TAB, false, false, false), None);
        assert_eq!(
            shortcut(VIRTUAL_KEY(b'R' as u16), false, false, false),
            None
        );
    }

    #[test]
    fn shortcut_repeats_and_releases_follow_the_first_press() {
        for vk in [VK_TAB, VK_ESCAPE] {
            for remote in [false, true] {
                let mut keys = HeldKeys::default();
                assert_eq!(keys.route(vk, false, remote), remote);
                assert_eq!(keys.route(vk, false, !remote), remote);
                assert_eq!(keys.route(vk, true, !remote), remote);
                assert!(!keys.route(vk, true, true));
            }
        }
    }

    #[test]
    fn pending_tab_and_escape_releases_are_independent_and_stay_with_the_host() {
        let mut keys = HeldKeys::default();
        assert!(keys.route(VK_TAB, false, true));
        assert!(keys.route(VK_ESCAPE, false, true));
        let other = HWND(std::ptr::without_provenance_mut(2));
        assert!(!keys.for_host(other).route(VK_TAB, true, true));
        assert!(keys.route(VK_ESCAPE, true, false));
        assert!(keys.route(VK_TAB, true, false));
    }
    #[test]
    fn local_task_view_never_sends_win_or_tab_to_the_session() {
        use WinEvent::*;
        let mut s = HeldKeys::default();
        for (vk, scan, up, action) in [
            (VK_LWIN, 0x15b, false, Consume),
            (VK_TAB, 0xf, false, TaskView),
            (VK_TAB, 0xf, false, Consume),
            (VK_LWIN, 0x15b, true, Consume),
            (VK_TAB, 0xf, true, Consume),
            (VK_RWIN, 0x15c, false, Consume),
            (VK_RWIN, 0x15c, true, Remote(0x15c | KEY_UP | START)),
        ] {
            assert_eq!(s.deferred_windows_key(vk, scan, up, true), action);
        }
    }

    #[test]
    fn remote_run_pairs_both_keydowns_and_releases_in_either_order() {
        use WinEvent::*;
        let r = VIRTUAL_KEY(b'R' as u16);
        for win_first in [false, true] {
            let mut s = HeldKeys::default();
            assert_eq!(s.deferred_windows_key(VK_LWIN, 0x15b, false, true), Consume);
            assert_eq!(
                s.deferred_windows_key(r, 0x13, false, true),
                RemotePair(0x15b, 0x13)
            );
            assert_eq!(s.deferred_windows_key(r, 0x13, false, true), Remote(0x13));
            let mut keys = [(r, 0x13), (VK_LWIN, 0x15b)];
            if win_first {
                keys.reverse();
            }
            for (vk, scan) in keys {
                assert_eq!(
                    s.deferred_windows_key(vk, scan, true, true),
                    Remote(scan | KEY_UP)
                );
            }
        }
    }

    #[test]
    fn forwarded_keys_carry_scan_code_and_flags() {
        // Left Windows key: scan 0x5B, extended.
        assert_eq!(key_data(0x5B, true, false), 0x15B);
        assert_eq!(key_data(0x5B, true, true), 0x1_015B);
        // Tab.
        assert_eq!(key_data(0x0F, false, false), 0x0F);
    }
    #[test]
    fn modifier_keys_map_to_their_bits() {
        assert_eq!(modifier(VK_LCONTROL), MOD_CTRL);
        assert_eq!(modifier(VK_RSHIFT), MOD_SHIFT);
        assert_eq!(modifier(VK_LMENU), MOD_ALT);
        assert_eq!(modifier(VK_TAB), 0);
        // Flags stay clear of scan code and extended bit.
        assert_eq!(
            (MOD_CTRL | MOD_SHIFT | MOD_ALT | MODS_UP | START | KEY_UP) & 0xFFFF,
            0
        );
    }
}
