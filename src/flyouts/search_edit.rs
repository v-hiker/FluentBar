use std::cell::Cell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GdiFlush, GetDC,
    GetTextMetricsW, InvalidateRect, MapWindowPoints, RedrawWindow, ReleaseDC, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT, OPAQUE, PAINTSTRUCT, RDW_ALLCHILDREN,
    RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, TEXTMETRICW,
};
use windows::Win32::UI::Controls::{
    SetWindowTheme, EM_GETMARGINS, EM_GETSEL, EM_REPLACESEL, EM_SETCUEBANNER, EM_SETMARGINS,
    EM_SETSEL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateCaret, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow, GetCaretPos,
    GetClientRect, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetCaretPos,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowCaret, ShowWindow, EC_LEFTMARGIN,
    EC_RIGHTMARGIN, EN_CHANGE, ES_AUTOHSCROLL, GWLP_USERDATA, HDWP, IDC_IBEAM,
    SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_ACTIVATE, WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WNDCLASSW, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::i18n::Lang;
use crate::native::to_wide;
use crate::render::{HitRect, Rgba};

use super::{
    cursor_is_outside, popup_user_data, PopupEvent, WM_APP_SEARCH_FOCUS_CHANGED, WM_MOUSELEAVE_MSG,
};

const SUBCLASS_ID: usize = 1;
const SEARCH_FONT_SIZE: f32 = 14.0;
const SEARCH_HOST_CLASS: PCWSTR = w!("BattenSearchEditHost");
const DWMWA_COLOR_NONE: u32 = 0xfffffffe;

// The EDIT's input context is available through the system IMM library.
#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(hwnd: HWND) -> *mut std::ffi::c_void;
    fn ImmNotifyIME(context: *mut std::ffi::c_void, action: u32, index: u32, value: u32) -> i32;
    fn ImmReleaseContext(hwnd: HWND, context: *mut std::ffi::c_void) -> i32;
}

const NI_COMPOSITIONSTR: u32 = 0x0015;
const CPS_CANCEL: u32 = 0x0004;

pub(super) struct DeferredHostPlacement {
    pub host: HWND,
    pub rect: RECT,
    pub flags: SET_WINDOW_POS_FLAGS,
    pub needs_update: bool,
}

pub(super) struct SearchEdit {
    parent: HWND,
    host: Cell<HWND>,
    hwnd: HWND,
    font: Cell<HFONT>,
    font_key: Cell<Option<(i32, Lang)>>,
    line_height: Cell<i32>,
    margin: Cell<u16>,
    applied_margin: Cell<Option<u16>>,
    requested_colors: Cell<Option<(COLORREF, COLORREF)>>,
    colors: Cell<(COLORREF, COLORREF)>,
    brush: Cell<HBRUSH>,
    dark_theme: Cell<bool>,
    bounds: Cell<Option<HitRect>>,
    placed: Cell<Option<RECT>>,
    rendered_focus: Cell<bool>,
    cue: Cell<Option<&'static str>>,
    scale: Cell<f32>,
    setting_text: Cell<bool>,
    composing: Cell<bool>,
    tracking_mouse: Cell<bool>,
}

pub(super) fn search_caret_width_px(scale: f32) -> i32 {
    (2.2 * scale.max(1.0)).round().clamp(2.0, 6.0) as i32
}

impl SearchEdit {
    pub fn new(parent: HWND, instance: HINSTANCE) -> windows::core::Result<Box<Self>> {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(search_host_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_IBEAM).unwrap_or_default(),
                lpszClassName: SEARCH_HOST_CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            let host = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                SEARCH_HOST_CLASS,
                PCWSTR::null(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1,
                1,
                parent,
                None,
                instance,
                None,
            )?;
            let _ = DwmSetWindowAttribute(
                host,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&DWMWCP_DONOTROUND).cast(),
                size_of_val(&DWMWCP_DONOTROUND) as u32,
            );
            let _ = DwmSetWindowAttribute(
                host,
                DWMWA_BORDER_COLOR,
                (&DWMWA_COLOR_NONE as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let no_trans = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                host,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                std::ptr::from_ref(&no_trans).cast(),
                size_of_val(&no_trans) as u32,
            );
            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                1,
                1,
                host,
                None,
                instance,
                None,
            ) {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    let _ = DestroyWindow(host);
                    return Err(error);
                }
            };
            let edit = Box::new(Self {
                parent,
                host: Cell::new(host),
                hwnd,
                font: Cell::new(HFONT::default()),
                font_key: Cell::new(None),
                line_height: Cell::new(0),
                margin: Cell::new(0),
                applied_margin: Cell::new(None),
                requested_colors: Cell::new(None),
                colors: Cell::new((COLORREF(0), COLORREF(0xffffff))),
                brush: Cell::new(CreateSolidBrush(COLORREF(0xffffff))),
                dark_theme: Cell::new(false),
                bounds: Cell::new(None),
                placed: Cell::new(None),
                rendered_focus: Cell::new(false),
                cue: Cell::new(None),
                scale: Cell::new(1.0),
                setting_text: Cell::new(false),
                composing: Cell::new(false),
                tracking_mouse: Cell::new(false),
            });
            if !SetWindowSubclass(hwnd, Some(edit_proc), SUBCLASS_ID, parent.0 as usize).as_bool() {
                return Err(windows::core::Error::from_win32());
            }
            SetWindowLongPtrW(host, GWLP_USERDATA, parent.0 as isize);
            Ok(edit)
        }
    }

    pub fn host_hwnd(&self) -> HWND {
        self.host.get()
    }

    pub fn owns_hwnd(&self, hwnd: HWND) -> bool {
        !hwnd.0.is_null() && (hwnd == self.host_hwnd() || hwnd == self.hwnd)
    }

    pub fn is_composing(&self) -> bool {
        self.composing.get()
    }

    pub fn has_focus(&self) -> bool {
        unsafe { GetFocus() == self.hwnd }
    }

    pub(super) fn set_rendered_focus(&self, focused: bool) {
        self.rendered_focus.set(focused);
    }

    pub(super) fn focus_needs_redraw(&self) -> bool {
        self.bounds.get().is_some()
            && unsafe { IsWindowVisible(self.parent).as_bool() }
            && self.rendered_focus.get() != self.has_focus()
    }

    pub(super) fn apply_thick_caret(&self, scale: f32) {
        if !self.has_focus() {
            return;
        }
        unsafe {
            let mut pos = POINT::default();
            let has_pos = GetCaretPos(&mut pos).is_ok();
            let width = search_caret_width_px(scale);
            let height = self
                .line_height
                .get()
                .max((SEARCH_FONT_SIZE * scale.max(1.0)).round() as i32)
                .max(12);
            if CreateCaret(self.hwnd, None, width, height).is_ok() {
                if has_pos {
                    let _ = SetCaretPos(pos.x, pos.y);
                }
                let _ = ShowCaret(self.hwnd);
            }
        }
    }

    pub(super) fn flush_paint(&self) {
        let host = self.host_hwnd();
        if host.0.is_null() {
            return;
        }
        unsafe {
            if IsWindowVisible(host).as_bool() {
                let _ = RedrawWindow(
                    host,
                    None,
                    None,
                    RDW_ERASE | RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
                );
                let _ = GdiFlush();
            }
        }
    }

    pub fn focus(&self) {
        unsafe {
            if self.placed.get().is_some()
                && !self.has_focus()
                && IsWindowVisible(self.parent).as_bool()
                && IsWindowVisible(self.hwnd).as_bool()
            {
                let _ = SetFocus(self.hwnd);
                self.apply_thick_caret(self.scale.get());
            }
        }
    }

    pub(super) fn set_text_and_focus(&self, text: &str) -> bool {
        if self.placed.get().is_none() || !unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            return false;
        }
        let wide = to_wide(text);
        self.setting_text.set(true);
        let updated = unsafe { SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr())) }.is_ok();
        if updated {
            let end = wide.len() - 1;
            unsafe { SendMessageW(self.hwnd, EM_SETSEL, WPARAM(end), LPARAM(end as isize)) };
        }
        self.setting_text.set(false);
        if updated {
            self.focus();
        }
        updated
    }

    pub fn clear(&self) {
        self.setting_text.set(true);
        self.composing.set(false);
        unsafe {
            let context = ImmGetContext(self.hwnd);
            if !context.is_null() {
                let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
                let _ = ImmReleaseContext(self.hwnd, context);
            }
            let _ = SetWindowTextW(self.hwnd, w!(""));
        }
        self.setting_text.set(false);
    }

    pub fn changed(&self) -> Option<PopupEvent> {
        if self.setting_text.get() || self.composing.get() {
            return None;
        }
        Some(PopupEvent::SearchChanged(String::from_utf16_lossy(
            &self.text(),
        )))
    }

    fn text(&self) -> Vec<u16> {
        let len = unsafe { GetWindowTextLengthW(self.hwnd) }.max(0) as usize;
        let mut value = vec![0; len + 1];
        let copied = unsafe { GetWindowTextW(self.hwnd, &mut value) }.max(0) as usize;
        value.truncate(copied);
        value
    }

    pub fn colors(&self, dc: HDC) -> LRESULT {
        let (foreground, background) = self.colors.get();
        unsafe {
            SetTextColor(dc, foreground);
            SetBkColor(dc, background);
            SetBkMode(dc, OPAQUE);
        }
        LRESULT(self.brush.get().0 as isize)
    }

    pub fn configure(
        &self,
        bounds: Option<HitRect>,
        scale: f32,
        language: Lang,
        foreground: Rgba,
        background: Rgba,
        cue: &'static str,
    ) {
        self.bounds.set(bounds);
        self.scale.set(scale.max(1.0));
        self.margin.set((3.0 * scale).round() as u16);
        let font_key = ((SEARCH_FONT_SIZE * scale).round().max(1.0) as i32, language);
        if self.font_key.get() != Some(font_key) {
            self.set_font(font_key);
        }
        if self.cue.get() != Some(cue) {
            self.cue.set(Some(cue));
            let cue = to_wide(cue);
            unsafe {
                SendMessageW(
                    self.hwnd,
                    EM_SETCUEBANNER,
                    WPARAM(1),
                    LPARAM(cue.as_ptr() as isize),
                )
            };
        }
        let requested_colors = (colorref(foreground), colorref(background));
        if self.requested_colors.get() == Some(requested_colors) {
            return;
        }
        let colors = (
            legible_text_color(foreground, background),
            requested_colors.1,
        );
        if self.colors.get() != colors {
            if self.colors.get().1 != colors.1 {
                let brush = unsafe { CreateSolidBrush(colors.1) };
                if brush.0.is_null() {
                    return;
                }
                let old = self.brush.replace(brush);
                let _ = unsafe { DeleteObject(old) };
            }
            self.colors.set(colors);
            unsafe {
                let _ = InvalidateRect(self.host.get(), None, false);
                let _ = InvalidateRect(self.hwnd, None, true);
            }
        }
        let dark = luminance(background) < 0.18;
        if self.dark_theme.replace(dark) != dark {
            let theme = if dark {
                w!("DarkMode_CFD")
            } else {
                PCWSTR::null()
            };
            let _ = unsafe { SetWindowTheme(self.hwnd, theme, PCWSTR::null()) };
            self.applied_margin.set(None);
        }
        self.requested_colors.set(Some(requested_colors));
    }

    fn set_font(&self, key: (i32, Lang)) {
        unsafe {
            let family = match key.1 {
                Lang::ZhCn => w!("Microsoft YaHei UI"),
                Lang::EnUs => w!("Segoe UI"),
            };
            let font = CreateFontW(-key.0, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, family);
            if font.0.is_null() {
                return;
            }
            self.font_key.set(Some(key));
            let dc = GetDC(self.hwnd);
            let mut metrics = TEXTMETRICW::default();
            if !dc.0.is_null() {
                let old = SelectObject(dc, font);
                let _ = GetTextMetricsW(dc, &mut metrics);
                SelectObject(dc, old);
                ReleaseDC(self.hwnd, dc);
            }
            self.line_height.set(metrics.tmHeight.max(key.0));
            SendMessageW(self.hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            self.applied_margin.set(None);
            self.apply_thick_caret(self.scale.get());
            let old = self.font.replace(font);
            if !old.0.is_null() {
                let _ = DeleteObject(old);
            }
        }
    }

    pub fn place(&self, parent: HWND, scale: f32) {
        let mut owner = RECT::default();
        if unsafe { !IsWindowVisible(parent).as_bool() || GetWindowRect(parent, &mut owner).is_err() }
        {
            self.hide();
            return;
        }
        let Some(placement) = self.prepare_host_placement(owner, scale) else {
            return;
        };
        let rect = placement.rect;
        if placement.needs_update
            && unsafe {
                SetWindowPos(
                    placement.host,
                    None,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    placement.flags,
                )
            }
            .is_ok()
        {
            self.commit_host_placed(rect);
        }
    }

    pub(super) fn prepare_host_placement(
        &self,
        owner: RECT,
        scale: f32,
    ) -> Option<DeferredHostPlacement> {
        let Some(bounds) = self.bounds.get() else {
            self.hide();
            return None;
        };
        let host = self.host_hwnd();
        if host.0.is_null() {
            self.hide();
            return None;
        }
        let left = owner.left + (bounds.x * scale).round() as i32;
        let right = owner.left + ((bounds.x + bounds.w) * scale).round() as i32;
        let width = (right - left).max(1);
        let center = owner.top + ((bounds.y + bounds.h * 0.5) * scale).round() as i32;
        let height =
            (self.line_height.get() + 2).min(((bounds.h * scale).round() as i32 - 4).max(1));
        let top = center - height / 2;
        let rect = RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        self.scale.set(scale.max(1.0));
        let previous = self.placed.get();
        let was_visible = unsafe { IsWindowVisible(host).as_bool() };
        let size_changed = previous
            .is_none_or(|old| width != old.right - old.left || height != old.bottom - old.top);
        let child_flags = SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOOWNERZORDER | SWP_NOZORDER;
        unsafe {
            if size_changed {
                if SetWindowPos(self.hwnd, None, 0, 0, width, height, child_flags).is_err() {
                    self.hide();
                    return None;
                }
                self.applied_margin.set(None);
            }
            let margin = self.margin.get();
            if self.applied_margin.get() != Some(margin) {
                let packed = (u32::from(margin) | (u32::from(margin) << 16)) as isize;
                SendMessageW(
                    self.hwnd,
                    EM_SETMARGINS,
                    WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize),
                    LPARAM(packed),
                );
                let applied = SendMessageW(self.hwnd, EM_GETMARGINS, WPARAM(0), LPARAM(0));
                self.applied_margin.set((applied.0 == packed).then_some(margin));
            }
        }
        let mut host_flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER;
        if !size_changed && was_visible {
            host_flags |= SWP_NOSIZE;
        } else {
            host_flags |= SWP_NOCOPYBITS;
        }
        if !was_visible {
            host_flags |= SWP_SHOWWINDOW;
        }
        Some(DeferredHostPlacement {
            host,
            rect,
            flags: host_flags,
            needs_update: previous != Some(rect) || !was_visible,
        })
    }

    pub(super) fn defer_place(
        &self,
        hdwp: HDWP,
        placement: &DeferredHostPlacement,
    ) -> windows::core::Result<HDWP> {
        let rect = placement.rect;
        unsafe {
            DeferWindowPos(
                hdwp,
                placement.host,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                placement.flags,
            )
        }
    }

    pub(super) fn commit_host_placed(&self, rect: RECT) {
        self.placed.set(Some(rect));
    }

    pub fn hide(&self) {
        self.placed.set(None);
        self.composing.set(false);
        self.tracking_mouse.set(false);
        let host = self.host.get();
        unsafe {
            if IsWindowVisible(host).as_bool() {
                if self.has_focus() && IsWindowVisible(self.parent).as_bool() {
                    let _ = SetFocus(self.parent);
                }
                let _ = ShowWindow(host, SW_HIDE);
            }
        }
    }

    unsafe fn delete_previous_word(&self) {
        let (mut start, mut end) = (0u32, 0u32);
        SendMessageW(
            self.hwnd,
            EM_GETSEL,
            WPARAM(std::ptr::from_mut(&mut start) as usize),
            LPARAM(std::ptr::from_mut(&mut end) as isize),
        );
        if start == end {
            let text = self.text();
            let caret = (start as usize).min(text.len());
            let prefix = String::from_utf16_lossy(&text[..caret]);
            let mut chars = prefix.chars().rev().peekable();
            let mut boundary = caret;
            while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
                boundary -= chars.next().unwrap().len_utf16();
            }
            let word_char = |ch: char| ch.is_alphanumeric() || ch == '_';
            if let Some(&first) = chars.peek() {
                for ch in
                    chars.take_while(|&ch| !ch.is_whitespace() && word_char(ch) == word_char(first))
                {
                    boundary -= ch.len_utf16();
                }
            }
            start = boundary as u32;
            if start == end {
                return;
            }
            SendMessageW(
                self.hwnd,
                EM_SETSEL,
                WPARAM(start as usize),
                LPARAM(end as isize),
            );
        }
        SendMessageW(
            self.hwnd,
            EM_REPLACESEL,
            WPARAM(1),
            LPARAM(w!("").as_ptr() as isize),
        );
    }
}

impl Drop for SearchEdit {
    fn drop(&mut self) {
        unsafe {
            let host = self.host.get();
            if !host.0.is_null() {
                SetWindowLongPtrW(host, GWLP_USERDATA, 0);
                let _ = RemoveWindowSubclass(self.hwnd, Some(edit_proc), SUBCLASS_ID);
                let _ = DestroyWindow(host);
            }
            let _ = DeleteObject(self.font.get());
            let _ = DeleteObject(self.brush.get());
        }
    }
}

fn colorref(color: Rgba) -> COLORREF {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    COLORREF(channel(color.r) | (channel(color.g) << 8) | (channel(color.b) << 16))
}

fn luminance(color: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn legible_text_color(preferred: Rgba, background: Rgba) -> COLORREF {
    let background = luminance(background) + 0.05;
    let preferred_luminance = luminance(preferred) + 0.05;
    let contrast = background.max(preferred_luminance) / background.min(preferred_luminance);
    if contrast >= 4.5 {
        return colorref(preferred);
    }
    if background / 0.05 >= 1.05 / background {
        COLORREF(0)
    } else {
        COLORREF(0xffffff)
    }
}

unsafe fn unmodified_ctrl_down() -> bool {
    GetKeyState(VK_CONTROL.0 as i32) < 0
        && GetKeyState(VK_MENU.0 as i32) >= 0
        && GetKeyState(VK_SHIFT.0 as i32) >= 0
}

unsafe extern "system" fn search_host_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let parent = HWND(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut _);
    if parent.0.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let Some(data) = popup_user_data(parent).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let Some(edit) = data.search_edit.as_deref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let (tag, notify) = (data.tag, data.cb);
    match msg {
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            edit.host.set(HWND::default());
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_ERASEBKGND => {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                FillRect(HDC(wp.0 as *mut _), &rc, edit.brush.get());
            }
            LRESULT(1)
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.0.is_null() {
                FillRect(dc, &paint.rcPaint, edit.brush.get());
            }
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT if HWND(lp.0 as *mut _) == edit.hwnd => edit.colors(HDC(wp.0 as *mut _)),
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE && HWND(lp.0 as *mut _) == edit.hwnd => {
            if IsWindowVisible(parent).as_bool() {
                if let Some(event) = edit.changed() {
                    notify(tag, event);
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE if (wp.0 & 0xffff) as u32 == WA_INACTIVE => {
            let other = HWND(lp.0 as *mut _);
            if other != parent
                && !edit.owns_hwnd(other)
                && edit.placed.get().is_some()
                && IsWindowVisible(parent).as_bool()
            {
                notify(tag, PopupEvent::Deactivate);
            }
            LRESULT(0)
        }
        WM_SETFOCUS => {
            edit.focus();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    reference: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(edit_proc), id);
        return DefSubclassProc(hwnd, msg, wp, lp);
    }
    let parent = HWND(reference as *mut _);
    let Some(data) = popup_user_data(parent).as_ref() else {
        return DefSubclassProc(hwnd, msg, wp, lp);
    };
    let Some(edit) = data.search_edit.as_deref() else {
        return DefSubclassProc(hwnd, msg, wp, lp);
    };
    let (tag, notify, scale) = (data.tag, data.cb, data.scale.max(1.0));
    match msg {
        WM_IME_STARTCOMPOSITION if !edit.setting_text.get() => {
            edit.composing.set(true);
            notify(tag, PopupEvent::SearchActivated);
        }
        WM_LBUTTONDOWN => notify(tag, PopupEvent::SearchActivated),
        WM_SETFOCUS | WM_KILLFOCUS | WM_IME_ENDCOMPOSITION => {
            let composition_ended = msg != WM_SETFOCUS && edit.composing.replace(false);
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if matches!(msg, WM_SETFOCUS | WM_IME_ENDCOMPOSITION) {
                edit.apply_thick_caret(scale);
            }
            if IsWindowVisible(parent).as_bool() {
                if msg != WM_IME_ENDCOMPOSITION {
                    // Query the final focus after Win32 completes the transition.
                    let _ = PostMessageW(parent, WM_APP_SEARCH_FOCUS_CHANGED, WPARAM(0), LPARAM(0));
                }
                if composition_ended {
                    let event = popup_user_data(parent)
                        .as_ref()
                        .and_then(|data| data.search_edit.as_deref())
                        .and_then(SearchEdit::changed);
                    if let Some(event) = event {
                        notify(tag, event);
                    }
                }
            }
            return result;
        }
        WM_KEYDOWN if !edit.is_composing() => {
            let key = wp.0 as u16;
            if (key == u16::from(b'A') || key == VK_BACK.0) && unmodified_ctrl_down() {
                if key == VK_BACK.0 {
                    edit.delete_previous_word();
                } else {
                    SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
                }
                return LRESULT(0);
            }
            let plain_arrow =
                (key == VK_UP.0 || key == VK_DOWN.0) && GetKeyState(VK_SHIFT.0 as i32) >= 0;
            if key == VK_RETURN.0 || key == VK_ESCAPE.0 || plain_arrow {
                notify(tag, PopupEvent::KeyDown(key));
                return LRESULT(0);
            }
        }
        WM_CHAR
            if !edit.is_composing()
                && (matches!(wp.0, 9 | 10 | 13 | 27)
                    || (matches!(wp.0, 1 | 0x7f) && unmodified_ctrl_down())) =>
        {
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            notify(tag, PopupEvent::Wheel((wp.0 >> 16) as i16));
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if !edit.tracking_mouse.get() {
                let tracking = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                })
                .is_ok();
                edit.tracking_mouse.set(tracking);
            }
            let mut point = POINT {
                x: lp.0 as i16 as i32,
                y: (lp.0 >> 16) as i16 as i32,
            };
            MapWindowPoints(hwnd, parent, std::slice::from_mut(&mut point));
            notify(
                tag,
                PopupEvent::Move(point.x as f32 / scale, point.y as f32 / scale),
            );
        }
        WM_MOUSELEAVE_MSG => {
            edit.tracking_mouse.set(false);
            if cursor_is_outside(parent) {
                notify(tag, PopupEvent::Leave);
            }
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

#[cfg(test)]
#[path = "search_edit_tests.rs"]
pub(super) mod windows_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text_uses_the_actual_background_for_contrast() {
        let light = Rgba::new(246, 248, 250, 1.0);
        let dark = Rgba::new(32, 38, 48, 1.0);
        let midgray = Rgba::new(119, 119, 119, 1.0);
        assert_eq!(legible_text_color(dark, light), colorref(dark));
        assert_eq!(legible_text_color(light, dark), colorref(light));
        assert_eq!(legible_text_color(light, light), COLORREF(0));
        assert_eq!(legible_text_color(dark, dark), COLORREF(0xffffff));
        assert_eq!(legible_text_color(midgray, midgray), COLORREF(0));
    }

    #[test]
    fn search_caret_width_scales_crisply_with_dpi() {
        assert_eq!(search_caret_width_px(1.0), 2);
        assert_eq!(search_caret_width_px(1.25), 3);
        assert_eq!(search_caret_width_px(1.5), 3);
        assert_eq!(search_caret_width_px(2.0), 4);
    }
}
