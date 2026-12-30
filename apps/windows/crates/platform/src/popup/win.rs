//! The GPUI thread owns both the HWND and all GDI objects. The window
//! accepts clicks on its controls without taking foreground focus.
use super::{AppLayout, PopupAction, PopupBody, PopupContent, images::AppIcons};
use std::cell::Cell;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_ESCAPE,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

struct Frame {
    content: PopupContent,
    dark: bool,
    dpi: i32,
    icons: Option<Rc<AppIcons>>,
    width: i32,
    height: i32,
    pressed: Cell<Option<PopupAction>>,
    hover: Cell<Option<usize>>,
    action: Cell<Option<PopupAction>>,
    escape: Cell<bool>,
}

fn escape_down() -> bool {
    // The panel is non-activating. Only observe Escape while it is visible.
    unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 }
}

// A resize or list refresh invalidates any unfinished click. Do not leave
// capture attached to a discarded frame, or release another window's capture.
fn end_capture(hwnd: HWND) {
    unsafe {
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}

fn frame_for(hwnd: HWND) -> Option<Rc<Frame>> {
    FRAMES.with_borrow(|frames| frames.get(&(hwnd.0 as usize)).cloned())
}

pub(super) fn hovered(dc: HDC) -> Option<usize> {
    frame_for(unsafe { WindowFromDC(dc) })?.hover.get()
}

// Clone the frame handle before drawing so synchronous messages during
// painting cannot re-enter a RefCell borrow or see a dangling pointer.
thread_local! {
    static FRAMES: RefCell<BTreeMap<usize, Rc<Frame>>> = const { RefCell::new(BTreeMap::new()) };
}

const WM_MOUSELEAVE: u32 = 0x02A3;

unsafe extern "system" fn messages(hwnd: HWND, id: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match id {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Cards accept clicks without activating the overlay or passing the
        // click through to the foreground app underneath it.
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_CLOSE => {
            if let Some(frame) = frame_for(hwnd) {
                frame.action.set(Some(PopupAction::Close));
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if let Some(frame) = frame_for(hwnd) {
                frame.pressed.set(None);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => {
            let Some(frame) = frame_for(hwnd) else {
                return LRESULT(0);
            };
            let x = l.0 as i16 as i32;
            let y = (l.0 >> 16) as i16 as i32;
            let hit = frame
                .content
                .body
                .hit(frame.width, frame.height, frame.dpi, x, y);
            match id {
                WM_LBUTTONDOWN => {
                    if matches!(hit, Some(PopupAction::App(_))) {
                        frame.action.set(Some(PopupAction::AppPress));
                    }
                    let capture = hit.is_some();
                    frame.pressed.set(hit);
                    if capture {
                        unsafe {
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(start) = frame.pressed.take() {
                        end_capture(hwnd);
                        if hit == Some(start) {
                            frame.action.set(hit);
                        }
                    }
                }
                _ => {
                    if id == WM_MOUSEMOVE && matches!(frame.content.body, PopupBody::Apps { .. }) {
                        let cursor = if hit.is_some() { IDC_HAND } else { IDC_ARROW };
                        unsafe {
                            if let Ok(cursor) = LoadCursorW(None, cursor) {
                                let _ = SetCursor(Some(cursor));
                            }
                        }
                    }
                    let hover = match hit {
                        Some(PopupAction::Phrase(i)) if id == WM_MOUSEMOVE => Some(i),
                        _ => None,
                    };
                    if frame.hover.replace(hover) != hover {
                        unsafe {
                            if hover.is_some() {
                                let mut track = TRACKMOUSEEVENT {
                                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    ..Default::default()
                                };
                                let _ = TrackMouseEvent(&mut track);
                            }
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let frame = FRAMES.with_borrow(|frames| frames.get(&(hwnd.0 as usize)).cloned());
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rect = RECT::default();
                if let Some(frame) = frame
                    && GetClientRect(hwnd, &mut rect).is_ok()
                    && rect.right > 0
                    && rect.bottom > 0
                {
                    super::draw::paint(
                        hdc,
                        rect,
                        &frame.content,
                        frame.dark,
                        frame.dpi,
                        frame.icons.as_deref(),
                    );
                }
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            FRAMES.with_borrow_mut(|frames| frames.remove(&(hwnd.0 as usize)));
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, id, w, l) }
}

fn create() -> Option<HWND> {
    unsafe {
        let class = w!("Tokenzz.RcHarness.Overlay");
        let module = GetModuleHandleW(None).ok()?;
        RegisterClassW(&WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(messages),
            lpszClassName: class,
            hInstance: module.into(),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 249, LWA_ALPHA);
        Some(hwnd)
    }
}

fn work_area() -> Option<(RECT, i32)> {
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        Some((info.rcWork, (x as i32).clamp(96, 768)))
    }
}

#[derive(Default)]
pub struct Popup {
    hwnd: Option<HWND>,
    dark: bool,
}

impl Popup {
    pub fn set_dark(&mut self, dark: bool) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        if let Some(hwnd) = self.hwnd
            && let Some(frame) =
                FRAMES.with_borrow(|frames| frames.get(&(hwnd.0 as usize)).cloned())
        {
            self.show(&frame.content);
        }
    }

    pub fn show(&mut self, content: &PopupContent) {
        if self.hwnd.is_none() {
            self.hwnd = create();
        }
        let Some(hwnd) = self.hwnd else { return };
        // Live key highlights should neither recenter the overview on a new
        // foreground screen nor interrupt a click in progress on Close.
        if matches!(content.body, PopupBody::Shortcuts { .. })
            && FRAMES.with_borrow_mut(|frames| {
                let Some(frame) = frames.get_mut(&(hwnd.0 as usize)).and_then(Rc::get_mut) else {
                    return false;
                };
                if !matches!(frame.content.body, PopupBody::Shortcuts { .. }) {
                    return false;
                }
                frame.content.clone_from(content);
                frame.dark = self.dark;
                true
            })
        {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            return;
        }
        let Some((work, dpi)) = work_area() else {
            return;
        };
        let (width, height) =
            content
                .body
                .size(work.right - work.left, work.bottom - work.top, dpi);
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.top + (work.bottom - work.top - height) / 2;
        let icons = if let PopupBody::Apps { apps, selected } = &content.body {
            let previous = FRAMES.with_borrow(|frames| {
                frames
                    .get(&(hwnd.0 as usize))
                    .and_then(|frame| frame.icons.clone())
            });
            let layout = AppLayout::new(width, height, dpi, apps.len(), *selected);
            Some(AppIcons::load(apps, &layout, dpi, previous.as_ref()))
        } else {
            None
        };
        let diameter = if icons.is_some() { 52 } else { 32 } * dpi / 96;
        let pending = frame_for(hwnd)
            .filter(|old| icons.is_some() && old.icons.is_some())
            .and_then(|old| old.action.take());
        end_capture(hwnd);
        let frame = Frame {
            icons,
            content: content.clone(),
            dark: self.dark,
            dpi,
            width,
            height,
            hover: Cell::new(None),
            action: Cell::new(pending),
            pressed: Cell::new(None),
            escape: Cell::new(escape_down()),
        };
        FRAMES.with_borrow_mut(|frames| frames.insert(hwnd.0 as usize, Rc::new(frame)));
        unsafe {
            let shape = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
            // Windows owns the region only if SetWindowRgn succeeds.
            if !shape.0.is_null() && SetWindowRgn(hwnd, Some(shape), false) == 0 {
                let _ = DeleteObject(shape.into());
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
        }
    }

    pub fn poll(&self) -> Option<PopupAction> {
        let frame = frame_for(self.hwnd?)?;
        // A mapped Escape belongs to the foreground application while
        // the read-only overview is visible.
        let down = !matches!(frame.content.body, PopupBody::Shortcuts { .. }) && escape_down();
        if !frame.escape.replace(down) && down {
            return Some(PopupAction::Close);
        }
        frame.action.take()
    }

    pub fn hide(&mut self) {
        if let Some(hwnd) = self.hwnd {
            end_capture(hwnd);
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            FRAMES.with_borrow_mut(|frames| frames.remove(&(hwnd.0 as usize)));
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if let Some(hwnd) = self.hwnd.take() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}
