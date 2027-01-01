//! A modal Win32 resource owned by the requesting YuuTerm window.
//! Only the native edit control and the authentication code see the secret.
use super::{Prompted, Secret};
use std::{cell::Cell, ptr::null};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, SIZE, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{
                BP_CHECKBOX, BP_RADIOBUTTON, CDDS_POSTPAINT, CDDS_PREPAINT, CDIS_FOCUS, CDIS_HOT,
                CDIS_SELECTED, CDRF_DODEFAULT, CDRF_NOTIFYPOSTPAINT, CDRF_SKIPDEFAULT,
                CloseThemeData, DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETMARGINS, GetThemePartSize,
                NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR, OpenThemeData, SetWindowTheme, TS_TRUE,
            },
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
use zeroize::Zeroizing;

const USER: i32 = 104;
const SUDO: i32 = 105;
const SU: i32 = 106;
const PASSWORD: i32 = 108;
const USER_FRAME: i32 = 112;
const PASSWORD_FRAME: i32 = 113;
mod theme;
use theme::Palette;
pub(crate) use theme::apply_theme;

const REMEMBER: i32 = 110;
const NOTICE: i32 = 111;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Login,
    Password,
    ApiKey,
    Passphrase,
    Key,
    Admin(bool),
}

pub(crate) struct Dialog<'a> {
    pub caption: &'a str,
    pub message: &'a str,
    pub username: &'a str,
    pub kind: Kind,
    pub remember: bool,
    pub notice: &'a str,
}

struct Context<'a> {
    palette: Palette,
    dialog: &'a Dialog<'a>,
    answer: Cell<Option<Prompted>>,
    heading: Cell<HFONT>,
    backdrop: Cell<HWND>,
}

impl Dialog<'_> {
    pub fn show(
        &self,
        parent: windows::Win32::Foundation::HWND,
    ) -> Result<Option<Prompted>, String> {
        let context = Context {
            palette: theme::current(),
            dialog: self,
            answer: Cell::new(None),
            heading: Cell::default(),
            backdrop: Cell::default(),
        };
        // DialogBoxParamW runs synchronously. Each modal window has its own context.
        let result = unsafe {
            DialogBoxParamW(
                GetModuleHandleW(null()),
                301usize as _,
                parent.0,
                Some(dispatch),
                std::ptr::from_ref(&context) as isize,
            )
        };
        let error = std::io::Error::last_os_error();
        unsafe {
            if !context.heading.get().is_null() {
                DeleteObject(context.heading.get());
            }
            if !context.backdrop.get().is_null() {
                DestroyWindow(context.backdrop.get());
            }
        }
        match result as i32 {
            IDOK | IDCANCEL => Ok(context.answer.take()),
            _ => Err(format!("Cannot open YuuTerm sign-in: {error}")),
        }
    }
}

fn label(hwnd: HWND, id: i32, text: &str) {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        SetDlgItemTextW(hwnd, id, wide.as_ptr());
    }
}

fn field(hwnd: HWND, id: i32) -> Result<String, String> {
    let mut buf = Zeroizing::new([0u16; 2562]);
    let n = unsafe { GetDlgItemTextW(hwnd, id, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16(&buf[..n as usize]).map_err(|_| "Invalid credential text".into())
}

fn checked(hwnd: HWND, id: i32) -> bool {
    unsafe { SendDlgItemMessageW(hwnd, id, BM_GETCHECK, 0, 0) == 1 }
}

fn submit(hwnd: HWND, dialog: &Dialog<'_>) -> Result<Prompted, String> {
    let username = if matches!(dialog.kind, Kind::Login) {
        let name = field(hwnd, USER)?;
        if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
            unsafe {
                SetFocus(GetDlgItem(hwnd, USER));
            }
            return Err("Enter a valid user name.".into());
        }
        name
    } else {
        String::new()
    };
    let value = Zeroizing::new(field(hwnd, PASSWORD)?);
    if value.is_empty() {
        unsafe {
            SetFocus(GetDlgItem(hwnd, PASSWORD));
        }
        return Err("Enter a password or passphrase.".into());
    }
    Ok(Prompted {
        username,
        secret: Secret::new(value.as_bytes().to_vec())?,
        save: dialog.remember && checked(hwnd, REMEMBER),
        root: matches!(dialog.kind, Kind::Admin(_)) && checked(hwnd, SU),
    })
}

fn layout(hwnd: HWND, d: &Dialog<'_>, notice: bool) {
    unsafe {
        let place = |id, x, y, width, height| {
            let mut r = RECT {
                left: x,
                top: y,
                right: width,
                bottom: height,
            };
            MapDialogRect(hwnd, &mut r);
            SetWindowPos(
                GetDlgItem(hwnd, id),
                std::ptr::null_mut(),
                r.left,
                r.top,
                r.right,
                r.bottom,
                SWP_NOZORDER,
            );
        };
        let admin = matches!(d.kind, Kind::Admin(_));
        let account = matches!(d.kind, Kind::Login);
        let dc = GetDC(hwnd);
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
        let previous = SelectObject(dc, font as _);
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut metrics);
        let mut units = RECT {
            right: 228,
            bottom: 22,
            ..Default::default()
        };
        MapDialogRect(hwnd, &mut units);
        let key = matches!(d.kind, Kind::Key);
        let mut bounds = RECT {
            right: units.right,
            ..Default::default()
        };
        let detail = if key { d.caption } else { d.message };
        let text: Vec<_> = detail.encode_utf16().collect();
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as _,
            &mut bounds,
            DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK,
        );
        let lines = (bounds.bottom / metrics.tmHeight.max(1)).clamp(1, 4);
        SelectObject(dc, previous);
        ReleaseDC(hwnd, dc);
        place(IDCANCEL, 222, 6, 22, 18);
        place(101, 12, 9, 207, 15);
        place(102, 12, 26, 228, 11 * lines);
        let mut y = 41 + 11 * (lines - 1);
        // Single-line Win32 edits align to the top. Center the actual font
        // line in a separate frame so the caret and masked text align too.
        let field = |id, frame, x, y, width| {
            place(frame, x, y, width, 22);
            let mut r = RECT {
                left: x + 7,
                top: y,
                right: width - 14,
                ..Default::default()
            };
            MapDialogRect(hwnd, &mut r);
            SetWindowPos(
                GetDlgItem(hwnd, id),
                std::ptr::null_mut(),
                r.left,
                r.top + (units.bottom - metrics.tmHeight) / 2,
                r.right,
                metrics.tmHeight,
                SWP_NOZORDER,
            );
        };
        if admin {
            place(SUDO, 12, y, 115, 15);
            place(SU, 130, y, 110, 15);
            y += 20;
        } else if account {
            place(103, 12, y + 6, 55, 12);
            field(USER, USER_FRAME, 69, y, 171);
            y += 27;
        }
        ShowWindow(
            GetDlgItem(hwnd, NOTICE),
            if notice { SW_SHOWNA } else { SW_HIDE },
        );
        if notice {
            place(NOTICE, 12, y, 228, 12);
            y += 15;
        }
        let inset = if account { 57 } else { 0 };
        place(107, 12, y + 6, 55, 12);
        field(PASSWORD, PASSWORD_FRAME, 12 + inset, y, 228 - inset);
        place(IDOK, 187, y + 29, 53, 18);
        place(REMEMBER, 12, y + 31, 168, 14);

        let owner = GetWindow(hwnd, GW_OWNER);
        let mut client = RECT::default();
        GetClientRect(owner, &mut client);
        let mut origin = windows_sys::Win32::Foundation::POINT::default();
        ClientToScreen(owner, &mut origin);
        let mut size = RECT {
            top: 36,
            right: 252,
            bottom: y + 57,
            ..Default::default()
        };
        MapDialogRect(hwnd, &mut size);
        let mut x = origin.x + (client.right - size.right) / 2;
        let mut y = origin.y + size.top;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) != 0
        {
            let work = monitor.rcWork;
            x = x.min(work.right - size.right).max(work.left);
            y = y.min(work.bottom - size.bottom).max(work.top);
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            size.right,
            size.bottom,
            SWP_NOZORDER,
        );
    }
}

fn init(hwnd: HWND, context: &Context<'_>) {
    let d = context.dialog;
    let account = matches!(d.kind, Kind::Login);
    let admin = matches!(d.kind, Kind::Admin(_));
    let key = matches!(d.kind, Kind::Key);
    let (heading, detail) = if key {
        (d.message, d.caption)
    } else {
        (d.caption, d.message)
    };
    label(hwnd, 101, heading);
    label(
        hwnd,
        102,
        &detail.replace("\r\n", "\n").replace('\n', "\r\n"),
    );
    label(hwnd, NOTICE, d.notice);
    label(hwnd, USER, d.username);
    if matches!(d.kind, Kind::ApiKey) {
        label(hwnd, 107, "API &key");
        label(hwnd, IDOK, "Save");
    } else if matches!(d.kind, Kind::Passphrase) {
        label(hwnd, 107, "&Passphrase");
        label(hwnd, IDOK, "Continue");
    } else if matches!(d.kind, Kind::Key) {
        label(hwnd, 107, "&Passphrase");
        label(hwnd, IDOK, "Unlock");
    }
    unsafe {
        SetWindowTextW(hwnd, w!("YuuTerm"));
        let dark = 1i32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            std::ptr::from_ref(&dark).cast(),
            4,
        );
        for id in [
            103, USER, 107, SUDO, SU, USER_FRAME, REMEMBER, IDOK, IDCANCEL, PASSWORD,
        ] {
            let item = GetDlgItem(hwnd, id);
            SetWindowTheme(item, w!("DarkMode_Explorer"), null());
            let visible = match id {
                103 | USER | USER_FRAME | 107 => account,
                SUDO | SU => admin,
                REMEMBER => d.remember,
                _ => true,
            };
            if !visible {
                ShowWindow(item, SW_HIDE);
            }
        }
        let title = GetDlgItem(hwnd, 101);
        let mut font = LOGFONTW::default();
        if GetObjectW(
            SendMessageW(hwnd, WM_GETFONT, 0, 0) as _,
            size_of::<LOGFONTW>() as _,
            std::ptr::from_mut(&mut font).cast(),
        ) != 0
        {
            font.lfWeight = 600;
            font.lfHeight = font.lfHeight * 5 / 4;
            let heading = CreateFontIndirectW(&font);
            if !heading.is_null() {
                context.heading.set(heading);
                SendMessageW(title, WM_SETFONT, heading as _, 0);
            }
        }
        layout(hwnd, d, !d.notice.is_empty());
        // Keep the non-activating backdrop between the dialog and its owner.
        // Layered child windows require a Windows 8 compatibility manifest.
        let owner = GetWindow(hwnd, GW_OWNER);
        let mut area = RECT::default();
        if GetClientRect(owner, &mut area) != 0 {
            let mut origin = windows_sys::Win32::Foundation::POINT::default();
            ClientToScreen(owner, &mut origin);
            const SS_BLACKRECT: u32 = 4;
            let shade = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                null(),
                WS_POPUP | WS_DISABLED | SS_BLACKRECT,
                origin.x,
                origin.y,
                area.right,
                area.bottom,
                owner,
                std::ptr::null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if !shade.is_null() {
                context.backdrop.set(shade);
                if SetLayeredWindowAttributes(shade, 0, 135, LWA_ALPHA) != 0 {
                    SetWindowPos(
                        shade,
                        hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
        if !account && !key {
            let cue = match d.kind {
                Kind::Passphrase => w!("Passphrase"),
                Kind::ApiKey => w!("API key"),
                _ => w!("Password"),
            };
            SendDlgItemMessageW(
                hwnd,
                PASSWORD,
                windows_sys::Win32::UI::Controls::EM_SETCUEBANNER,
                1,
                cue as isize,
            );
        }
        let method = if matches!(d.kind, Kind::Admin(true)) {
            SU
        } else {
            SUDO
        };
        SendDlgItemMessageW(hwnd, method, BM_SETCHECK, 1, 0);
        for id in [USER, PASSWORD] {
            SendDlgItemMessageW(hwnd, id, EM_SETLIMITTEXT, 2561, 0);
            SendDlgItemMessageW(hwnd, id, EM_SETMARGINS, 3, 0);
        }
        let focus = if account && d.username.is_empty() {
            USER
        } else {
            PASSWORD
        };
        SetFocus(GetDlgItem(hwnd, focus));
    }
}

fn paint_action(draw: &NMCUSTOMDRAW, colors: Palette) {
    let primary = draw.hdr.idFrom as i32 == IDOK;
    let active = draw.uItemState & (CDIS_HOT | CDIS_SELECTED) != 0;
    let bg = if primary {
        colors.primary
    } else {
        colors.chrome
    };
    unsafe {
        let dc = draw.hdc;
        let saved = SaveDC(dc);
        let r = draw.rc;
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(NULL_PEN));
        SetDCBrushColor(dc, colors.chrome);
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, if active { colors.primary_line } else { bg });
        SelectObject(dc, GetStockObject(DC_PEN));
        SetDCPenColor(
            dc,
            if primary {
                colors.primary_line
            } else {
                colors.chrome
            },
        );
        RoundRect(dc, r.left, r.top, r.right, r.bottom, 6, 6);
        if primary {
            let item = draw.hdr.hwndFrom;
            SelectObject(dc, SendMessageW(item, WM_GETFONT, 0, 0) as _);
            SetTextColor(dc, colors.text);
            SetBkMode(dc, TRANSPARENT as _);
            let mut text = [0u16; 64];
            let n = GetWindowTextW(item, text.as_mut_ptr(), text.len() as i32);
            let mut label = r;
            DrawTextW(
                dc,
                text.as_ptr(),
                n,
                &mut label,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
        } else {
            let mid = r.bottom / 2;
            let size = (r.bottom / 8).max(2);
            SetDCPenColor(dc, colors.muted);
            let x = r.right / 2;
            MoveToEx(dc, x - size, mid - size, std::ptr::null_mut());
            LineTo(dc, x + size + 1, mid + size + 1);
            MoveToEx(dc, x - size, mid + size, std::ptr::null_mut());
            LineTo(dc, x + size + 1, mid - size - 1);
        }
        if draw.uItemState & CDIS_FOCUS != 0 {
            DrawFocusRect(dc, &r);
        }
        RestoreDC(dc, saved);
    }
}

fn paint_choice_label(hwnd: HWND, draw: &NMCUSTOMDRAW, colors: Palette) {
    let mut text = [0u16; 64];
    unsafe {
        let item = draw.hdr.hwndFrom;
        let n = GetWindowTextW(item, text.as_mut_ptr(), text.len() as i32);
        // The themed glyph and the dialog font can scale independently. Erase
        // the entire native caption, preserving only the actual glyph.
        let theme = OpenThemeData(item, w!("Button"));
        if theme == 0 {
            return;
        }
        let part = if draw.hdr.idFrom as i32 == REMEMBER {
            BP_CHECKBOX
        } else {
            BP_RADIOBUTTON
        };
        let mut glyph = SIZE::default();
        let result = GetThemePartSize(theme, draw.hdc, part, 1, null(), TS_TRUE, &mut glyph);
        CloseThemeData(theme);
        if result < 0 || glyph.cx <= 0 {
            return;
        }
        let mut gap = RECT {
            left: 3,
            ..Default::default()
        };
        MapDialogRect(hwnd, &mut gap);
        let mut rect = draw.rc;
        rect.left += glyph.cx;
        SetDCBrushColor(draw.hdc, colors.chrome);
        FillRect(draw.hdc, &rect, GetStockObject(DC_BRUSH));
        rect.left += gap.left;
        let font = SendMessageW(item, WM_GETFONT, 0, 0);
        let previous = SelectObject(draw.hdc, font as _);
        SetTextColor(draw.hdc, colors.text);
        SetBkMode(draw.hdc, TRANSPARENT as _);
        DrawTextW(
            draw.hdc,
            text.as_ptr(),
            n,
            &mut rect,
            DT_SINGLELINE | DT_VCENTER,
        );
        if draw.uItemState & CDIS_FOCUS != 0 {
            DrawFocusRect(draw.hdc, &rect);
        }
        SelectObject(draw.hdc, previous);
    }
}

unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // All callbacks execute on the dialog thread. Never hold an exclusive
    // borrow across a Windows call, which can dispatch nested messages.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
            init(hwnd, &*(lp as *const Context));
            return 0;
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Context;
        if ptr.is_null() {
            return 0;
        }
        let context = &*ptr;
        let colors = context.palette;
        match msg {
            WM_ERASEBKGND => {
                let dc = wp as HDC;
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r);
                let brush = GetStockObject(DC_BRUSH);
                let old = SetDCBrushColor(dc, colors.chrome);
                FillRect(dc, &r, brush);
                SetDCBrushColor(dc, colors.control_line);
                FrameRect(dc, &r, brush);
                SetDCBrushColor(dc, old);
                1
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
                let dc = wp as HDC;
                let id = if msg == WM_CTLCOLORDLG {
                    0
                } else {
                    GetDlgCtrlID(lp as HWND)
                };
                let bg = if msg == WM_CTLCOLOREDIT {
                    colors.field
                } else {
                    colors.chrome
                };
                let fg = match id {
                    NOTICE => 0x0071beff,
                    102 => colors.muted,
                    _ => colors.text,
                };
                SetTextColor(dc, fg);
                SetBkColor(dc, bg);
                SetDCBrushColor(dc, bg);
                GetStockObject(DC_BRUSH) as isize
            }
            WM_DRAWITEM if lp != 0 && matches!(wp as i32, USER_FRAME | PASSWORD_FRAME) => {
                let draw = &*(lp as *const DRAWITEMSTRUCT);
                let dc = draw.hDC;
                let r = draw.rcItem;
                let saved = SaveDC(dc);
                let id = if wp as i32 == USER_FRAME {
                    USER
                } else {
                    PASSWORD
                };
                let focused = GetFocus() == GetDlgItem(hwnd, id);
                SelectObject(dc, GetStockObject(DC_BRUSH));
                SelectObject(dc, GetStockObject(DC_PEN));
                SetDCBrushColor(dc, colors.field);
                SetDCPenColor(
                    dc,
                    if focused {
                        colors.accent
                    } else {
                        colors.control_line
                    },
                );
                RoundRect(dc, r.left, r.top, r.right, r.bottom, 6, 6);
                RestoreDC(dc, saved);
                1
            }
            WM_NOTIFY if lp != 0 => {
                let header = &*(lp as *const NMHDR);
                if header.code != NM_CUSTOMDRAW
                    || !matches!(header.idFrom as i32, SUDO | SU | REMEMBER | IDOK | IDCANCEL)
                {
                    return 0;
                }
                let draw = &*(lp as *const NMCUSTOMDRAW);
                let reply = match draw.dwDrawStage {
                    CDDS_PREPAINT if matches!(header.idFrom as i32, IDOK | IDCANCEL) => {
                        paint_action(draw, colors);
                        CDRF_SKIPDEFAULT
                    }
                    CDDS_PREPAINT => CDRF_NOTIFYPOSTPAINT,
                    CDDS_POSTPAINT => {
                        paint_choice_label(hwnd, draw, colors);
                        CDRF_DODEFAULT
                    }
                    _ => CDRF_DODEFAULT,
                };
                SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as _, reply as isize);
                1
            }
            WM_COMMAND => {
                match (wp & 0xffff) as i32 {
                    IDOK => match submit(hwnd, context.dialog) {
                        Ok(answer) => {
                            context.answer.set(Some(answer));
                            EndDialog(hwnd, IDOK as isize);
                        }
                        Err(message) => {
                            layout(hwnd, context.dialog, true);
                            label(hwnd, NOTICE, &message)
                        }
                    },
                    IDCANCEL => {
                        EndDialog(hwnd, IDCANCEL as isize);
                    }
                    USER_FRAME | PASSWORD_FRAME => {
                        let id = if (wp & 0xffff) as i32 == USER_FRAME {
                            USER
                        } else {
                            PASSWORD
                        };
                        SetFocus(GetDlgItem(hwnd, id));
                    }
                    USER | PASSWORD => {
                        if matches!((wp >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) {
                            for frame in [USER_FRAME, PASSWORD_FRAME] {
                                InvalidateRect(GetDlgItem(hwnd, frame), null(), 0);
                            }
                        }
                        return 0;
                    }
                    SUDO | SU => {
                        label(hwnd, PASSWORD, "");
                        SetFocus(GetDlgItem(hwnd, PASSWORD));
                    }
                    _ => return 0,
                }
                1
            }
            WM_DESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                label(hwnd, PASSWORD, "");
                0
            }
            _ => 0,
        }
    }
}
