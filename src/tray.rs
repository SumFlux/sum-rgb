use crate::{
    app,
    color::RgbColor,
    display::{ccd, Screen},
    lock::Lock,
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    cell::Cell,
    env, io, mem,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            Console::FreeConsole,
            LibraryLoader::GetModuleHandleW,
            Power::{
                RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
                POWERBROADCAST_SETTING,
            },
            SystemServices::GUID_CONSOLE_DISPLAY_STATE,
            Threading::CREATE_NO_WINDOW,
        },
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const CALLBACK: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
const TOGGLE: usize = 1;
const MENU: usize = 2;
const ON: usize = 3;
const OFF: usize = 4;
const STARTUP: usize = 5;
const EXIT: usize = 6;
const CONFIG_ERROR: usize = 7;
const FOLLOW: usize = 8;
const PICK: usize = 10;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn message(window: HWND, text: &str, style: u32) {
    unsafe {
        MessageBoxW(window, wide(text).as_ptr(), w!("sum-rgb"), MB_OK | style);
    }
}

// Each action loads device libraries in a short-lived process. Keep the
// notification thread free of HID handles, bus locks and GPU driver state.
fn execute(args: &[&str]) -> Result<()> {
    let output = Command::new(env::current_exe()?)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "{} ({})",
        log.trim(),
        output.status
    );
    if !log.is_empty() {
        eprint!("{log}");
    }
    Ok(())
}

fn hotkey(text: &str) -> Result<Option<(u32, u32)>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut tokens = text.split('+').map(|s| s.trim().to_ascii_uppercase());
    let key = tokens.next_back().context("missing shortcut")?;
    ensure!(
        key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric(),
        "expected A-Z or 0-9 in {text}"
    );
    let mut mods = MOD_NOREPEAT;
    for token in tokens {
        mods |= match token.as_str() {
            "CTRL" => MOD_CONTROL,
            "ALT" => MOD_ALT,
            "SHIFT" => MOD_SHIFT,
            "WIN" => MOD_WIN,
            _ => bail!("unknown modifier in {text}"),
        };
    }
    ensure!(mods != MOD_NOREPEAT, "shortcut needs a modifier");
    Ok(Some((mods, key.as_bytes()[0].into())))
}

fn register_key(window: HWND, text: &str) -> Result<()> {
    if let Some((mods, key)) = hotkey(text)? {
        if unsafe { RegisterHotKey(window, 1, mods, key) } == 0 {
            return Err(io::Error::last_os_error()).context(format!("cannot register {text}"));
        }
    }
    Ok(())
}

fn choose(window: HWND, current: RgbColor) -> Result<Option<RgbColor>> {
    let mut custom = [0; 16];
    for (slot, color) in custom.iter_mut().zip([
        RgbColor::WARM_WHITE,
        RgbColor::ICE_BLUE,
        RgbColor::SOFT_WHITE,
        RgbColor::MINT,
        RgbColor::AMBER,
        RgbColor::BLACK,
    ]) {
        *slot = color.to_colorref();
    }
    // The owner and custom color buffer stay alive until the modal call returns.
    unsafe {
        let mut picker = CHOOSECOLORW {
            lStructSize: mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: window,
            Flags: CC_FULLOPEN | CC_RGBINIT,
            rgbResult: current.to_colorref(),
            lpCustColors: custom.as_mut_ptr(),
            ..mem::zeroed()
        };
        if ChooseColorW(&mut picker) != 0 {
            return Ok(Some(RgbColor::from_colorref(picker.rgbResult)));
        }
        let error = CommDlgExtendedError();
        ensure!(error == 0, "ChooseColor failed: {error:#x}");
        Ok(None)
    }
}

struct Popup(HMENU);
impl Popup {
    fn new() -> Result<Self> {
        let menu = unsafe { CreatePopupMenu() };
        ensure!(!menu.is_null(), "cannot create tray menu");
        Ok(Self(menu))
    }
    fn add(&self, id: usize, label: &str, flags: u32) -> Result<()> {
        ensure!(
            unsafe { AppendMenuW(self.0, flags, id, wide(label).as_ptr()) } != 0,
            "cannot add menu item"
        );
        Ok(())
    }
    fn show(&self, window: HWND) -> usize {
        unsafe {
            let mut pos = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pos);
            SetForegroundWindow(window);
            let result = TrackPopupMenu(
                self.0,
                TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pos.x,
                pos.y,
                0,
                window,
                null(),
            );
            PostMessageW(window, WM_NULL, 0, 0);
            result as usize
        }
    }
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

fn menu(window: HWND, state: &TrayState) -> Result<()> {
    let menu = Popup::new()?;
    let config = match app::read() {
        Ok(config) => config,
        Err(error) => {
            menu.add(CONFIG_ERROR, "配置读取失败，查看详情…", 0)?;
            menu.add(0, "", MF_SEPARATOR)?;
            menu.add(EXIT, "退出", 0)?;
            match menu.show(window) {
                CONFIG_ERROR => message(window, &format!("{error:#}"), MB_ICONERROR),
                EXIT => unsafe { PostQuitMessage(0) },
                _ => {}
            }
            return Ok(());
        }
    };
    menu.add(ON, "开灯", if config.on { MF_CHECKED } else { 0 })?;
    menu.add(OFF, "关灯", if config.on { 0 } else { MF_CHECKED })?;
    menu.add(
        FOLLOW,
        "随屏幕自动开关",
        if config.follow_display { MF_CHECKED } else { 0 },
    )?;
    menu.add(0, "", MF_SEPARATOR)?;
    let mut targets = vec![("all", RgbColor::WARM_WHITE)];
    targets.extend(
        config
            .colors
            .iter()
            .filter(|(id, _)| config.is_enabled_target(id))
            .map(|(id, c)| (id.as_str(), *c)),
    );
    for (index, (id, color)) in targets.iter().enumerate() {
        let label = if *id == "all" {
            "统一颜色".to_string()
        } else {
            format!("{id}\t{color}")
        };
        let options = Popup::new()?;
        let base = PICK + index * 2;
        options.add(base, "选择颜色…", 0)?;
        options.add(base + 1, "设为常灭 (#000000)", 0)?;
        menu.add(options.0 as usize, &label, MF_POPUP)?;
        mem::forget(options); // DestroyMenu on the parent owns its submenus.
    }
    menu.add(0, "", MF_SEPARATOR)?;
    menu.add(STARTUP, "如何开机自启…", 0)?;
    menu.add(EXIT, "退出", 0)?;
    match menu.show(window) {
        ON if !config.on || state.dirty.get() => state.run_power(&["on"]),
        OFF if config.on || state.dirty.get() => state.run_power(&["off"]),
        FOLLOW => {
            state.follow.set(app::toggle_follow()?);
            let mut screen = state.screen.get();
            screen.stable = None;
            state.screen.set(screen);
            state.schedule(window);
            Ok(())
        }
        STARTUP => {
            let path = env::current_exe()?;
            let hint=format!("在任务计划程序中创建登录任务，选择“仅当用户登录时运行”和“使用最高权限运行”。\n程序为 {}\n参数为 tray\n请先关闭其他 RGB 软件自启。",path.display());
            message(window, &hint, MB_ICONINFORMATION);
            Ok(())
        }
        EXIT => {
            unsafe { PostQuitMessage(0) };
            Ok(())
        }
        n if n >= PICK => {
            let (id, current) = targets[(n - PICK) / 2];
            let color = if (n - PICK) % 2 == 1 {
                RgbColor::BLACK
            } else if let Some(c) = choose(window, current)? {
                c
            } else {
                return Ok(());
            };
            state.run_partial(&["set", id, &color.to_string()])
        }
        _ => Ok(()),
    }
}

struct TrayState {
    restart: u32,
    icon: Cell<NOTIFYICONDATAW>,
    lit: HICON,
    dark: HICON,
    follow: Cell<bool>,
    screen: Cell<Screen>,
    timer: Cell<usize>,
    retries: Cell<u8>,
    initial: Cell<bool>,
    dirty: Cell<bool>,
}

impl TrayState {
    fn run_power(&self, args: &[&str]) -> Result<()> {
        let result = execute(args);
        self.dirty.set(result.is_err());
        result
    }

    fn run_partial(&self, args: &[&str]) -> Result<()> {
        let result = execute(args);
        if result.is_err() {
            self.dirty.set(true);
        }
        result
    }

    fn refresh(&self, on: bool) {
        let mut icon = self.icon.get();
        let handle = if on { self.lit } else { self.dark };
        if icon.hIcon != handle {
            icon.hIcon = handle;
            self.icon.set(icon);
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &icon);
            }
        }
    }

    fn schedule(&self, window: HWND) {
        self.retries.set(0);
        self.arm_timer(window);
    }

    fn arm_timer(&self, window: HWND) {
        // KillTimer doesn't remove already queued messages. A new ID makes
        // those stale expirations harmless, including during modal menus.
        let previous = self.timer.get();
        unsafe {
            KillTimer(window, previous);
        }
        let id = previous.wrapping_add(1).max(1);
        self.timer.set(id);
        if self.follow.get() {
            let delay = self.screen.get().delay_ms();
            unsafe {
                SetTimer(window, id, delay, None);
            }
        }
    }

    fn sync(&self, window: HWND) -> Result<()> {
        let initial = self.initial.get();
        let mut screen = self.screen.get();
        let on = match screen.is_on(ccd::has_physical) {
            Ok(on) => on,
            Err(_) if self.retries.get() < 2 => {
                self.retries.set(self.retries.get() + 1);
                self.arm_timer(window);
                return Ok(());
            }
            Err(_) if initial => false,
            Err(error) => {
                self.retries.set(0);
                return Err(error.into());
            }
        };
        self.retries.set(0);
        let dirty = self.dirty.get();
        if !initial && !dirty && screen.stable == Some(on) {
            return Ok(());
        }
        // A failed write can leave only some devices matching the saved flag.
        let lights_on = if initial || dirty {
            None
        } else {
            Some(app::read()?.on)
        };
        if screen.transition(on, lights_on, dirty) {
            self.run_power(&[if on { "on" } else { "off" }])?;
        }
        self.initial.set(false);
        screen = self.screen.get();
        screen.stable = Some(on);
        self.screen.set(screen);
        self.refresh(on);
        Ok(())
    }
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // run_loop keeps the state alive until it clears GWLP_USERDATA.
    let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const TrayState;
    if let Some(state) = state.as_ref() {
        if state.restart != 0 && msg == state.restart {
            Shell_NotifyIconW(NIM_ADD, &state.icon.get());
            return 0;
        }
        match msg {
            WM_POWERBROADCAST if w == PBT_POWERSETTINGCHANGE as usize && l != 0 => {
                // The variable-length payload is only valid inside WndProc.
                let setting = l as *const POWERBROADCAST_SETTING;
                let guid = (*setting).PowerSetting;
                let expected = GUID_CONSOLE_DISPLAY_STATE;
                if guid.data1 == expected.data1
                    && guid.data2 == expected.data2
                    && guid.data3 == expected.data3
                    && guid.data4 == expected.data4
                    && (*setting).DataLength == 4
                {
                    let value = std::ptr::addr_of!((*setting).Data)
                        .cast::<u32>()
                        .read_unaligned();
                    let mut screen = state.screen.get();
                    if screen.power_event(value) {
                        state.screen.set(screen);
                        state.schedule(window);
                    }
                }
                return 1;
            }
            WM_DISPLAYCHANGE => state.schedule(window),
            // Forced DP paths may survive a monitor removal without a mode change.
            WM_DEVICECHANGE if w == DBT_DEVNODES_CHANGED as usize => state.schedule(window),
            _ => {}
        }
    }
    let action = match msg {
        CALLBACK if l as u32 == WM_LBUTTONUP => TOGGLE,
        CALLBACK if l as u32 == WM_RBUTTONUP => MENU,
        WM_HOTKEY if w == 1 => TOGGLE,
        WM_CLOSE => {
            PostQuitMessage(0);
            return 0;
        }
        _ => return DefWindowProcW(window, msg, w, l),
    };
    PostMessageW(window, ACTION, action, 0);
    0
}

// A 16px additive RGB mark. CreateIcon consumes bottom-up BGRA rows.
fn create_icon(on: bool) -> Result<HICON> {
    let mut pixels = [0u8; 16 * 16 * 4];
    for y in 0i32..16 {
        for x in 0i32..16 {
            let offset = ((15 - y) * 16 + x) as usize * 4;
            for (channel, cx, cy) in [(0, 5, 10), (1, 10, 10), (2, 8, 5)] {
                if (x - cx).pow(2) + (y - cy).pow(2) <= 20 {
                    if on {
                        pixels[offset + channel] = 255;
                    } else {
                        pixels[offset..offset + 3].fill(128);
                    }
                    pixels[offset + 3] = 255;
                }
            }
        }
    }
    let icon = unsafe { CreateIcon(null_mut(), 16, 16, 1, 32, [0; 32].as_ptr(), pixels.as_ptr()) };
    ensure!(!icon.is_null(), "cannot create tray icon");
    Ok(icon)
}

fn run_loop() -> Result<()> {
    let config = app::read()?;
    if !config.ram_addresses.is_empty() && unsafe { IsUserAnAdmin() } == 0 {
        let exe: Vec<_> = env::current_exe()?
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                w!("runas"),
                exe.as_ptr(),
                w!("tray"),
                null(),
                SW_HIDE,
            )
        };
        ensure!(
            result as usize > 32,
            "PawnIO 需要管理员权限，请以管理员身份启动托盘。"
        );
        return Ok(());
    }
    let _instance = Lock::acquire(r"Local\sum-rgb.tray", 0)?;
    // Keep a top-level hidden window to receive the TaskbarCreated broadcast.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("SumRgbTray"),
            ..mem::zeroed()
        };
        ensure!(RegisterClassW(&class) != 0, "cannot register tray window");
        let window = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("sum-rgb"),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!window.is_null(), "cannot create tray window");
        let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
        if restart != 0 {
            ChangeWindowMessageFilterEx(window, restart, MSGFLT_ALLOW, null_mut());
        }
        let lit = create_icon(true)?;
        let dark = create_icon(false)?;
        let mut icon = NOTIFYICONDATAW {
            cbSize: mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: CALLBACK,
            hIcon: if config.on { lit } else { dark },
            ..mem::zeroed()
        };
        let tip = wide("sum-rgb · 左键开关，右键设置");
        icon.szTip[..tip.len()].copy_from_slice(&tip);
        let state = TrayState {
            restart,
            icon: Cell::new(icon),
            lit,
            dark,
            follow: Cell::new(config.follow_display),
            screen: Cell::default(),
            timer: Cell::new(0),
            retries: Cell::new(0),
            initial: Cell::new(config.follow_display),
            dirty: Cell::new(false),
        };
        ensure!(
            Shell_NotifyIconW(NIM_ADD, &icon) != 0,
            "cannot add tray icon"
        );
        SetWindowLongPtrW(window, GWLP_USERDATA, (&state as *const TrayState) as isize);
        if let Err(error) = register_key(window, &config.hotkey) {
            message(window, &format!("{error:#}"), MB_ICONWARNING);
        }
        let notification = RegisterPowerSettingNotification(
            window,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        if config.follow_display {
            // Wait for the initial power notification. Missing or indeterminate
            // power is treated as off so a headless login cannot flash the lights.
            state.schedule(window);
        } else if let Err(error) = state.run_power(&["apply"]) {
            message(window, &format!("{error:#}"), MB_ICONERROR);
        }
        if notification == 0 {
            message(
                window,
                "无法注册屏幕电源通知，自动开灯不可用。",
                MB_ICONWARNING,
            );
        }
        let mut msg: MSG = mem::zeroed();
        loop {
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            if status <= 0 {
                break;
            }
            if msg.hwnd == window && msg.message == WM_TIMER && msg.wParam == state.timer.get() {
                KillTimer(window, msg.wParam);
                if state.follow.get() {
                    if let Err(error) = state.sync(window) {
                        message(window, &format!("{error:#}"), MB_ICONERROR);
                    }
                }
            } else if msg.message == ACTION {
                let result = match msg.wParam {
                    TOGGLE => state.run_power(&["toggle"]),
                    MENU => menu(window, &state),
                    _ => Ok(()),
                };
                if let Err(error) = result {
                    message(window, &format!("{error:#}"), MB_ICONERROR);
                } else if let Ok(config) = app::read() {
                    state.refresh(config.on);
                }
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        KillTimer(window, state.timer.get());
        if notification != 0 {
            UnregisterPowerSettingNotification(notification);
        }
        UnregisterHotKey(window, 1);
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        Shell_NotifyIconW(NIM_DELETE, &state.icon.get());
        DestroyIcon(lit);
        DestroyIcon(dark);
        DestroyWindow(window);
    }
    Ok(())
}

pub fn run() -> Result<()> {
    unsafe {
        FreeConsole();
    }
    let result = run_loop();
    if let Err(error) = &result {
        message(null_mut(), &format!("{error:#}"), MB_ICONERROR);
    }
    result
}

#[test]
fn only_new_display_events_reset_the_retry_budget() {
    // Disable timer creation so the test needs no window or message loop.
    let state = TrayState {
        restart: 0,
        icon: Cell::new(unsafe { mem::zeroed() }),
        lit: null_mut(),
        dark: null_mut(),
        follow: Cell::new(false),
        screen: Cell::default(),
        timer: Cell::new(0),
        retries: Cell::new(2),
        initial: Cell::new(false),
        dirty: Cell::new(false),
    };
    state.arm_timer(null_mut());
    assert_eq!(state.retries.get(), 2);
    state.schedule(null_mut());
    assert_eq!(state.retries.get(), 0);
}

#[test]
fn shortcuts() {
    assert_eq!(
        hotkey("Ctrl+Alt+L").unwrap(),
        Some((MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 76))
    );
    assert_eq!(hotkey("").unwrap(), None);
    for invalid in ["L", "Ctrl+", "Alt+Tab", "Unknown+Y"] {
        assert!(hotkey(invalid).is_err());
    }
}
