//! Native Lucias launcher UI with embedded console (`lucias.exe` with no args).
//!
//! Built directly with Win32 + GDI (`windows-sys`) so the entire launcher,
//! settings editor, shader preloader, and live console output live inside one
//! `lucias.exe` with no separate console window.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};

use anyhow::Result;
use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, InvalidateRect, SetBkColor, SetTextColor, HBRUSH, HDC, HFONT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowTextLengthW,
    GetWindowTextW, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, CBN_SELCHANGE,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, IDC_ARROW, MSG,
    SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_SETFONT, WNDCLASSEXW, WS_BORDER,
    WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WM_APP_LOG: u32 = WM_APP + 1;
const WM_APP_DONE: u32 = WM_APP + 2;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;

const BG_DARK: COLORREF = rgb(20, 22, 28);
const CARD_DARK: COLORREF = rgb(28, 31, 40);
const CONSOLE_DARK: COLORREF = rgb(13, 15, 20);
const TEXT_WHITE: COLORREF = rgb(245, 247, 250);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// Control IDs
const ID_TAB_BASE: usize = 100;
const ID_EXE_EDIT: usize = 200;
const ID_BTN_SAVE: usize = 202;
const ID_BTN_LAUNCH: usize = 203;
const ID_BTN_PRELOAD: usize = 204;
const ID_BTN_CLEAR: usize = 205;
const ID_BTN_LOGS: usize = 206;
const ID_BTN_SETTINGS: usize = 207;
const ID_BTN_SEND_Y: usize = 208;
const ID_BTN_SEND_N: usize = 209;
const ID_CONSOLE: usize = 210;

// Combos & Checks
const ID_CB_CONSOLE: usize = 300;
const ID_CB_RES: usize = 301;
const ID_CB_DLSS: usize = 302;
const ID_CB_FPS: usize = 303;
const ID_CB_FG: usize = 304;
const ID_CB_FGTYPE: usize = 305;
const ID_CB_REFLEX: usize = 306;
const ID_CB_RT: usize = 307;
const ID_CHK_FULLSCREEN: usize = 308;
const ID_CHK_HDR: usize = 309;

const ID_CHK_PLACED_REUSE: usize = 320;
const ID_CHK_NARROW: usize = 321;
const ID_CHK_PIPE_FAST: usize = 322;
const ID_CHK_CARD_STEPS: usize = 323;
const ID_CHK_RELAY: usize = 324;
const ID_CHK_THIN: usize = 325;
const ID_CHK_TEX_NOWAIT: usize = 326;
const ID_CHK_TEX_NOCATCH: usize = 327;
const ID_CHK_NO_DEMAND: usize = 328;
const ID_CHK_JOIN_PARTS: usize = 329;
const ID_CHK_SILENT_AUDIO: usize = 330;
const ID_CHK_GAME_ACTIONS: usize = 331;
const ID_CHK_ZEN3: usize = 332;

const ID_CHK_F3_START: usize = 340;
const ID_CHK_FPS_LINE: usize = 341;
const ID_CHK_ADVISOR: usize = 342;
const ID_CB_PANEL_SEE: usize = 343;
const ID_CB_UI_PCT: usize = 344;

struct State {
    hwnd: HWND,
    tab: usize,
    bg_brush: HBRUSH,
    card_brush: HBRUSH,
    console_brush: HBRUSH,
    tab_controls: [Vec<HWND>; 4],
    console_hwnd: HWND,
    exe_hwnd: HWND,
    child_stdin: Option<ChildStdin>,
    pending_logs: Vec<String>,
}

// SAFETY: Win32 handles in State are only used on the UI thread (except `hwnd` for `PostMessageW`).
unsafe impl Send for State {}

static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();

fn state_lock() -> &'static Mutex<Option<State>> {
    STATE.get_or_init(|| Mutex::new(None))
}

fn home_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("LUCIAS_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(h);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join("lucias");
    }
    PathBuf::from(".")
}

fn settings_path() -> PathBuf {
    home_dir().join("lucias-settings.txt")
}

fn logs_dir() -> PathBuf {
    home_dir().join("logs")
}

fn default_game_exe() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join("game_scarlett_master.exe");
        if beside.exists() {
            return beside.to_string_lossy().into_owned();
        }
    }
    let fallback = Path::new(r"S:\gta\Gta6fordevelopersacces\game_scarlett_master.exe");
    if fallback.exists() {
        return fallback.to_string_lossy().into_owned();
    }
    "game_scarlett_master.exe".to_owned()
}

fn load_settings() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(settings_path()) {
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                map.insert(k.trim().to_owned(), v.trim().to_owned());
            }
        }
    }
    map
}

fn get_val<'a>(map: &'a BTreeMap<String, String>, key: &str, default: &'a str) -> &'a str {
    map.get(key).map(|s| s.as_str()).filter(|s| !s.is_empty()).unwrap_or(default)
}

fn create_ctrl(
    parent: HWND,
    inst: HINSTANCE,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HFONT,
) -> HWND {
    let c = wide(class);
    let t = wide(text);
    // SAFETY: valid parent HWND and null-terminated UTF-16 class/text.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            c.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            inst,
            std::ptr::null(),
        )
    };
    if !hwnd.is_null() && !font.is_null() {
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1) };
    }
    hwnd
}

fn add_combo(
    parent: HWND,
    inst: HINSTANCE,
    label: &str,
    items: &[&str],
    selected: &str,
    x: i32,
    y: i32,
    id: usize,
    font: HFONT,
    list: &mut Vec<HWND>,
) {
    let lbl = create_ctrl(parent, inst, "STATIC", label, 0, 0, x, y + 4, 175, 22, 0, font);
    let cb = create_ctrl(
        parent,
        inst,
        "COMBOBOX",
        "",
        (CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        0,
        x + 180,
        y,
        180,
        220,
        id,
        font,
    );
    let mut sel_idx = 0i32;
    for (i, &item) in items.iter().enumerate() {
        let w = wide(item);
        unsafe { SendMessageW(cb, CB_ADDSTRING, 0, w.as_ptr() as LPARAM) };
        if item.eq_ignore_ascii_case(selected) {
            sel_idx = i as i32;
        }
    }
    unsafe { SendMessageW(cb, CB_SETCURSEL, sel_idx as WPARAM, 0) };
    list.push(lbl);
    list.push(cb);
}

fn add_check(
    parent: HWND,
    inst: HINSTANCE,
    label: &str,
    checked: bool,
    x: i32,
    y: i32,
    w: i32,
    id: usize,
    font: HFONT,
    list: &mut Vec<HWND>,
) {
    const BS_AUTOCHECKBOX: u32 = 0x0003;
    let chk = create_ctrl(
        parent,
        inst,
        "BUTTON",
        label,
        BS_AUTOCHECKBOX | WS_TABSTOP,
        0,
        x,
        y,
        w,
        24,
        id,
        font,
    );
    unsafe { SendMessageW(chk, BM_SETCHECK, if checked { 1 } else { 0 }, 0) };
    list.push(chk);
}

fn combo_val(hwnd: HWND, id: usize, items: &[&str]) -> String {
    let ctrl = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem(hwnd, id as i32) };
    let idx = unsafe { SendMessageW(ctrl, CB_GETCURSEL, 0, 0) } as usize;
    items.get(idx).copied().unwrap_or(items[0]).to_owned()
}

fn is_checked(hwnd: HWND, id: usize) -> bool {
    let ctrl = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem(hwnd, id as i32) };
    (unsafe { SendMessageW(ctrl, BM_GETCHECK, 0, 0) }) == 1
}

fn get_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn append_console(console: HWND, line: &str) {
    let text = format!("{line}\r\n");
    let w = wide(&text);
    unsafe {
        let len = GetWindowTextLengthW(console);
        SendMessageW(console, EM_SETSEL, len as WPARAM, len as LPARAM);
        SendMessageW(console, EM_REPLACESEL, 0, w.as_ptr() as LPARAM);
    }
}

fn log_line(msg: impl Into<String>) {
    let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(st) = guard.as_mut() {
        let hwnd = st.hwnd;
        st.pending_logs.push(msg.into());
        unsafe { PostMessageW(hwnd, WM_APP_LOG, 0, 0) };
    }
}

fn save_settings(hwnd: HWND) -> BTreeMap<String, String> {
    let mut map = load_settings();
    let console = combo_val(hwnd, ID_CB_CONSOLE, &["series-s", "series-x"]);
    let res = combo_val(hwnd, ID_CB_RES, &["1080to1440", "1440", "4k"]);
    let dlss = combo_val(hwnd, ID_CB_DLSS, &["off", "dlaa", "quality", "balanced", "performance", "ultraperformance"]);
    let fps = combo_val(hwnd, ID_CB_FPS, &["30", "60", "120", "144", "165", "240", "1000"]);
    let fg = combo_val(hwnd, ID_CB_FG, &["off", "2", "3", "4", "5", "6"]);
    let fg_type = combo_val(hwnd, ID_CB_FGTYPE, &["auto", "dlss", "fsr", "fsr4"]);
    let reflex = combo_val(hwnd, ID_CB_REFLEX, &["off", "on", "boost"]);
    let rt = combo_val(hwnd, ID_CB_RT, &["off", "on"]);
    let panel_see = combo_val(hwnd, ID_CB_PANEL_SEE, &["0", "16", "25", "50", "75"]);
    let ui_pct = combo_val(hwnd, ID_CB_UI_PCT, &["75", "90", "100", "115", "130", "150", "175", "200"]);

    map.insert("LUCIAS_MENU_CONSOLE".into(), console);
    map.insert("LUCIAS_MENU_RES".into(), res);
    map.insert("LUCIAS_MENU_DLSS".into(), dlss);
    map.insert("LUCIAS_MENU_FPS".into(), fps);
    map.insert("LUCIAS_MENU_FRAMEGEN".into(), if fg == "off" { "0".into() } else { fg });
    map.insert("LUCIAS_FG_TYPE".into(), fg_type);
    map.insert("LUCIAS_REFLEX".into(), reflex);
    map.insert("LUCIAS_RT_PRESET".into(), rt);
    map.insert("LUCIAS_FULLSCREEN".into(), if is_checked(hwnd, ID_CHK_FULLSCREEN) { "1" } else { "0" }.into());
    map.insert("LUCIAS_HDR".into(), if is_checked(hwnd, ID_CHK_HDR) { "1" } else { "0" }.into());

    map.insert("LUCIAS_PLACED_REUSE".into(), if is_checked(hwnd, ID_CHK_PLACED_REUSE) { "1" } else { "0" }.into());
    map.insert("LUCIAS_NARROW_BARRIERS".into(), if is_checked(hwnd, ID_CHK_NARROW) { "all" } else { "off" }.into());
    map.insert("LUCIAS_PIPELINE_SLOW".into(), if is_checked(hwnd, ID_CHK_PIPE_FAST) { "0" } else { "1" }.into());
    map.insert("LUCIAS_CARD_STEPS".into(), if is_checked(hwnd, ID_CHK_CARD_STEPS) { "2" } else { "0" }.into());
    map.insert("LUCIAS_RELAY".into(), if is_checked(hwnd, ID_CHK_RELAY) { "2" } else { "0" }.into());
    map.insert("LUCIAS_THIN".into(), if is_checked(hwnd, ID_CHK_THIN) { "1" } else { "0" }.into());
    map.insert("LUCIAS_TEXTURE_NO_WAIT".into(), if is_checked(hwnd, ID_CHK_TEX_NOWAIT) { "1" } else { "0" }.into());
    map.insert("LUCIAS_TEXTURE_CATCHUP".into(), if is_checked(hwnd, ID_CHK_TEX_NOCATCH) { "0" } else { "1" }.into());
    map.insert("LUCIAS_LEVELS_ON_DEMAND".into(), if is_checked(hwnd, ID_CHK_NO_DEMAND) { "0" } else { "1" }.into());
    map.insert("LUCIAS_JOIN_PARTS".into(), if is_checked(hwnd, ID_CHK_JOIN_PARTS) { "8" } else { "1" }.into());
    map.insert("LUCIAS_SILENT_AUDIO".into(), if is_checked(hwnd, ID_CHK_SILENT_AUDIO) { "1" } else { "0" }.into());
    map.insert("LUCIAS_GAME_ACTIONS".into(), if is_checked(hwnd, ID_CHK_GAME_ACTIONS) { "1" } else { "0" }.into());
    map.insert(LAUNCH_ZEN3.into(), if is_checked(hwnd, ID_CHK_ZEN3) { "1" } else { "0" }.into());

    map.insert("LUCIAS_PANEL".into(), if is_checked(hwnd, ID_CHK_F3_START) { "1" } else { "0" }.into());
    map.insert("LUCIAS_FPS_LINE".into(), if is_checked(hwnd, ID_CHK_FPS_LINE) { "1" } else { "0" }.into());
    map.insert("LUCIAS_ADVISOR".into(), if is_checked(hwnd, ID_CHK_ADVISOR) { "1" } else { "0" }.into());
    map.insert("LUCIAS_PANEL_SEE".into(), panel_see);
    map.insert("LUCIAS_UI_PCT".into(), ui_pct);

    let dir = home_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut out = String::new();
    for (k, v) in &map {
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    match std::fs::write(settings_path(), out) {
        Ok(()) => log_line(format!("Saved settings to {}", settings_path().display())),
        Err(e) => log_line(format!("Failed to save settings: {e}")),
    }
    map
}

/// The launcher's setting for starting the game with the build made for Ryzen 5000
/// (`scriptsuild-zen3.ps1`: `-C target-cpu=znver3`), `lucias-zen3.exe` beside this one.
const LAUNCH_ZEN3: &str = "LUCIAS_LAUNCH_ZEN3";

/// The program the game is started with: `lucias-zen3.exe` beside this one when the setting
/// asks for it, the file is there and this processor runs its instructions (Zen 3's: AVX2,
/// BMI2, FMA, VAES, VPCLMULQDQ; an older one would stop at its first such instruction); else
/// this one, and the launcher's console says why.
fn game_exe(this: &Path) -> PathBuf {
    let asked = std::fs::read_to_string(settings_path())
        .unwrap_or_default()
        .lines()
        .any(|l| l.trim() == format!("{LAUNCH_ZEN3}=1"));
    if !asked {
        return this.to_path_buf();
    }
    let zen3 = this.with_file_name("lucias-zen3.exe");
    if !zen3.is_file() {
        log_line(format!("Ryzen 5000 build asked, but {} is not there (scripts/build-zen3.ps1 makes it): the plain build starts.", zen3.display()));
        return this.to_path_buf();
    }
    let runs = std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("bmi2")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("vaes")
        && std::arch::is_x86_feature_detected!("vpclmulqdq");
    if !runs {
        log_line("Ryzen 5000 build asked, but this processor lacks its instructions: the plain build starts.");
        return this.to_path_buf();
    }
    log_line("Starting the Ryzen 5000 build (lucias-zen3.exe).");
    zen3
}

fn spawn_embedded(args: Vec<String>) {
    let Ok(this) = std::env::current_exe() else {
        log_line("Error: could not resolve current lucias.exe path");
        return;
    };
    let exe = game_exe(&this);
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    log_line(format!("> {} {}", exe.display(), args.join(" ")));
    let child = Command::new(&exe)
        .args(&args)
        .current_dir(&dir)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child: Child = match child {
        Ok(c) => c,
        Err(e) => {
            log_line(format!("Failed to start: {e}"));
            return;
        }
    };
    let stdin = child.stdin.take();
    if let Ok(mut guard) = state_lock().lock()
        && let Some(st) = guard.as_mut()
    {
        st.child_stdin = stdin;
    }
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                log_line(line);
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                log_line(line);
            }
        });
    }
    std::thread::spawn(move || {
        let status = child.wait();
        if let Ok(mut guard) = state_lock().lock()
            && let Some(st) = guard.as_mut()
        {
            st.child_stdin = None;
            let hwnd = st.hwnd;
            st.pending_logs.push(format!("[process exited: {:?}]", status.map(|s| s.code())));
            unsafe { PostMessageW(hwnd, WM_APP_DONE, 0, 0) };
        }
    });
}

fn switch_tab(tab: usize) {
    let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Some(st) = guard.as_mut() else { return };
    st.tab = tab;
    for (i, ctrls) in st.tab_controls.iter().enumerate() {
        let cmd = if i == tab { SW_SHOW } else { SW_HIDE };
        for &h in ctrls {
            unsafe { ShowWindow(h, cmd) };
        }
    }
    unsafe { InvalidateRect(st.hwnd, std::ptr::null(), 1) };
}

fn send_stdin(text: &str) {
    let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(st) = guard.as_mut()
        && let Some(stdin) = st.child_stdin.as_mut()
    {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.flush();
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
            let make_font = |px: i32, bold: bool, name: &str| -> HFONT {
                let w = wide(name);
                unsafe {
                    CreateFontW(
                        px,
                        0,
                        0,
                        0,
                        if bold { 700 } else { 400 },
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        4,
                        0,
                        w.as_ptr(),
                    )
                }
            };
            let ui_font = make_font(-15, false, "Segoe UI");
            let title_font = make_font(-22, true, "Segoe UI");
            let mono_font = make_font(-13, false, "Consolas");
            let bg_brush = unsafe { CreateSolidBrush(BG_DARK) };
            let card_brush = unsafe { CreateSolidBrush(CARD_DARK) };
            let console_brush = unsafe { CreateSolidBrush(CONSOLE_DARK) };

            let _title = create_ctrl(hwnd, inst, "STATIC", "LUCIAS", 0, 0, 24, 16, 200, 28, 0, title_font);
            let _sub = create_ctrl(
                hwnd,
                inst,
                "STATIC",
                "F1 Settings  |  F3 Stats HUD  |  F4 Mod Menu",
                0,
                0,
                24,
                44,
                560,
                20,
                0,
                ui_font,
            );

            let tab_names = ["Display & DLSS", "Anti-Stutter & FPS", "F3 HUD & Overlay", "Shaders & Tools"];
            for (i, name) in tab_names.iter().enumerate() {
                create_ctrl(
                    hwnd,
                    inst,
                    "BUTTON",
                    name,
                    WS_TABSTOP,
                    0,
                    24 + i as i32 * 168,
                    78,
                    160,
                    32,
                    ID_TAB_BASE + i,
                    ui_font,
                );
            }

            let cfg = load_settings();
            let mut t0 = Vec::new();
            add_combo(hwnd, inst, "Console Profile", &["series-s", "series-x"], get_val(&cfg, "LUCIAS_MENU_CONSOLE", "series-s"), 36, 132, ID_CB_CONSOLE, ui_font, &mut t0);
            add_combo(hwnd, inst, "Resolution", &["1080to1440", "1440", "4k"], get_val(&cfg, "LUCIAS_MENU_RES", "1080to1440"), 450, 132, ID_CB_RES, ui_font, &mut t0);
            add_combo(hwnd, inst, "DLSS Mode", &["off", "dlaa", "quality", "balanced", "performance", "ultraperformance"], get_val(&cfg, "LUCIAS_MENU_DLSS", "quality"), 36, 172, ID_CB_DLSS, ui_font, &mut t0);
            add_combo(hwnd, inst, "FPS Cap", &["30", "60", "120", "144", "165", "240", "1000"], get_val(&cfg, "LUCIAS_MENU_FPS", "1000"), 450, 172, ID_CB_FPS, ui_font, &mut t0);
            let fg_raw = get_val(&cfg, "LUCIAS_MENU_FRAMEGEN", "0");
            let fg_sel = if fg_raw == "0" || fg_raw == "off" { "off" } else { fg_raw };
            add_combo(hwnd, inst, "Frame Generation", &["off", "2", "3", "4", "5", "6"], fg_sel, 36, 212, ID_CB_FG, ui_font, &mut t0);
            add_combo(hwnd, inst, "FG Type", &["auto", "dlss", "fsr", "fsr4"], get_val(&cfg, "LUCIAS_FG_TYPE", "auto"), 450, 212, ID_CB_FGTYPE, ui_font, &mut t0);
            add_combo(hwnd, inst, "NVIDIA Reflex", &["off", "on", "boost"], get_val(&cfg, "LUCIAS_REFLEX", "off"), 36, 252, ID_CB_REFLEX, ui_font, &mut t0);
            add_combo(hwnd, inst, "Ray Tracing", &["off", "on"], get_val(&cfg, "LUCIAS_RT_PRESET", "off"), 450, 252, ID_CB_RT, ui_font, &mut t0);
            add_check(hwnd, inst, "Fullscreen (LUCIAS_FULLSCREEN)", get_val(&cfg, "LUCIAS_FULLSCREEN", "1") == "1", 36, 294, 340, ID_CHK_FULLSCREEN, ui_font, &mut t0);
            add_check(hwnd, inst, "HDR Output (LUCIAS_HDR)", get_val(&cfg, "LUCIAS_HDR", "0") == "1", 450, 294, 340, ID_CHK_HDR, ui_font, &mut t0);

            let mut t1 = Vec::new();
            add_check(hwnd, inst, "Placed Buffer Reuse (LUCIAS_PLACED_REUSE=1)", get_val(&cfg, "LUCIAS_PLACED_REUSE", "1") == "1", 36, 132, 390, ID_CHK_PLACED_REUSE, ui_font, &mut t1);
            add_check(hwnd, inst, "Narrow Barriers (LUCIAS_NARROW_BARRIERS=all)", get_val(&cfg, "LUCIAS_NARROW_BARRIERS", "all") != "off", 36, 162, 390, ID_CHK_NARROW, ui_font, &mut t1);
            add_check(hwnd, inst, "Fast Pipeline Workers (LUCIAS_PIPELINE_SLOW=0)", get_val(&cfg, "LUCIAS_PIPELINE_SLOW", "0") == "0", 36, 192, 390, ID_CHK_PIPE_FAST, ui_font, &mut t1);
            add_check(hwnd, inst, "Card Steps On GPU (LUCIAS_CARD_STEPS=2)", get_val(&cfg, "LUCIAS_CARD_STEPS", "2") == "2", 36, 222, 390, ID_CHK_CARD_STEPS, ui_font, &mut t1);
            add_check(hwnd, inst, "Async GPU Relay (LUCIAS_RELAY=2)", get_val(&cfg, "LUCIAS_RELAY", "2") == "2", 36, 252, 390, ID_CHK_RELAY, ui_font, &mut t1);
            add_check(hwnd, inst, "Parallel List Translation (LUCIAS_THIN=1)", get_val(&cfg, "LUCIAS_THIN", "1") == "1", 36, 282, 390, ID_CHK_THIN, ui_font, &mut t1);

            add_check(hwnd, inst, "Texture No-Wait (LUCIAS_TEXTURE_NO_WAIT=1)", get_val(&cfg, "LUCIAS_TEXTURE_NO_WAIT", "1") == "1", 450, 132, 390, ID_CHK_TEX_NOWAIT, ui_font, &mut t1);
            add_check(hwnd, inst, "Disable Texture Catchup (LUCIAS_TEXTURE_CATCHUP=0)", get_val(&cfg, "LUCIAS_TEXTURE_CATCHUP", "0") == "0", 450, 162, 390, ID_CHK_TEX_NOCATCH, ui_font, &mut t1);
            add_check(hwnd, inst, "Disable Levels On Demand (LUCIAS_LEVELS_ON_DEMAND=0)", get_val(&cfg, "LUCIAS_LEVELS_ON_DEMAND", "0") == "0", 450, 192, 390, ID_CHK_NO_DEMAND, ui_font, &mut t1);
            add_check(hwnd, inst, "Join Submissions (LUCIAS_JOIN_PARTS=8)", get_val(&cfg, "LUCIAS_JOIN_PARTS", "8") == "8", 450, 222, 390, ID_CHK_JOIN_PARTS, ui_font, &mut t1);
            add_check(hwnd, inst, "Silent Audio Fallback (LUCIAS_SILENT_AUDIO=1)", get_val(&cfg, "LUCIAS_SILENT_AUDIO", "1") == "1", 450, 252, 390, ID_CHK_SILENT_AUDIO, ui_font, &mut t1);
            add_check(hwnd, inst, "F4 Mod Menu & Cheats (LUCIAS_GAME_ACTIONS=1)", get_val(&cfg, "LUCIAS_GAME_ACTIONS", "1") == "1", 450, 282, 390, ID_CHK_GAME_ACTIONS, ui_font, &mut t1);
            add_check(hwnd, inst, "Ryzen 5000 Optimized Build (lucias-zen3.exe)", get_val(&cfg, LAUNCH_ZEN3, "0") == "1", 36, 312, 390, ID_CHK_ZEN3, ui_font, &mut t1);

            let mut t2 = Vec::new();
            add_check(hwnd, inst, "Show F3 Stats Panel on Start (LUCIAS_PANEL=1)", get_val(&cfg, "LUCIAS_PANEL", "0") == "1", 36, 132, 420, ID_CHK_F3_START, ui_font, &mut t2);
            add_check(hwnd, inst, "Show Corner FPS Pill (LUCIAS_FPS_LINE=1)", get_val(&cfg, "LUCIAS_FPS_LINE", "1") == "1", 36, 164, 420, ID_CHK_FPS_LINE, ui_font, &mut t2);
            add_check(hwnd, inst, "Show F2 Performance Advisor (LUCIAS_ADVISOR=1)", get_val(&cfg, "LUCIAS_ADVISOR", "0") == "1", 36, 196, 420, ID_CHK_ADVISOR, ui_font, &mut t2);
            add_combo(hwnd, inst, "Glass Transparency %", &["0", "16", "25", "50", "75"], get_val(&cfg, "LUCIAS_PANEL_SEE", "16"), 36, 234, ID_CB_PANEL_SEE, ui_font, &mut t2);
            add_combo(hwnd, inst, "UI Scale %", &["75", "90", "100", "115", "130", "150", "175", "200"], get_val(&cfg, "LUCIAS_UI_PCT", "100"), 450, 234, ID_CB_UI_PCT, ui_font, &mut t2);

            let mut t3 = Vec::new();
            t3.push(create_ctrl(hwnd, inst, "BUTTON", "Preload Shaders (lucias preload)", WS_TABSTOP, 0, 36, 140, 250, 36, ID_BTN_PRELOAD, ui_font));
            t3.push(create_ctrl(hwnd, inst, "BUTTON", "Clear Shader Cache", WS_TABSTOP, 0, 300, 140, 180, 36, ID_BTN_CLEAR, ui_font));
            t3.push(create_ctrl(hwnd, inst, "BUTTON", "Open Logs Folder", WS_TABSTOP, 0, 494, 140, 160, 36, ID_BTN_LOGS, ui_font));
            t3.push(create_ctrl(hwnd, inst, "BUTTON", "Open Settings File", WS_TABSTOP, 0, 668, 140, 160, 36, ID_BTN_SETTINGS, ui_font));

            // Game EXE bar + Action buttons
            let _exe_lbl = create_ctrl(hwnd, inst, "STATIC", "Game EXE:", 0, 0, 24, 338, 80, 22, 0, ui_font);
            let exe_hwnd = create_ctrl(hwnd, inst, "EDIT", &default_game_exe(), (ES_AUTOHSCROLL as u32) | WS_BORDER | WS_TABSTOP, 0, 108, 334, 440, 28, ID_EXE_EDIT, ui_font);
            let _save_btn = create_ctrl(hwnd, inst, "BUTTON", "Save Settings", WS_TABSTOP, 0, 560, 332, 135, 32, ID_BTN_SAVE, ui_font);
            let _launch_btn = create_ctrl(hwnd, inst, "BUTTON", "Launch Lucias", WS_TABSTOP, 0, 706, 332, 160, 32, ID_BTN_LAUNCH, ui_font);

            // Embedded Console
            let _con_lbl = create_ctrl(hwnd, inst, "STATIC", "Embedded Console:", 0, 0, 24, 376, 150, 20, 0, ui_font);
            let _btn_y = create_ctrl(hwnd, inst, "BUTTON", "Send Y", WS_TABSTOP, 0, 720, 372, 68, 24, ID_BTN_SEND_Y, ui_font);
            let _btn_n = create_ctrl(hwnd, inst, "BUTTON", "Send N", WS_TABSTOP, 0, 798, 372, 68, 24, ID_BTN_SEND_N, ui_font);
            let console_hwnd = create_ctrl(
                hwnd,
                inst,
                "EDIT",
                "",
                ((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32) | WS_VSCROLL | WS_BORDER,
                WS_EX_CLIENTEDGE,
                24,
                402,
                842,
                258,
                ID_CONSOLE,
                mono_font,
            );

            *state_lock().lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
                hwnd,
                tab: 0,
                bg_brush,
                card_brush,
                console_brush,
                tab_controls: [t0, t1, t2, t3],
                console_hwnd,
                exe_hwnd,
                child_stdin: None,
                pending_logs: Vec::new(),
            });
            switch_tab(0);
            append_console(console_hwnd, "Lucias Launcher ready. Settings sync with F1 via lucias-settings.txt.");
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            if let Ok(guard) = state_lock().lock()
                && let Some(st) = guard.as_ref()
            {
                let ctrl = lparam as HWND;
                unsafe {
                    if ctrl == st.console_hwnd {
                        SetTextColor(hdc, TEXT_WHITE);
                        SetBkColor(hdc, CONSOLE_DARK);
                        return st.console_brush as LRESULT;
                    }
                    SetTextColor(hdc, TEXT_WHITE);
                    SetBkColor(hdc, BG_DARK);
                }
                return st.bg_brush as LRESULT;
            }
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            if let Ok(guard) = state_lock().lock()
                && let Some(st) = guard.as_ref()
            {
                let ctrl = lparam as HWND;
                unsafe {
                    SetTextColor(hdc, TEXT_WHITE);
                    if ctrl == st.console_hwnd {
                        SetBkColor(hdc, CONSOLE_DARK);
                        return st.console_brush as LRESULT;
                    }
                    SetBkColor(hdc, CARD_DARK);
                }
                return st.card_brush as LRESULT;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as usize;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            if (ID_TAB_BASE..ID_TAB_BASE + 4).contains(&id) && code == BN_CLICKED {
                switch_tab(id - ID_TAB_BASE);
                return 0;
            }
            if code == BN_CLICKED {
                match id {
                    ID_BTN_SAVE => {
                        save_settings(hwnd);
                    }
                    ID_BTN_LAUNCH => {
                        let map = save_settings(hwnd);
                        let exe_text = {
                            let guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                            guard.as_ref().map(|s| get_text(s.exe_hwnd)).unwrap_or_default()
                        };
                        let mut args = vec!["play".to_owned(), exe_text];
                        if get_val(&map, "LUCIAS_MENU_CONSOLE", "series-s") == "series-s" {
                            args.push("--series-s".into());
                        }
                        args.extend([
                            "--res".into(), get_val(&map, "LUCIAS_MENU_RES", "1080to1440").into(),
                            "--dlss".into(), get_val(&map, "LUCIAS_MENU_DLSS", "quality").into(),
                            "--fps".into(), get_val(&map, "LUCIAS_MENU_FPS", "1000").into(),
                            "--fg-type".into(), get_val(&map, "LUCIAS_FG_TYPE", "auto").into(),
                            "--reflex".into(), get_val(&map, "LUCIAS_REFLEX", "off").into(),
                        ]);
                        let fg = get_val(&map, "LUCIAS_MENU_FRAMEGEN", "0");
                        if fg != "0" && fg != "off" {
                            args.push("--framegen".into());
                            args.push(fg.into());
                        } else {
                            args.push("--no-framegen-ready".into());
                        }
                        spawn_embedded(args);
                    }
                    ID_BTN_PRELOAD => {
                        save_settings(hwnd);
                        let exe_text = {
                            let guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                            guard.as_ref().map(|s| get_text(s.exe_hwnd)).unwrap_or_default()
                        };
                        let dir = Path::new(&exe_text)
                            .parent()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|| ".".into());
                        spawn_embedded(vec!["preload".into(), dir, "--all".into()]);
                    }
                    ID_BTN_CLEAR => {
                        spawn_embedded(vec!["clear-shaders".into()]);
                    }
                    ID_BTN_LOGS => {
                        let dir = logs_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = Command::new("explorer.exe").arg(dir).spawn();
                    }
                    ID_BTN_SETTINGS => {
                        save_settings(hwnd);
                        let _ = Command::new("notepad.exe").arg(settings_path()).spawn();
                    }
                    ID_BTN_SEND_Y => {
                        log_line("> [sent: y]");
                        send_stdin("y\n");
                    }
                    ID_BTN_SEND_N => {
                        log_line("> [sent: n]");
                        send_stdin("n\n");
                    }
                    _ => {}
                }
            }
            let _ = CBN_SELCHANGE;
            0
        }
        WM_APP_LOG | WM_APP_DONE => {
            let (console, lines) = {
                let mut guard = state_lock().lock().unwrap_or_else(|e| e.into_inner());
                if let Some(st) = guard.as_mut() {
                    (st.console_hwnd, std::mem::take(&mut st.pending_logs))
                } else {
                    (std::ptr::null_mut(), Vec::new())
                }
            };
            if !console.is_null() {
                for line in lines {
                    append_console(console, &line);
                }
            }
            0
        }
        WM_CLOSE => {
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub(crate) fn run() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(std::ptr::null());
        let cls = wide("LuciasLauncherWnd");
        let bg_brush = CreateSolidBrush(BG_DARK);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);
        let title = wide("Lucias Launcher");
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            906,
            715,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            anyhow::bail!("CreateWindowExW failed for Lucias Launcher");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
