//! itefix.exe: the window. standard Windows controls (comctl32 v6), sharp on every DPI, the screens and
//! rules of src/app.rs. everything here runs on the window's thread; workers only post WM_WAKE.

use crate::app::{Action, App, Close, Progress};
use crate::flow::Flow;
use crate::hooks::{self, wide};
use crate::lang;
use crate::REPO;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_WAKE: u32 = WM_APP + 1;
const ID_PRIMARY: usize = 100;
const ID_TOGGLE: usize = 101;
const ID_COPY: usize = 102;
const ID_ISSUE: usize = 103;
const ID_WRITE: usize = 110;
const ID_CANCEL: usize = IDCANCEL as usize;
const TIMER_COPIED: usize = 1;
const EM_SETMARGINS: u32 = 0xD3;
const EC_MARGINS: usize = 3;
const SS_LEFT: u32 = 0;
const SS_NOPREFIX: u32 = 0x80;
const SS_EDITCONTROL: u32 = 0x2000;
const CF_UNICODETEXT: u32 = 13;

const LOG_BG: u32 = 0xf3f3f3;
const LINE: u32 = 0xe0e0e0;

struct Fonts {
    head: HFONT,
    body: HFONT,
    big: HFONT,
    mono: HFONT,
}

impl Fonts {
    unsafe fn new(dpi: u32, lang: usize) -> Fonts {
        let face = if lang::LANGS[lang] == "zh" { "Microsoft YaHei UI" } else { "Segoe UI" };
        Fonts {
            head: font(dpi, 14, FW_SEMIBOLD, face),
            body: font(dpi, 10, FW_NORMAL, face),
            big: font(dpi, 11, FW_NORMAL, face),
            mono: font(dpi, 9, FW_NORMAL, "Consolas"),
        }
    }

    unsafe fn free(&self) {
        for f in [self.head, self.body, self.big, self.mono] {
            DeleteObject(f);
        }
    }
}

unsafe fn font(dpi: u32, pt: i32, weight: u32, face: &str) -> HFONT {
    let f = wide(face);
    CreateFontW(
        -((pt * dpi as i32 + 36) / 72),
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH as u32) | (FF_DONTCARE as u32),
        f.as_ptr(),
    )
}

/// the Write / Cancel question
struct Dialog {
    hwnd: HWND,
    heading: HWND,
    text: HWND,
    write: HWND,
    cancel: HWND,
}

struct Ui {
    app: App,
    lang: usize,
    hwnd: HWND,
    dpi: u32,
    fonts: Fonts,
    heading: HWND,
    body: HWND,
    primary: HWND,
    bar: HWND,
    toggle: HWND,
    copy: HWND,
    issue: HWND,
    log: HWND,
    dialog: Option<Dialog>,
    action: Option<Action>,
    shown: Vec<String>,
    log_len: usize,
    marquee: Option<bool>,
    placed: bool,
    details_shown: Option<bool>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    // what painting needs, outside UI: paint messages also arrive while UI is borrowed
    static DOT: Cell<(RECT, u32)> = const { Cell::new((RECT { left: 0, top: 0, right: 0, bottom: 0 }, 0)) };
    static SEPARATOR: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
    static LOG: Cell<HWND> = const { Cell::new(null_mut()) };
    static LOG_BRUSH: Cell<HBRUSH> = const { Cell::new(null_mut()) };
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static DIALOG: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// the UI, unless a message arrived while it is already in use (then the default handling is enough)
fn with_ui<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn rgb(c: u32) -> COLORREF {
    ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

unsafe fn hinst() -> HINSTANCE {
    GetModuleHandleW(null())
}

unsafe fn child(parent: HWND, class: PCWSTR, style: u32, id: usize, font: HFONT) -> HWND {
    let h = CreateWindowExW(0, class, w!(""), WS_CHILD | WS_VISIBLE | style, 0, 0, 1, 1, parent, id as HMENU, hinst(), null());
    SendMessageW(h, WM_SETFONT, font as WPARAM, 0);
    h
}

unsafe fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    SetWindowTextW(h, w.as_ptr());
}

unsafe fn show(h: HWND, on: bool) {
    ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
}

unsafe fn place(h: HWND, x: i32, y: i32, cx: i32, cy: i32) {
    SetWindowPos(h, null_mut(), x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// height of text wrapped at width, in this font
unsafe fn text_height(h: HWND, font: HFONT, text: &str, width: i32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let dc = GetDC(h);
    let old = SelectObject(dc, font);
    let w = wide(text);
    let mut r = RECT { left: 0, top: 0, right: width, bottom: 0 };
    DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS | DT_EDITCONTROL);
    SelectObject(dc, old);
    ReleaseDC(h, dc);
    r.bottom
}

unsafe fn text_size(h: HWND, font: HFONT, text: &str) -> (i32, i32) {
    let dc = GetDC(h);
    let old = SelectObject(dc, font);
    let w: Vec<u16> = text.encode_utf16().collect();
    let mut s = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut s);
    SelectObject(dc, old);
    ReleaseDC(h, dc);
    (s.cx, s.cy)
}

unsafe fn window_text(h: HWND) -> String {
    let n = GetWindowTextLengthW(h);
    let mut buf = vec![0u16; n as usize + 1];
    GetWindowTextW(h, buf.as_mut_ptr(), n + 1);
    hooks::from_wide(&buf)
}

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const DIALOG_STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;

/// window size for a client size, at this DPI
unsafe fn outer(style: u32, ex: u32, dpi: u32, cx: i32, cy: i32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: cx, bottom: cy };
    AdjustWindowRectExForDpi(&mut r, style, 0, ex, dpi);
    (r.right - r.left, r.bottom - r.top)
}

/// the work area of the monitor the window is on
unsafe fn work_area(h: HWND) -> RECT {
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    mi.rcWork
}

impl Ui {
    fn s(&self, n: i32) -> i32 {
        n * self.dpi as i32 / 96
    }

    /// texts, button, progress, details from the App's screen
    unsafe fn refresh(&mut self) {
        let sc = self.app.screen();
        let toggle = self.app.toggle_label();
        let texts = vec![sc.heading.clone(), sc.body.clone(), sc.button.as_ref().map(|b| b.0.clone()).unwrap_or_default(), toggle];
        // only what changed: progress events come every sector
        let mut relayout = false;
        let mut to_end = false;
        if self.shown != texts {
            set_text(self.heading, &texts[0]);
            set_text(self.body, &texts[1]);
            set_text(self.primary, &texts[2]);
            set_text(self.toggle, &texts[3]);
            self.shown = texts;
            relayout = true;
        }
        if self.details_shown != Some(self.app.details_open) {
            self.details_shown = Some(self.app.details_open);
            show(self.log, self.app.details_open);
            relayout = true;
            to_end = true;
        }
        let (dot, color) = DOT.with(|d| d.get());
        if color != rgb(sc.color) {
            DOT.with(|d| d.set((dot, rgb(sc.color))));
            InvalidateRect(self.hwnd, &dot, 1);
        }
        self.action = sc.button.map(|b| b.1);
        show(self.primary, self.action.is_some());
        show(self.bar, self.action.is_none());
        match sc.progress {
            Some(Progress::Busy) => {
                if self.marquee != Some(true) {
                    let st = GetWindowLongPtrW(self.bar, GWL_STYLE);
                    SetWindowLongPtrW(self.bar, GWL_STYLE, st | PBS_MARQUEE as isize);
                    SendMessageW(self.bar, PBM_SETMARQUEE, 1, 30);
                    self.marquee = Some(true);
                }
            }
            Some(Progress::Percent(p)) => {
                if self.marquee != Some(false) {
                    SendMessageW(self.bar, PBM_SETMARQUEE, 0, 0);
                    let st = GetWindowLongPtrW(self.bar, GWL_STYLE);
                    SetWindowLongPtrW(self.bar, GWL_STYLE, st & !(PBS_MARQUEE as isize));
                    SendMessageW(self.bar, PBM_SETRANGE32, 0, 1000);
                    self.marquee = Some(false);
                }
                SendMessageW(self.bar, PBM_SETPOS, (p * 10.0) as usize, 0);
            }
            None => {}
        }
        if self.app.log.len() != self.log_len {
            self.log_len = self.app.log.len();
            set_text(self.log, &self.app.log.replace("\r\n", "\n").replace('\n', "\r\n"));
            let n = GetWindowTextLengthW(self.log).max(0) as usize;
            SendMessageW(self.log, EM_SETSEL, n, n as isize);
            to_end = true;
        }
        if relayout {
            self.layout();
        }
        // Details shows the newest lines (an error is the last one). only once the box is visible and has
        // its size: a hidden edit control does not scroll
        if to_end && self.app.details_open {
            SendMessageW(self.log, WM_VSCROLL, SB_BOTTOM as usize, 0);
        }
        if self.app.dialog.is_some() && self.dialog.is_none() {
            self.open_dialog();
        }
    }

    /// everything placed from the top, the window as tall as its content
    unsafe fn layout(&mut self) {
        let s = |n| self.s(n);
        let pad = s(22);
        let text_x = pad + s(18) + s(12);
        let wrap = s(500);
        let width = text_x + wrap + pad;
        let hh = text_height(self.hwnd, self.fonts.head, &self.shown[0], wrap);
        place(self.heading, text_x, pad, wrap, hh);
        let line = text_size(self.hwnd, self.fonts.head, "Xg").1;
        DOT.with(|d| {
            let top = pad + (line - s(18)) / 2;
            d.set((RECT { left: pad, top, right: pad + s(18), bottom: top + s(18) }, d.get().1))
        });
        let mut y = pad + hh;
        let bh = text_height(self.hwnd, self.fonts.body, &self.shown[1], wrap);
        if bh > 0 {
            y += s(8);
        }
        place(self.body, text_x, y, wrap, bh);
        y += bh + s(18);
        let row = s(34);
        let (tw, _) = text_size(self.hwnd, self.fonts.big, &self.shown[2]);
        place(self.primary, text_x, y, (tw + s(40)).max(s(150)), row);
        place(self.bar, text_x, y + (row - s(16)) / 2, s(300), s(16));
        y += row + s(22);
        SEPARATOR.with(|r| r.set(RECT { left: pad, top: y, right: width - pad, bottom: y + 1.max(s(1)) }));
        y += s(11);
        let small = s(30);
        let bw = |h: HWND, text: &str| text_size(h, self.fonts.body, text).0 + s(28);
        let toggle_w = bw(self.hwnd, &self.shown[3]);
        place(self.toggle, pad, y, toggle_w, small);
        let issue_text = window_text(self.issue);
        let copy_text = lang::t(self.lang, "btn_copy").to_string();
        let copied_text = lang::t(self.lang, "copied").to_string();
        let issue_w = bw(self.hwnd, &issue_text);
        let copy_w = bw(self.hwnd, &copy_text).max(bw(self.hwnd, &copied_text));
        place(self.issue, width - pad - issue_w, y, issue_w, small);
        place(self.copy, width - pad - issue_w - s(6) - copy_w, y, copy_w, small);
        y += small;
        if self.app.details_open {
            y += s(10);
            let lh = text_size(self.hwnd, self.fonts.mono, "Xg").1;
            let h = lh * 14 + s(12);
            place(self.log, pad, y, width - 2 * pad, h);
            y += h;
        }
        y += pad;
        let (ow, oh) = outer(STYLE, 0, self.dpi, width, y);
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(self.hwnd, &mut r);
        if !self.placed {
            // first time: in the middle of the screen, a bit above center
            let wa = work_area(self.hwnd);
            r.left = wa.left + ((wa.right - wa.left) - ow).max(0) / 2;
            r.top = wa.top + ((wa.bottom - wa.top) - oh - s(240)).max(0) / 3;
            self.placed = true;
        }
        SetWindowPos(self.hwnd, null_mut(), r.left, r.top, ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
        InvalidateRect(self.hwnd, null(), 1);
    }

    unsafe fn set_fonts(&mut self) {
        for (h, f) in [
            (self.heading, self.fonts.head),
            (self.body, self.fonts.body),
            (self.primary, self.fonts.big),
            (self.toggle, self.fonts.body),
            (self.copy, self.fonts.body),
            (self.issue, self.fonts.body),
            (self.log, self.fonts.mono),
        ] {
            SendMessageW(h, WM_SETFONT, f as WPARAM, 1);
        }
        let m = self.s(8) as isize;
        SendMessageW(self.log, EM_SETMARGINS, EC_MARGINS, m | (m << 16));
    }

    unsafe fn open_dialog(&mut self) {
        let Some((title, text)) = self.app.dialog_text() else { return };
        let t = wide(&title);
        let h = CreateWindowExW(WS_EX_DLGMODALFRAME, w!("itefix-dialog"), t.as_ptr(), DIALOG_STYLE, 0, 0, 1, 1, self.hwnd, null_mut(), hinst(), null());
        let d = Dialog {
            hwnd: h,
            heading: child(h, w!("STATIC"), SS_LEFT | SS_NOPREFIX | SS_EDITCONTROL, 0, self.fonts.head),
            text: child(h, w!("STATIC"), SS_LEFT | SS_NOPREFIX | SS_EDITCONTROL, 0, self.fonts.body),
            write: child(h, WC_BUTTON, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_WRITE, self.fonts.big),
            // Cancel has the focus: Enter alone never starts writing
            cancel: child(h, WC_BUTTON, BS_DEFPUSHBUTTON as u32 | WS_TABSTOP, ID_CANCEL, self.fonts.big),
        };
        set_text(d.heading, &title);
        set_text(d.text, &text);
        set_text(d.write, lang::t(self.lang, "btn_write"));
        set_text(d.cancel, lang::t(self.lang, "btn_cancel"));
        DIALOG.with(|x| x.set(h));
        self.dialog = Some(d);
        self.layout_dialog();
        EnableWindow(self.hwnd, 0);
        ShowWindow(h, SW_SHOW);
        SetFocus(self.dialog.as_ref().unwrap().cancel);
    }

    unsafe fn layout_dialog(&mut self) {
        let Some(d) = &self.dialog else { return };
        let s = |n| self.s(n);
        let pad = s(22);
        let wrap = s(440);
        let title = window_text(d.heading);
        let text = window_text(d.text);
        let hh = text_height(d.hwnd, self.fonts.head, &title, wrap);
        place(d.heading, pad, pad, wrap, hh);
        let mut y = pad + hh + s(10);
        let th = text_height(d.hwnd, self.fonts.body, &text, wrap);
        place(d.text, pad, y, wrap, th);
        y += th + s(18);
        let row = s(34);
        let bw = |h: HWND| text_size(d.hwnd, self.fonts.big, &window_text(h)).0 + s(40);
        let (ww, cw) = (bw(d.write).max(s(110)), bw(d.cancel).max(s(110)));
        let right = pad + wrap;
        place(d.cancel, right - cw, y, cw, row);
        place(d.write, right - cw - s(8) - ww, y, ww, row);
        y += row + pad;
        let (ow, oh) = outer(DIALOG_STYLE, WS_EX_DLGMODALFRAME, self.dpi, pad * 2 + wrap, y);
        let mut m: RECT = std::mem::zeroed();
        GetWindowRect(self.hwnd, &mut m);
        let x = (m.left + ((m.right - m.left) - ow) / 2).max(0);
        SetWindowPos(d.hwnd, null_mut(), x, (m.top + s(40)).max(0), ow, oh, SWP_NOZORDER | SWP_NOACTIVATE);
    }

    /// the answer to the Write question. gives back the dialog window to destroy (outside the borrow)
    unsafe fn answer(&mut self, ok: bool) -> HWND {
        self.app.answer(ok);
        EnableWindow(self.hwnd, 1);
        let h = self.dialog.take().map(|d| d.hwnd).unwrap_or(null_mut());
        DIALOG.with(|x| x.set(null_mut()));
        h
    }

    unsafe fn copy_log(&mut self) {
        let text: Vec<u16> = self.app.log.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain(Some(0)).collect();
        if OpenClipboard(self.hwnd) == 0 {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if !mem.is_null() {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), p, text.len());
                GlobalUnlock(mem);
                if SetClipboardData(CF_UNICODETEXT, mem as HANDLE).is_null() {
                    GlobalFree(mem);
                }
            }
        }
        CloseClipboard();
        set_text(self.copy, lang::t(self.lang, "copied"));
        SetTimer(self.hwnd, TIMER_COPIED, 1500, None);
    }
}

/// the filled in issue in the browser, and the folder with the zip of the backup, the zip selected
unsafe fn open_issue(h: HWND, report: (String, Option<String>)) {
    let (url, zip) = report;
    let url = wide(&url);
    ShellExecuteW(h, w!("open"), url.as_ptr(), null(), null(), SW_SHOWNORMAL);
    if let Some(z) = zip {
        let args = wide(&format!("/select,\"{z}\""));
        ShellExecuteW(h, w!("open"), w!("explorer.exe"), args.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

/// the status dot, drawn 4x and scaled down so its edge is smooth
unsafe fn paint_dot(dc: HDC, r: RECT, color: COLORREF) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let k = 4;
    let mdc = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w * k, h * k);
    let old_bmp = SelectObject(mdc, bmp);
    let full = RECT { left: 0, top: 0, right: w * k, bottom: h * k };
    FillRect(mdc, &full, GetSysColorBrush(COLOR_WINDOW));
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, color);
    let ob = SelectObject(mdc, brush);
    let op = SelectObject(mdc, pen);
    Ellipse(mdc, 0, 0, w * k, h * k);
    SelectObject(mdc, ob);
    SelectObject(mdc, op);
    SetStretchBltMode(dc, HALFTONE);
    StretchBlt(dc, r.left, r.top, w, h, mdc, 0, 0, w * k, h * k, SRCCOPY);
    SelectObject(mdc, old_bmp);
    DeleteObject(brush);
    DeleteObject(pen);
    DeleteObject(bmp);
    DeleteDC(mdc);
}

/// High Contrast on: only system colors, the grey of the log would hide its text
unsafe fn high_contrast() -> bool {
    #[repr(C)]
    struct HighContrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    let mut hc = HighContrast { size: std::mem::size_of::<HighContrast>() as u32, flags: 0, scheme: null_mut() };
    SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.size, (&mut hc as *mut HighContrast).cast(), 0) != 0 && hc.flags & 1 != 0
}

unsafe fn ctl_color(wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let dc = wparam as HDC;
    SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT));
    if lparam as HWND == LOG.with(|l| l.get()) && !high_contrast() {
        SetBkColor(dc, rgb(LOG_BG));
        return LOG_BRUSH.with(|b| b.get()) as LRESULT;
    }
    SetBkColor(dc, GetSysColor(COLOR_WINDOW));
    SetBkMode(dc, TRANSPARENT as i32);
    GetSysColorBrush(COLOR_WINDOW) as LRESULT
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => return ctl_color(wparam, lparam),
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let sep = SEPARATOR.with(|s| s.get());
            let line = CreateSolidBrush(rgb(LINE));
            FillRect(dc, &sep, line);
            DeleteObject(line);
            let (r, c) = DOT.with(|d| d.get());
            paint_dot(dc, r, c);
            EndPaint(h, &ps);
            return 0;
        }
        WM_WAKE => {
            with_ui(|ui| {
                if ui.app.pump() {
                    ui.refresh();
                }
            });
            return 0;
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let r = with_ui(|ui| match id {
                ID_PRIMARY => match ui.action {
                    Some(Action::Fix) => {
                        ui.app.fix();
                        ui.refresh();
                        None
                    }
                    Some(Action::Check) => {
                        ui.app.check();
                        ui.refresh();
                        None
                    }
                    a => a,
                },
                ID_TOGGLE => {
                    ui.app.toggle_details();
                    ui.refresh();
                    None
                }
                ID_COPY => {
                    ui.copy_log();
                    None
                }
                ID_ISSUE => Some(Action::Issue),
                _ => None,
            });
            match r.flatten() {
                Some(Action::Close) => {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                Some(Action::Issue) => {
                    if let Some(report) = with_ui(|ui| ui.app.report()) {
                        open_issue(h, report);
                    }
                }
                _ => {}
            }
            return 0;
        }
        WM_TIMER if wparam == TIMER_COPIED => {
            KillTimer(h, TIMER_COPIED);
            with_ui(|ui| set_text(ui.copy, lang::t(ui.lang, "btn_copy")));
            return 0;
        }
        WM_CLOSE => {
            let r = with_ui(|ui| {
                let c = ui.app.on_close();
                let title = ui.app.title();
                let dlg = if matches!(c, Close::Close) { ui.dialog.take().map(|d| d.hwnd) } else { None };
                (c, title, dlg)
            });
            match r {
                Some((Close::Refuse(text), title, _)) => {
                    let (t, x) = (wide(&title), wide(&text));
                    MessageBoxW(h, x.as_ptr(), t.as_ptr(), MB_OK | MB_ICONWARNING);
                }
                Some((Close::Close, _, dlg)) => {
                    if let Some(d) = dlg {
                        EnableWindow(h, 1);
                        DIALOG.with(|x| x.set(null_mut()));
                        DestroyWindow(d);
                    }
                    DestroyWindow(h);
                }
                None => {}
            }
            return 0;
        }
        WM_DPICHANGED => {
            let suggested = *(lparam as *const RECT);
            with_ui(|ui| {
                ui.dpi = (wparam & 0xFFFF) as u32;
                let old = std::mem::replace(&mut ui.fonts, Fonts::new(ui.dpi, ui.lang));
                ui.set_fonts();
                if let Some(d) = &ui.dialog {
                    for (c, f) in [(d.heading, ui.fonts.head), (d.text, ui.fonts.body), (d.write, ui.fonts.big), (d.cancel, ui.fonts.big)] {
                        SendMessageW(c, WM_SETFONT, f as WPARAM, 1);
                    }
                }
                old.free();
                SetWindowPos(h, null_mut(), suggested.left, suggested.top, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE);
                ui.layout();
                ui.layout_dialog();
                InvalidateRect(h, null(), 1);
            });
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wparam, lparam)
}

unsafe extern "system" fn dialog_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let answer = |ok: bool| {
        if let Some(d) = with_ui(|ui| ui.answer(ok)) {
            if !d.is_null() {
                DestroyWindow(d);
            }
            let main = MAIN.with(|m| m.get());
            SetForegroundWindow(main);
            with_ui(|ui| ui.refresh());
        }
    };
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => return ctl_color(wparam, lparam),
        WM_COMMAND => {
            match wparam & 0xFFFF {
                ID_WRITE => answer(true),
                ID_CANCEL => answer(false),
                _ => {}
            }
            return 0;
        }
        WM_CLOSE => {
            answer(false); // closing the question is Cancel
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wparam, lparam)
}

unsafe fn register(name: PCWSTR, proc_: WNDPROC) {
    let icon = |size: i32| LoadImageW(hinst(), 1 as PCWSTR, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as HICON;
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: proc_,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst(),
        hIcon: icon(GetSystemMetrics(SM_CXICON)),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: GetSysColorBrush(COLOR_WINDOW),
        lpszMenuName: null(),
        lpszClassName: name,
        hIconSm: icon(GetSystemMetrics(SM_CXSMICON)),
    };
    RegisterClassExW(&wc);
}

/// the window, until it is closed. note: a line for Details (for example why command line arguments
/// do nothing here)
pub fn run(note: Option<String>, demo: bool) -> i32 {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES };
        InitCommonControlsEx(&icc);
        register(w!("itefix"), Some(main_proc));
        register(w!("itefix-dialog"), Some(dialog_proc));
        LOG_BRUSH.with(|b| b.set(CreateSolidBrush(rgb(LOG_BG))));

        let lang = lang::detect_lang();
        let factory: crate::app::Factory = if demo {
            hooks::set(hooks::Hooks { home: Some(std::env::temp_dir().to_string_lossy().into_owned()), ..hooks::get() });
            Box::new(crate::selftest::demo_flow)
        } else {
            Box::new(|| Flow::new(None, None, Arc::new(|u: &str| hooks::fetch(u)), true))
        };
        let mut app = App::new(factory, lang);
        if let Some(n) = note {
            app.note(&n);
        }
        let title = wide(&app.title());
        let hwnd = CreateWindowExW(0, w!("itefix"), title.as_ptr(), STYLE, CW_USEDEFAULT, CW_USEDEFAULT, 600, 400, null_mut(), null_mut(), hinst(), null());
        if hwnd.is_null() {
            panic!("CreateWindowExW failed (error {})", GetLastError());
        }
        MAIN.with(|m| m.set(hwnd));
        let wake = hwnd as isize;
        app.waker = Arc::new(move || {
            PostMessageW(wake as HWND, WM_WAKE, 0, 0);
        });
        let dpi = GetDpiForWindow(hwnd).max(96);
        let fonts = Fonts::new(dpi, lang);
        let mut ui = Ui {
            lang,
            hwnd,
            dpi,
            heading: child(hwnd, w!("STATIC"), SS_LEFT | SS_NOPREFIX | SS_EDITCONTROL, 0, fonts.head),
            body: child(hwnd, w!("STATIC"), SS_LEFT | SS_NOPREFIX | SS_EDITCONTROL, 0, fonts.body),
            primary: child(hwnd, WC_BUTTON, BS_DEFPUSHBUTTON as u32 | WS_TABSTOP, ID_PRIMARY, fonts.big),
            bar: child(hwnd, PROGRESS_CLASSW, 0, 0, fonts.body),
            toggle: child(hwnd, WC_BUTTON, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_TOGGLE, fonts.body),
            copy: child(hwnd, WC_BUTTON, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_COPY, fonts.body),
            issue: child(hwnd, WC_BUTTON, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_ISSUE, fonts.body),
            log: child(hwnd, w!("EDIT"), (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_TABSTOP, 0, fonts.mono),
            fonts,
            app,
            dialog: None,
            action: None,
            shown: vec![String::new(); 4],
            log_len: usize::MAX,
            marquee: None,
            placed: false,
            details_shown: None,
        };
        LOG.with(|l| l.set(ui.log));
        set_text(ui.copy, lang::t(lang, "btn_copy"));
        set_text(ui.issue, lang::t(lang, "btn_issue"));
        ui.set_fonts();
        ui.app.start();
        ui.refresh();
        UI.with(|u| *u.borrow_mut() = Some(ui));
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let dlg = DIALOG.with(|d| d.get());
            if !dlg.is_null() && IsDialogMessageW(dlg, &msg) != 0 {
                continue;
            }
            if IsDialogMessageW(hwnd, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(ui) = UI.with(|u| u.borrow_mut().take()) {
            ui.fonts.free();
        }
        0
    }
}

/// itefix.exe has no console: if even the window can't start, say it in a message box
pub fn run_or_message(args: &[String]) -> i32 {
    let demo = args.iter().any(|a| a == "--demo");
    let note = (!args.is_empty() && !demo).then(|| {
        format!("itefix.exe opens the repair window. For command line use (status, dump, info and others), use itefix-cli.exe from https://github.com/{REPO}/releases")
    });
    match std::panic::catch_unwind(|| run(note, demo)) {
        Ok(c) => c,
        Err(p) => {
            let text = wide(&format!(
                "itefix could not open its window. Please report the problem at https://github.com/{REPO}/issues and include this text:\n\n{}",
                crate::out::panic_text(p)
            ));
            unsafe { MessageBoxW(null_mut(), text.as_ptr(), w!("itefix"), MB_OK | MB_ICONERROR) };
            1
        }
    }
}
