//! Desktop integration: notifications, the tray icon, window visibility and game screenshots.

use std::path::Path;

/// What the player picked from the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    CheckUpdates,
    UpdateAll,
    Exit,
}

/// True where closing to the tray can be undone, so the window is never hidden for good.
pub const SUPPORTS_TRAY: bool = cfg!(target_os = "windows");

/// An RGB frame of a game window, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Desktop notifications, plus a tray icon where the platform has one. Dropping it removes the icon.
pub struct Notifier {
    #[cfg(target_os = "windows")]
    tray: win_tray::Tray,
}

impl Notifier {
    /// Starts the notifier. `on_command` runs on a background thread.
    #[cfg(target_os = "windows")]
    pub fn start(on_command: impl Fn(TrayCommand) + Send + 'static) -> Option<Self> {
        win_tray::Tray::start(Box::new(on_command)).map(|tray| Self { tray })
    }

    /// Starts the notifier. There is no tray icon here, so `on_command` is never called.
    #[cfg(not(target_os = "windows"))]
    pub fn start(on_command: impl Fn(TrayCommand) + Send + 'static) -> Option<Self> {
        drop(on_command);
        Some(Self {})
    }

    /// Shows one notification. Best effort: a desktop without a notifier is not an error.
    pub fn notify(&self, title: &str, body: &str) {
        #[cfg(target_os = "windows")]
        self.tray.notify(title, body);
        #[cfg(target_os = "linux")]
        crate::spawn_detached(
            std::process::Command::new("notify-send")
                .args(["--app-name=ViceLauncher", "--expire-time=6000", "--"])
                .args([title, body])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null()),
        )
        .ok();
        #[cfg(target_os = "macos")]
        crate::spawn_detached(
            std::process::Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    "on run argv",
                    "-e",
                    "display notification (item 2 of argv) with title (item 1 of argv)",
                    "-e",
                    "end run",
                    "--",
                ])
                .args([title, body])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null()),
        )
        .ok();
    }
}

/// Shows or hides a top-level window by its native handle without blocking its message loop.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn set_window_visible(handle: isize, visible: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOW, ShowWindowAsync};
    // SAFETY: ShowWindowAsync validates the handle and only posts to the owning thread.
    unsafe {
        ShowWindowAsync(handle as _, if visible { SW_SHOW } else { SW_HIDE });
    }
}

/// Only Windows has a tray to hide into.
#[cfg(not(target_os = "windows"))]
pub fn set_window_visible(_handle: isize, _visible: bool) {}

/// Lets a GUI-subsystem build print to the terminal it was started from.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: no pointers are involved; failing (no parent console) is expected and harmless.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn attach_parent_console() {}

/// True when an error printed to stderr can reach someone: a terminal, or a pipe that reads it.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn stderr_is_read() -> bool {
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE};
    // SAFETY: GetStdHandle takes no pointers; a program without a console gets a null handle.
    let handle = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    !handle.is_null() && handle as isize != -1
}

#[cfg(not(target_os = "windows"))]
pub fn stderr_is_read() -> bool {
    use std::io::IsTerminal;
    // The dialog on a Mac waits for an answer, which a script that reads the error never gives.
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::FileTypeExt;
        if std::fs::metadata("/dev/fd/2").is_ok_and(|file| file.file_type().is_fifo()) {
            return true;
        }
    }
    std::io::stderr().is_terminal()
}

/// Tells the player about a failure when there is no window or terminal to say it in.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn show_failure(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(target_os = "macos")]
pub fn show_failure(title: &str, text: &str) {
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display alert (item 1 of argv) message (item 2 of argv) as critical giving up after 300",
            "-e",
            "end run",
            "--",
        ])
        .args([title, text])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(target_os = "linux")]
pub fn show_failure(title: &str, text: &str) {
    let _ = crate::command("notify-send")
        .args([title, text])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Grabs the running game's window. `None` when it is not up, too small or minimised.
#[cfg(target_os = "windows")]
pub fn capture_game_window(pid: u32) -> Option<Frame> {
    win_capture::capture(crate::win_focus::game_window(pid)?)
}

/// Saves the screen to `target` with whichever silent capture tool is installed.
///
/// `gnome-screenshot` is deliberately absent: on current GNOME it opens its own window and steals
/// focus from the game.
#[cfg(target_os = "linux")]
pub fn capture_screen_to(target: &Path) -> bool {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let tools: [(&str, &[&str]); 4] = [
        ("grim", &[]),
        ("spectacle", &["-b", "-n", "-o"]),
        ("scrot", &[]),
        ("import", &["-window", "root"]),
    ];
    for (tool, args) in tools {
        let Ok(mut child) = Command::new(tool)
            .args(args)
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let deadline = Instant::now() + Duration::from_secs(6);
        let finished = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
        };
        if finished && target.is_file() {
            return true;
        }
    }
    false
}

/// macOS asks for the right to record the screen, in the middle of the game, so nothing is taken.
#[cfg(not(target_os = "linux"))]
pub fn capture_screen_to(_target: &Path) -> bool {
    false
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win_capture {
    use super::Frame;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};

    /// PW_RENDERFULLCONTENT: asks DWM for the composed frame, which is what a D3D window shows.
    const RENDER_FULL_CONTENT: u32 = 2;

    pub fn capture(window: HWND) -> Option<Frame> {
        let mut rect = RECT::default();
        // SAFETY: plain queries on a window handle; `rect` is a valid out pointer.
        if unsafe { IsIconic(window) } != 0 || unsafe { GetWindowRect(window, &mut rect) } == 0 {
            return None;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if !(200..=16_384).contains(&width) || !(120..=16_384).contains(&height) {
            return None;
        }
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: rows come back top first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: every GDI object made here is released on this path, and `bgra` holds exactly
        // the width * height * 4 bytes that the header above describes.
        let copied = unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let mut copied = 0;
            if !memory.is_null() && !bitmap.is_null() {
                let previous = SelectObject(memory, bitmap as _);
                let printed = PrintWindow(window, memory, RENDER_FULL_CONTENT) != 0;
                // GetDIBits needs the bitmap out of the device context.
                SelectObject(memory, previous);
                if printed {
                    copied = GetDIBits(
                        memory,
                        bitmap,
                        0,
                        height as u32,
                        bgra.as_mut_ptr().cast(),
                        &mut info,
                        DIB_RGB_COLORS,
                    );
                }
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap as _);
            }
            if !memory.is_null() {
                DeleteDC(memory);
            }
            ReleaseDC(std::ptr::null_mut(), screen);
            copied
        };
        if copied != height {
            return None;
        }
        let rgb = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect();
        Some(Frame {
            width: width as u32,
            height: height as u32,
            rgb,
        })
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win_tray {
    use super::TrayCommand;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        ExtractIconExW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE,
        NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, IDI_APPLICATION,
        LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL,
        WM_RBUTTONUP, WNDCLASSW,
    };

    const TRAY_MESSAGE: u32 = WM_APP + 1;
    const SHOW_BALLOON: u32 = WM_APP + 2;
    const ICON_ID: u32 = 1;

    type Balloons = Arc<Mutex<VecDeque<(String, String)>>>;

    struct State {
        on_command: Rc<dyn Fn(TrayCommand)>,
        balloons: Balloons,
        icon: HICON,
        taskbar_created: u32,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    pub struct Tray {
        window: isize,
        balloons: Balloons,
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Copies into a fixed NUL-terminated field, cutting between characters.
    pub(super) fn copy_text(field: &mut [u16], text: &str) {
        field.fill(0);
        let mut at = 0;
        for ch in text.chars() {
            let mut units = [0u16; 2];
            let units = ch.encode_utf16(&mut units);
            if at + units.len() >= field.len() {
                break;
            }
            field[at..at + units.len()].copy_from_slice(units);
            at += units.len();
        }
    }

    fn icon_data(window: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON_ID,
            ..Default::default()
        }
    }

    fn add_icon(window: HWND, icon: HICON) {
        let mut data = icon_data(window);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = icon;
        copy_text(&mut data.szTip, "ViceLauncher");
        // SAFETY: `data` is a fully initialised structure of the size it states.
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    fn load_icon() -> HICON {
        let mut icon: HICON = std::ptr::null_mut();
        if let Ok(exe) = std::env::current_exe() {
            let path = wide(&exe.to_string_lossy());
            // SAFETY: the path is NUL-terminated and one icon slot is offered for one icon.
            unsafe {
                ExtractIconExW(path.as_ptr(), 0, std::ptr::null_mut(), &mut icon, 1);
            }
        }
        if icon.is_null() {
            // SAFETY: loads a shared system icon by its predefined id.
            icon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
        }
        icon
    }

    fn show_menu(window: HWND) -> Option<TrayCommand> {
        let items = [
            (1, "Open ViceLauncher"),
            (2, "Check for updates"),
            (3, "Update all ports"),
            (0, ""),
            (4, "Exit"),
        ];
        // SAFETY: the menu is created and destroyed here, and AppendMenuW copies each label.
        let picked = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            for (id, label) in items {
                if id == 0 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                } else {
                    AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
                }
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            // Without this the menu stays open when the player clicks elsewhere.
            SetForegroundWindow(window);
            let picked = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                window,
                std::ptr::null(),
            );
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            picked
        };
        match picked {
            1 => Some(TrayCommand::Open),
            2 => Some(TrayCommand::CheckUpdates),
            3 => Some(TrayCommand::UpdateAll),
            4 => Some(TrayCommand::Exit),
            _ => None,
        }
    }

    fn run_command(command: TrayCommand) {
        // Clone out first: the state must not stay borrowed while the callback runs.
        let callback = STATE.with(|state| {
            state
                .borrow()
                .as_ref()
                .map(|state| state.on_command.clone())
        });
        if let Some(callback) = callback {
            callback(command);
        }
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            TRAY_MESSAGE => {
                match lparam as u32 {
                    WM_LBUTTONDBLCLK => run_command(TrayCommand::Open),
                    WM_RBUTTONUP => {
                        if let Some(command) = show_menu(window) {
                            run_command(command);
                        }
                    }
                    _ => {}
                }
                0
            }
            SHOW_BALLOON => {
                let next = STATE.with(|state| {
                    state
                        .borrow()
                        .as_ref()
                        .and_then(|state| state.balloons.lock().ok()?.pop_front())
                });
                if let Some((title, body)) = next {
                    let mut data = icon_data(window);
                    data.uFlags = NIF_INFO;
                    data.dwInfoFlags = NIIF_NONE;
                    copy_text(&mut data.szInfoTitle, &title);
                    copy_text(&mut data.szInfo, &body);
                    // SAFETY: `data` is a fully initialised structure of the size it states.
                    unsafe {
                        Shell_NotifyIconW(NIM_MODIFY, &data);
                    }
                }
                0
            }
            WM_CLOSE => {
                // SAFETY: called on the thread that owns the window.
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &icon_data(window));
                    DestroyWindow(window);
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: ends this thread's own message loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // Explorer restarted: its tray is empty, so the icon has to be added again.
                let icon = STATE.with(|state| {
                    state
                        .borrow()
                        .as_ref()
                        .filter(|state| message != 0 && state.taskbar_created == message)
                        .map(|state| state.icon)
                });
                if let Some(icon) = icon {
                    add_icon(window, icon);
                }
                // SAFETY: forwards the untouched message to the default handler.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
    }

    fn run(
        on_command: Box<dyn Fn(TrayCommand) + Send>,
        balloons: Balloons,
        ready: &mpsc::Sender<isize>,
    ) {
        let class = wide("ViceLauncherTray");
        let icon = load_icon();
        // SAFETY: the class name outlives registration and creation; the window belongs to this
        // thread, which pumps its messages until WM_QUIT.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let definition = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            // Zero when the class is already registered by an earlier tray, which is fine.
            RegisterClassW(&definition);
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return;
            }
            STATE.with(|state| {
                *state.borrow_mut() = Some(State {
                    on_command: Rc::from(on_command as Box<dyn Fn(TrayCommand)>),
                    balloons,
                    icon,
                    taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                });
            });
            add_icon(window, icon);
            let _ = ready.send(window as isize);
            let mut message = MSG::default();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            STATE.with(|state| state.borrow_mut().take());
            DestroyIcon(icon);
        }
    }

    impl Tray {
        pub fn start(on_command: Box<dyn Fn(TrayCommand) + Send>) -> Option<Self> {
            let balloons = Balloons::default();
            let queue = balloons.clone();
            let (ready, started) = mpsc::channel();
            std::thread::Builder::new()
                .name("tray".to_owned())
                .spawn(move || run(on_command, queue, &ready))
                .ok()?;
            let window = started.recv_timeout(Duration::from_secs(3)).ok()?;
            Some(Self { window, balloons })
        }

        pub fn notify(&self, title: &str, body: &str) {
            if let Ok(mut queue) = self.balloons.lock() {
                queue.push_back((title.to_owned(), body.to_owned()));
            }
            // SAFETY: posting to a window that is gone fails harmlessly.
            unsafe {
                PostMessageW(self.window as HWND, SHOW_BALLOON, 0, 0);
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            // SAFETY: posting to a window that is gone fails harmlessly.
            unsafe {
                PostMessageW(self.window as HWND, WM_CLOSE, 0, 0);
            }
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn balloon_text_is_cut_between_characters_and_stays_terminated() {
        let mut field = [7u16; 6];
        super::win_tray::copy_text(&mut field, "abc🎮🎮");
        assert_eq!(field[5], 0);
        assert_eq!(String::from_utf16(&field[..5]).unwrap(), "abc🎮");
        super::win_tray::copy_text(&mut field, "a");
        assert_eq!(field, [97, 0, 0, 0, 0, 0]);
    }
}
