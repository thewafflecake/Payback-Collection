use super::emulator::GameEmulator;
use anyhow::{Context, Result, bail};
use std::{
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError, WPARAM},
        Graphics::Gdi::{
            BLACK_BRUSH, ClientToScreen, CreateRectRgn, DeleteObject, GetMonitorInfoW, GetRgnBox,
            GetStockObject, GetWindowRgn, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
            SIMPLEREGION, SetWindowRgn,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    w,
};

const CLASS: *const u16 = w!("PaybackCollection.AndroidWindow");
const CLOSING: *const u16 = w!("PaybackCollection.Closing");
const STYLE: WINDOW_STYLE = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
const REFRESH: u32 = WM_APP + 1;

#[derive(Clone, Copy)]
pub(super) struct Surface {
    pub hwnd: usize,
    pub content: usize,
    pub pid: u32,
}

impl Surface {
    fn window(self) -> HWND {
        self.hwnd as HWND
    }

    fn viewport(self) -> HWND {
        self.content as HWND
    }

    fn owns(self, window: HWND) -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        pid != 0 && pid == self.pid
    }

    fn frame(self) -> HWND {
        if !self.owns(self.window()) {
            return null_mut();
        }
        let owner = unsafe { GetWindow(self.window(), GW_OWNER) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(owner, &mut pid) };
        if pid == std::process::id() {
            owner
        } else {
            null_mut()
        }
    }

    pub fn hide_during_startup(self) {
        if self.owns(self.window()) && self.frame().is_null() {
            self.hide_windows(false);
        }
    }

    fn hide_windows(self, keep_viewport: bool) -> bool {
        unsafe extern "system" fn hide_window(window: HWND, args: LPARAM) -> i32 {
            let (surface, keep_viewport, found) =
                unsafe { &mut *(args as *mut (Surface, bool, bool)) };
            if surface.owns(window) {
                *found = true;
                if (!*keep_viewport || window != surface.window())
                    && unsafe { IsWindowVisible(window) } != 0
                {
                    unsafe { ShowWindowAsync(window, SW_HIDE) };
                }
            }
            1
        }

        let mut args = (self, keep_viewport, false);
        unsafe {
            EnumWindows(
                Some(hide_window),
                (&mut args as *mut (Self, bool, bool)) as LPARAM,
            )
        };
        args.2
    }

    pub fn is_closing(self) -> bool {
        let frame = self.frame();
        !frame.is_null() && !unsafe { GetPropW(frame, CLOSING) }.is_null()
    }

    pub fn present(
        self,
        title: &'static str,
        fullscreen: bool,
        emulator: GameEmulator,
    ) -> Result<()> {
        let frame = self.frame();
        if !frame.is_null() {
            let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
            unsafe {
                SetWindowTextW(frame, title.as_ptr());
                PostMessageW(
                    frame,
                    REFRESH,
                    usize::from(fullscreen),
                    self.content as isize,
                );
            }
            return Ok(());
        }
        let (ready, result) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("Payback Android window".into())
            .spawn(move || {
                let frame = create_frame(self, title, fullscreen, emulator);
                let is_ready = frame.is_ok();
                let _ = ready.send(frame);
                if is_ready {
                    let mut message = MSG::default();
                    unsafe {
                        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                }
            })?;
        result
            .recv_timeout(Duration::from_secs(8))
            .context("Waiting for the Payback window")?
    }
}

pub(super) fn close_all() {
    unsafe extern "system" fn find_frames(window: HWND, frames: LPARAM) -> i32 {
        let mut pid = 0;
        let mut class = [0_u16; 64];
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            if pid == std::process::id()
                && GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) > 0
                && String::from_utf16_lossy(&class).trim_end_matches('\0')
                    == "PaybackCollection.AndroidWindow"
            {
                (*(frames as *mut Vec<HWND>)).push(window);
            }
        }
        1
    }

    let mut frames = Vec::new();
    unsafe {
        EnumWindows(Some(find_frames), (&mut frames as *mut Vec<HWND>) as LPARAM);
        for &frame in &frames {
            PostMessageW(frame, WM_CLOSE, 0, 0);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while frames.iter().any(|&frame| unsafe { IsWindow(frame) } != 0) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
}

struct Frame {
    surface: Surface,
    emulator: GameEmulator,
    closing_since: Option<Instant>,
    original_extended_style: isize,
    fullscreen: bool,
    crop: RECT,
    aspect: f64,
}

fn bounds(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    (unsafe { GetWindowRect(window, &mut rect) } != 0
        && rect.right > rect.left
        && rect.bottom > rect.top)
        .then_some(rect)
}

fn viewport_crop(surface: Surface) -> Option<RECT> {
    let window = surface.window();
    let viewport = surface.viewport();
    if !surface.owns(window) || !surface.owns(viewport) || unsafe { IsChild(window, viewport) } == 0
    {
        return None;
    }
    let outer = bounds(window)?;
    let content = bounds(viewport)?;
    let crop = RECT {
        left: content.left - outer.left,
        top: content.top - outer.top,
        right: content.right - outer.left,
        bottom: content.bottom - outer.top,
    };
    (crop.left >= 0
        && crop.top >= 0
        && crop.right <= outer.right - outer.left
        && crop.bottom <= outer.bottom - outer.top)
        .then_some(crop)
}

fn create_frame(
    surface: Surface,
    title: &str,
    fullscreen: bool,
    emulator: GameEmulator,
) -> Result<()> {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    let module = unsafe { GetModuleHandleW(null()) };
    if !REGISTERED.get_or_init(|| unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(frame_proc),
            hInstance: module,
            hIcon: LoadIconW(module, 1_usize as *const u16),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetStockObject(BLACK_BRUSH) as _,
            lpszClassName: CLASS,
            ..Default::default()
        }) != 0
    }) {
        bail!("Windows could not register the Payback display window.");
    }
    let crop =
        viewport_crop(surface).context("LDPlayer did not provide a valid Android viewport")?;
    let window = surface.window();
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let frame = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            title.as_ptr(),
            STYLE,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null(),
        )
    };
    if frame.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    unsafe {
        let original_extended_style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetLastError(0);
        if SetWindowLongPtrW(window, GWLP_HWNDPARENT, frame as isize) == 0 && GetLastError() != 0 {
            DestroyWindow(frame);
            bail!("Windows refused to attach the dedicated Android window.");
        }
        SetWindowLongPtrW(
            window,
            GWL_EXSTYLE,
            (original_extended_style & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize,
        );
        let data = Box::new(Frame {
            surface,
            emulator,
            closing_since: None,
            original_extended_style,
            fullscreen,
            crop,
            aspect: f64::from(crop.right - crop.left) / f64::from(crop.bottom - crop.top),
        });
        SetWindowLongPtrW(frame, GWLP_USERDATA, Box::into_raw(data) as isize);
        if IsZoomed(window) != 0 || IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        }
        if !layout_frame(frame) || !sync_surface(frame) {
            DestroyWindow(frame);
            bail!("Windows could not crop the LDPlayer interface.");
        }
        SetTimer(frame, 1, 180, None);
        surface.hide_windows(true);
        ShowWindow(frame, SW_SHOW);
        ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        SetForegroundWindow(frame);
    }
    Ok(())
}

unsafe fn layout_frame(frame: HWND) -> bool {
    let data = unsafe { &*(GetWindowLongPtrW(frame, GWLP_USERDATA) as *const Frame) };
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(data.surface.window(), MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
    } == 0
    {
        return false;
    }
    let style = if data.fullscreen {
        WS_POPUP | WS_CLIPCHILDREN
    } else {
        STYLE
    };
    let area = if data.fullscreen {
        monitor.rcMonitor
    } else {
        let work = monitor.rcWork;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: data.crop.right - data.crop.left,
            bottom: data.crop.bottom - data.crop.top,
        };
        unsafe { AdjustWindowRect(&mut rect, STYLE, 0) };
        let available_width = work.right - work.left;
        let available_height = work.bottom - work.top;
        let width = (rect.right - rect.left).min(available_width);
        let height = (rect.bottom - rect.top).min(available_height);
        let left = work.left + (available_width - width) / 2;
        let top = work.top + (available_height - height) / 2;
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    };
    unsafe {
        let visible = GetWindowLongPtrW(frame, GWL_STYLE) & WS_VISIBLE as isize;
        SetWindowLongPtrW(frame, GWL_STYLE, style as isize | visible);
        SetWindowPos(
            frame,
            null_mut(),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) != 0
    }
}

unsafe fn sync_surface(frame: HWND) -> bool {
    let data = unsafe { &*(GetWindowLongPtrW(frame, GWLP_USERDATA) as *const Frame) };
    let window = data.surface.window();
    let Some(outer) = bounds(window) else {
        return false;
    };
    if !data.surface.owns(window) {
        return false;
    }
    if unsafe { IsIconic(frame) } != 0 {
        return true;
    }
    let Some(crop) = viewport_crop(data.surface) else {
        return false;
    };
    let mut client = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetClientRect(frame, &mut client);
        ClientToScreen(frame, &mut origin);
    }
    let width = client
        .right
        .min((f64::from(client.bottom) * data.aspect).round() as i32);
    let height = client
        .bottom
        .min((f64::from(client.right) / data.aspect).round() as i32);
    if width <= 0 || height <= 0 {
        return false;
    }
    let x = origin.x + (client.right - width) / 2 - crop.left;
    let y = origin.y + (client.bottom - height) / 2 - crop.top;
    let outer_width = width + (outer.right - outer.left) - (crop.right - crop.left);
    let outer_height = height + (outer.bottom - outer.top) - (crop.bottom - crop.top);
    unsafe {
        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        if outer.right - outer.left == outer_width && outer.bottom - outer.top == outer_height {
            flags |= SWP_NOSIZE;
        }
        if outer.left == x && outer.top == y {
            flags |= SWP_NOMOVE;
        }
        let desired = RECT {
            right: (crop.left + width).min(crop.right),
            bottom: (crop.top + height).min(crop.bottom),
            ..crop
        };
        let current = CreateRectRgn(0, 0, 0, 0);
        let mut existing = RECT::default();
        let same = !current.is_null()
            && GetWindowRgn(window, current) == SIMPLEREGION
            && GetRgnBox(current, &mut existing) == SIMPLEREGION
            && (existing.left, existing.top, existing.right, existing.bottom)
                == (desired.left, desired.top, desired.right, desired.bottom);
        if !current.is_null() {
            DeleteObject(current);
        }
        if !same {
            let region = CreateRectRgn(desired.left, desired.top, desired.right, desired.bottom);
            if region.is_null() || SetWindowRgn(window, region, 1) == 0 {
                if !region.is_null() {
                    DeleteObject(region);
                }
                return false;
            }
        }
        if flags & (SWP_NOMOVE | SWP_NOSIZE) != (SWP_NOMOVE | SWP_NOSIZE) {
            SetWindowPos(window, null_mut(), x, y, outer_width, outer_height, flags);
        }
    }
    true
}

unsafe extern "system" fn frame_proc(
    frame: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let data = GetWindowLongPtrW(frame, GWLP_USERDATA) as *mut Frame;
        if !data.is_null() {
            match message {
                WM_CLOSE => {
                    if (*data).closing_since.is_none() {
                        SetPropW(frame, CLOSING, std::ptr::without_provenance_mut(1));
                        (*data).closing_since = Some(Instant::now());
                        (*data).surface.hide_windows(false);
                        ShowWindow(frame, SW_HIDE);
                        let _ = (*data).emulator.request_shutdown();
                    }
                    return 0;
                }
                REFRESH => {
                    if (*data).closing_since.is_some() {
                        return 0;
                    }
                    let fullscreen = wparam != 0;
                    (*data).surface.content = lparam as usize;
                    if (*data).fullscreen != fullscreen {
                        (*data).fullscreen = fullscreen;
                        layout_frame(frame);
                    }
                    if IsIconic(frame) != 0 {
                        ShowWindow(frame, SW_RESTORE);
                    }
                    sync_surface(frame);
                    let viewport = (*data).surface.window();
                    if IsWindowVisible(viewport) == 0 {
                        ShowWindowAsync(viewport, SW_SHOWNOACTIVATE);
                    }
                    if GetForegroundWindow() != viewport {
                        SetForegroundWindow(frame);
                    }
                    return 0;
                }
                WM_NCACTIVATE if wparam == 0 && IsIconic(frame) == 0 => {
                    // The title bar and the Android viewport belong to separate processes.
                    // Keep the caption steady while the viewport receives keyboard focus.
                    return DefWindowProcW(frame, message, wparam, -1);
                }
                WM_TIMER => {
                    if let Some(started) = (*data).closing_since {
                        let surface = (*data).surface;
                        if !surface.hide_windows(false) {
                            DestroyWindow(frame);
                        } else if started.elapsed() >= Duration::from_secs(5) {
                            (*data).closing_since = Some(Instant::now());
                            let _ = (*data).emulator.request_shutdown();
                        }
                    } else if !(*data).surface.owns((*data).surface.window()) {
                        DestroyWindow(frame);
                    } else {
                        (*data).surface.hide_windows(true);
                        sync_surface(frame);
                    }
                    return 0;
                }
                WM_MOVE | WM_SIZE => {
                    sync_surface(frame);
                }
                WM_DESTROY => {
                    KillTimer(frame, 1);
                    RemovePropW(frame, CLOSING);
                    SetWindowLongPtrW(frame, GWLP_USERDATA, 0);
                    let data = Box::from_raw(data);
                    let window = data.surface.window();
                    if data.surface.owns(window) {
                        ShowWindow(window, SW_HIDE);
                        SetWindowLongPtrW(window, GWLP_HWNDPARENT, 0);
                        SetWindowLongPtrW(window, GWL_EXSTYLE, data.original_extended_style);
                        SetWindowRgn(window, null_mut(), 0);
                    }
                    PostQuitMessage(0);
                    return 0;
                }
                _ => {}
            }
        }
        DefWindowProcW(frame, message, wparam, lparam)
    }
}
