mod bepinex_cfg;
mod discord_presence;
mod diomedes;
mod downloader;
mod event_config;
mod google_oauth;
mod installer;
mod lcstats_autosheet;
mod logger;
mod macos_runtime;
#[cfg(any(target_os = "macos", test))]
mod macos_steam;
#[cfg(target_os = "macos")]
mod macos_wine_install;
mod mod_config;
mod mod_files;
mod android_mod_support;
use mod_files::set_mod_files_old_suffix;
mod mods;
mod progress;
mod release_channel;
#[cfg(test)]
mod runtime_operation;
mod storage;
mod thunderstore;
mod util;
mod variable;
mod zip_utils;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, ShortcutState};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut};

#[cfg(target_os = "windows")]
use std::ffi::CString;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::{OsStrExt, OsStringExt};
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW,
    Thread32First, Thread32Next, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateRemoteThread, OpenEventW,
    OpenProcess, OpenThread, QueryFullProcessImageNameW, ResumeThread, SetEvent,
    WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE, PROCESS_CREATE_THREAD,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION,
    PROCESS_VM_READ, PROCESS_VM_WRITE, THREAD_SUSPEND_RESUME,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
#[cfg(target_os = "windows")]
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
#[cfg(target_os = "windows")]
use winreg::RegKey;

use crate::bepinex_cfg::read_manifest;
use crate::progress::{TaskErrorPayload, TaskProgressPayload};
use crate::util::has_legacy_complete_files;
use crate::{
    mod_config::ModsConfig,
    progress::{TaskFinishedPayload, TaskUpdatableProgressPayload},
};

const INSTALL_COMPLETE_MARKER: &str = ".hq_install_complete";
const DISABLEMOD_FILE_VERSION: u32 = 7;
const GAME_OVERLAY_WINDOW_LABEL: &str = "game-overlay";
const GAME_OVERLAY_WINDOW_TITLE: &str = "HQ Overlay - OBS Capture";
const GAME_OVERLAY_OPEN_HINT_FOCUS_DELAY: std::time::Duration = std::time::Duration::from_secs(3);
const GAME_OVERLAY_OPEN_HINT_DURATION_MS: u64 = 10_000;
const GAME_OVERLAY_MONITOR_INTERVAL_DEFAULT_MS: u64 = 1_000;
const GAME_OVERLAY_MONITOR_INTERVAL_MIN_MS: u64 = 500;
const GAME_OVERLAY_MONITOR_INTERVAL_MAX_MS: u64 = 5_000;
#[cfg(target_os = "windows")]
const GAME_OVERLAY_INPUT_POLL_INTERVAL_MS: u64 = 8;
#[cfg(target_os = "windows")]
const GAME_OVERLAY_INPUT_IDLE_INTERVAL_MS: u64 = 100;
const GAME_OVERLAY_NATIVE_BACKEND_MIGRATION_VERSION: u32 = 1;
const NATIVE_OVERLAY_RELEASE_MANIFEST_URL: &str =
    "https://github.com/P-Asta/hq-overlay/releases/latest/download/latest.json";
const NATIVE_OVERLAY_RELEASE_DOWNLOAD_BASE_URL: &str =
    "https://github.com/P-Asta/hq-overlay/releases/download";
const NATIVE_OVERLAY_RELEASE_MANIFEST_MAX_DOWNLOAD_BYTES: u64 = 64 * 1024;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const NATIVE_OVERLAY_MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(any(target_os = "windows", target_os = "linux"))]
// Injection starts while Unity's main thread is still suspended. On real
// launches the first D3D11 Present can arrive well after the DLL has installed
// its DXGI hooks, so the ready window must cover game startup as well as
// WebView2 creation and the frontend/module handshake.
const NATIVE_OVERLAY_READY_TIMEOUT_MS: u32 = 60_000;
#[cfg(target_os = "windows")]
const VK_CONTROL_KEY: i32 = 0x11;
#[cfg(target_os = "windows")]
const VK_SHIFT_KEY: i32 = 0x10;
#[cfg(target_os = "windows")]
const VK_TAB_KEY: i32 = 0x09;
#[cfg(target_os = "windows")]
const VK_ALT_KEY: i32 = 0x12;
#[cfg(target_os = "windows")]
const VK_LEFT_KEY: i32 = 0x25;
#[cfg(target_os = "windows")]
const VK_UP_KEY: i32 = 0x26;
#[cfg(target_os = "windows")]
const VK_RIGHT_KEY: i32 = 0x27;
#[cfg(target_os = "windows")]
const VK_DOWN_KEY: i32 = 0x28;
#[cfg(target_os = "windows")]
const VK_LWIN_KEY: i32 = 0x5B;
#[cfg(target_os = "windows")]
const VK_RWIN_KEY: i32 = 0x5C;

#[cfg(any(target_os = "windows", target_os = "linux"))]
static NATIVE_OVERLAY_INSTALL_LOCK: Mutex<()> = Mutex::new(());

fn manifest_state_has_version(app: &tauri::AppHandle, version: u32) -> bool {
    let Ok(app_data) = app.path().app_data_dir() else {
        return false;
    };
    let path = app_data.join("config").join("manifest_state.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    value
        .get("depot_manifests")
        .and_then(|v| v.get(version.to_string()))
        .is_some()
}

fn is_complete_version_dir(app: &tauri::AppHandle, version: u32, path: &Path) -> bool {
    path.join(INSTALL_COMPLETE_MARKER).is_file()
        || (manifest_state_has_version(app, version) && has_legacy_complete_files(path))
}

fn preset_tags_for_name(preset: &str) -> Vec<String> {
    let p = preset.trim().to_lowercase();
    match p.as_str() {
        "brutal" | "bc" => vec!["Brutal".to_string()],
        "brutal_smhq" | "bcsmhq" | "brutal-smhq" => {
            vec!["Brutal".to_string(), "SMHQ".to_string()]
        }
        "brutal_eclipsed" | "brutal-eclipsed" => {
            vec!["Brutal".to_string(), "Eclipsed".to_string()]
        }
        "wesley" | "wesley's" | "wesleys" => vec!["Wesley".to_string()],
        "wesley_eclipsed" | "wesleys_eclipsed" | "wesley-eclipsed" | "wesleys-eclipsed" => {
            vec!["Wesley".to_string(), "Eclipsed".to_string()]
        }
        "smhq" => vec!["SMHQ".to_string()],
        "eclipsed" | "eclipsed_hq" | "eclipsed-hq" => vec!["Eclipsed".to_string()],
        "c_moons" | "cmoons" | "c.moons" => vec!["C.Moons".to_string()],
        "c_moons_eclipsed" | "cmoons_eclipsed" | "c.moons_eclipsed" | "c-moons-eclipsed" => {
            vec!["C.Moons".to_string(), "Eclipsed".to_string()]
        }
        "c_moons_smhq" | "cmoons_smhq" | "c.moons_smhq" | "c-moons-smhq" => {
            vec!["C.Moons".to_string(), "SMHQ".to_string()]
        }
        "wesley_smhq" | "wesleys_smhq" | "wesley-smhq" | "wesleys-smhq" => {
            vec!["Wesley".to_string(), "SMHQ".to_string()]
        }
        _ => vec![],
    }
}

fn preset_and_practice_for_run_mode(run_mode: &str) -> (String, bool) {
    let mode = run_mode.trim().to_lowercase();
    match mode.as_str() {
        "practice" => ("hq".to_string(), true),
        "brutal" => ("brutal".to_string(), false),
        "brutal_smhq" => ("brutal_smhq".to_string(), false),
        "brutal_eclipsed" => ("brutal_eclipsed".to_string(), false),
        "brutal_practice" => ("brutal".to_string(), true),
        "wesley" => ("wesley".to_string(), false),
        "wesley_practice" => ("wesley".to_string(), true),
        "wesley_smhq" => ("wesley_smhq".to_string(), false),
        "wesley_eclipsed" => ("wesley_eclipsed".to_string(), false),
        "smhq" => ("smhq".to_string(), false),
        "diomedes" => ("diomedes".to_string(), false),
        "eclipsed_hq" => ("eclipsed_hq".to_string(), false),
        "c_moons" => ("c_moons".to_string(), false),
        "c_moons_practice" => ("c_moons".to_string(), true),
        "c_moons_eclipsed" => ("c_moons_eclipsed".to_string(), false),
        "c_moons_smhq" => ("c_moons_smhq".to_string(), false),
        "lcf" => ("lcf".to_string(), false),
        _ => ("hq".to_string(), false),
    }
}

use android_mod_support::is_run_mode_tag;

fn mod_has_run_mode_affinity(spec: &mod_config::ModEntry) -> bool {
    (spec.dev.eq_ignore_ascii_case("asta") && spec.name.eq_ignore_ascii_case("lcf"))
        || spec.tags.iter().any(|tag| is_run_mode_tag(tag))
        || spec.tag_constraints.keys().any(|tag| is_run_mode_tag(tag))
}

fn is_eclipsed_hq_preset(preset: &str) -> bool {
    let p = preset.trim().to_lowercase();
    matches!(p.as_str(), "eclipsed" | "eclipsed_hq" | "eclipsed-hq")
}

fn is_eclipsed_hq_optional_mod(dev: &str, name: &str) -> bool {
    dev.eq_ignore_ascii_case("SlushyRH") && name.eq_ignore_ascii_case("FreeeeeeMoooooons")
}

fn allow_eclipsed_hq_optional_mods(preset: &str, forced_disabled_ids: &mut Vec<(String, String)>) {
    if !is_eclipsed_hq_preset(preset) {
        return;
    }

    forced_disabled_ids.retain(|(dev, name)| !is_eclipsed_hq_optional_mod(dev, name));
}

fn is_lcf_preset(preset: &str) -> bool {
    preset.trim().eq_ignore_ascii_case("lcf")
}

/// Switch groups whose every member is turned off in an LCF run.
const LCF_DISABLED_SWITCH_GROUPS: [&str; 2] = ["scrap-selling", "save-ui"];

/// Individual mods turned off in an LCF run (in addition to the switch groups above).
const LCF_DISABLED_MODS: [(&str, &str); 3] = [
    ("HQHQTeam", "HQoL"),
    ("asta", "Replay"),
    ("HQHQTeam", "VLog"),
];

/// Mods that must be disabled while running the LCF preset.
async fn lcf_forced_disabled_ids(
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    let mut ids: Vec<(String, String)> = LCF_DISABLED_MODS
        .iter()
        .map(|(dev, name)| (dev.to_string(), name.to_string()))
        .collect();
    let mut seen: HashSet<String> = ids
        .iter()
        .map(|(dev, name)| normalize_mod_key(dev, name))
        .collect();

    let client = reqwest::Client::new();
    let (_remote_manifest_version, mods_cfg, _chain_config, _manifests, _preset_tag_constraints) =
        ModsConfig::fetch_manifest_with_cancel(&client, cancel).await?;
    for m in mods_cfg.mods {
        let in_group = m.switch_group.as_deref().is_some_and(|group| {
            LCF_DISABLED_SWITCH_GROUPS
                .iter()
                .any(|g| group.trim().eq_ignore_ascii_case(g))
        });
        if in_group && seen.insert(normalize_mod_key(&m.dev, &m.name)) {
            ids.push((m.dev, m.name));
        }
    }
    Ok(ids)
}

fn is_wesley_base_run(tags: &[String], practice: bool) -> bool {
    !practice
        && tags.iter().any(|t| t.eq_ignore_ascii_case("wesley"))
        && !tags.iter().any(|t| t.eq_ignore_ascii_case("smhq"))
}

const HQOL_DONT_STORE_CFG_FILES: [&str; 2] = ["OreoM.HQoL.72.cfg", "OreoM.HQoL.73.cfg"];

const WESLEY_HQOL_DONT_STORE_ITEMS: [&str; 18] = [
    "Royal apparatus",
    "Bloody apparatus",
    "Cosmic apparatus",
    "Atlantica videotape",
    "Acidir videotape",
    "Asteroid-13 videotape",
    "Junic videotape",
    "Hyx videotape",
    "Floppy disk",
    "Infernis videotape",
    "Etern videotape",
    "Empra videotape",
    "Filitrios videotape",
    "Motra videotape",
    "Hyve videotape",
    "Utril videotape",
    "Gratar videotape",
    "Gloom videotape",
];

const LETHAL_COMPANY_STEAM_APP_ID: &str = "1966720";

#[cfg(target_os = "windows")]
fn inject_dll_into_process(pid: u32, dll_path: &std::path::Path) -> Result<(), String> {
    use std::ptr::{null, null_mut};

    let dll_path = dll_path.to_str().ok_or_else(|| {
        format!(
            "dll path contains non-utf8 characters: {}",
            dll_path.display()
        )
    })?;
    let dll_path_cstr = CString::new(dll_path)
        .map_err(|_| format!("dll path contains interior NUL: {dll_path}"))?;
    let process = unsafe {
        OpenProcess(
            PROCESS_CREATE_THREAD
                | PROCESS_QUERY_INFORMATION
                | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE
                | PROCESS_VM_READ,
            0,
            pid,
        )
    };
    if process.is_null() {
        return Err(format!(
            "failed to open process {pid} for injection (Win32 error {})",
            unsafe { GetLastError() }
        ));
    }

    let result = (|| {
        let alloc_size = dll_path_cstr.as_bytes_with_nul().len();
        let remote_memory = unsafe {
            VirtualAllocEx(
                process,
                null_mut(),
                alloc_size,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if remote_memory.is_null() {
            return Err(format!(
                "failed to allocate remote memory for injection (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }

        let write_ok = unsafe {
            WriteProcessMemory(
                process,
                remote_memory,
                dll_path_cstr.as_ptr().cast(),
                alloc_size,
                null_mut(),
            )
        };
        if write_ok == 0 {
            unsafe {
                VirtualFreeEx(process, remote_memory, 0, MEM_RELEASE);
            }
            return Err(format!(
                "failed to write DLL path into target process (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }

        let kernel32 = unsafe { GetModuleHandleA(c"kernel32.dll".as_ptr().cast()) };
        if kernel32.is_null() {
            unsafe {
                VirtualFreeEx(process, remote_memory, 0, MEM_RELEASE);
            }
            return Err(format!(
                "failed to resolve kernel32.dll handle (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }

        let Some(load_library) =
            (unsafe { GetProcAddress(kernel32, c"LoadLibraryA".as_ptr().cast()) })
        else {
            unsafe {
                VirtualFreeEx(process, remote_memory, 0, MEM_RELEASE);
            }
            return Err(format!(
                "failed to resolve LoadLibraryA (Win32 error {})",
                unsafe { GetLastError() }
            ));
        };

        let remote_thread = unsafe {
            CreateRemoteThread(
                process,
                null(),
                0,
                Some(std::mem::transmute(load_library)),
                remote_memory,
                0,
                null_mut(),
            )
        };
        if remote_thread.is_null() {
            unsafe {
                VirtualFreeEx(process, remote_memory, 0, MEM_RELEASE);
            }
            return Err(format!(
                "failed to create remote thread for injection (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }

        unsafe {
            WaitForSingleObject(remote_thread, INFINITE);
            CloseHandle(remote_thread);
            VirtualFreeEx(process, remote_memory, 0, MEM_RELEASE);
        }
        Ok(())
    })();

    unsafe {
        CloseHandle(process);
    }
    result
}

#[cfg(not(target_os = "windows"))]
fn inject_dll_into_process(_pid: u32, _dll_path: &std::path::Path) -> Result<(), String> {
    Err("DLL injection is only supported on Windows".to_string())
}

/// Resolve the `hq_overlay.dll` to inject. On Linux the same Windows DLL that
/// the Windows path downloads is reused, so we mirror the Windows install
/// machinery: ensure `<app_data>/hq_overlay.dll` exists (and auto-install when
/// missing), then validate it.
#[cfg(target_os = "linux")]
fn resolve_native_overlay_dll_linux(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let install_guard = NATIVE_OVERLAY_INSTALL_LOCK
        .lock()
        .map_err(|_| "native overlay install lock poisoned".to_string())?;
    let destination = installed_native_overlay_dll_path(app)?;
    let install_reason = if !destination.is_file() {
        Some("missing".to_string())
    } else {
        validate_x64_pe_dll(&destination)
            .err()
            .map(|error| format!("invalid ({error})"))
    };

    if let Some(reason) = install_reason {
        // Prefer the bundled copy over a network download so the overlay works
        // offline and on first launch without connectivity.
        if stage_bundled_dll_to_app_data(app, &destination)?.is_some()
            && validate_x64_pe_dll(&destination).is_ok()
        {
            set_game_overlay_debug(
                app,
                format!("native overlay DLL was {reason}; staged from bundled copy"),
            );
        } else {
            set_game_overlay_debug(
                app,
                format!("native overlay DLL is {reason}; installing the latest release"),
            );
            install_native_overlay_update_locked(app, &install_guard).map_err(|error| {
                format!(
                    "HQ Overlay DLL is {reason}, and automatic installation of the latest release failed: {error}"
                )
            })?;
        }
    }

    validate_x64_pe_dll(&destination)?;
    Ok(destination.canonicalize().unwrap_or(destination))
}

fn validate_x64_pe_dll(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("failed to read native overlay DLL {}: {e}", path.display()))?;
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err(format!(
            "native overlay is not a valid PE DLL: {}",
            path.display()
        ));
    }
    let pe_offset = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    if pe_offset
        .checked_add(6)
        .filter(|end| *end <= bytes.len())
        .is_none()
        || &bytes[pe_offset..pe_offset + 4] != b"PE\0\0"
    {
        return Err(format!(
            "native overlay has an invalid PE header: {}",
            path.display()
        ));
    }
    let machine = u16::from_le_bytes(bytes[pe_offset + 4..pe_offset + 6].try_into().unwrap());
    if machine != 0x8664 {
        return Err(format!(
            "native overlay must be an x64 DLL (PE machine 0x8664, found 0x{machine:04x}): {}",
            path.display()
        ));
    }
    Ok(())
}

fn native_overlay_dll_path_for_app_data(app_data: &Path) -> std::path::PathBuf {
    app_data.join("hq_overlay.dll")
}

fn native_overlay_version_path_for_app_data(app_data: &Path) -> std::path::PathBuf {
    app_data.join("config").join("native_overlay_version.json")
}

#[derive(Debug, Clone, Deserialize)]
struct NativeOverlayReleaseManifest {
    version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NativeOverlayInstalledVersion {
    version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NativeOverlayReleaseVersion {
    normalized: String,
    tag: String,
}

#[derive(Debug, Clone, Serialize)]
struct NativeOverlayUpdateInfo {
    supported: bool,
    available: bool,
    installed: bool,
    current_version: Option<String>,
    latest_version: Option<String>,
    dll_path: Option<String>,
}

#[cfg(not(target_os = "windows"))]
fn unsupported_native_overlay_update_info() -> NativeOverlayUpdateInfo {
    NativeOverlayUpdateInfo {
        supported: false,
        available: false,
        installed: false,
        current_version: None,
        latest_version: None,
        dll_path: None,
    }
}

fn parse_native_overlay_release_version(raw: &str) -> Result<NativeOverlayReleaseVersion, String> {
    let version = raw.trim();
    if version.is_empty() {
        return Err("native overlay release version is empty".to_string());
    }
    if version.len() > 128 {
        return Err("native overlay release version is unexpectedly long".to_string());
    }
    if !version.is_ascii() || version.contains('%') {
        return Err("native overlay release version contains unsafe characters".to_string());
    }

    let unprefixed = version.strip_prefix('v').unwrap_or(version);
    if unprefixed.is_empty()
        || !unprefixed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    {
        return Err("native overlay release version contains unsafe characters".to_string());
    }

    let parsed = semver::Version::parse(unprefixed)
        .map_err(|error| format!("invalid native overlay release version: {error}"))?;
    Ok(NativeOverlayReleaseVersion {
        normalized: parsed.to_string(),
        tag: if version.starts_with('v') {
            version.to_string()
        } else {
            format!("v{version}")
        },
    })
}

fn native_overlay_download_url_for_version(
    release: &NativeOverlayReleaseVersion,
) -> Result<String, String> {
    let candidate = format!(
        "{}/{}/hq_overlay.dll",
        NATIVE_OVERLAY_RELEASE_DOWNLOAD_BASE_URL, release.tag
    );
    let parsed = reqwest::Url::parse(&candidate)
        .map_err(|error| format!("failed to build native overlay download URL: {error}"))?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("github.com") {
        return Err("native overlay download URL is not an allowed GitHub HTTPS URL".to_string());
    }
    Ok(candidate)
}

fn native_overlay_update_available(
    installed: bool,
    current_version: Option<&str>,
    latest_version: &str,
) -> bool {
    !installed || current_version != Some(latest_version)
}

fn parse_installed_native_overlay_version(text: &str) -> Option<NativeOverlayReleaseVersion> {
    let metadata = serde_json::from_str::<NativeOverlayInstalledVersion>(text).ok()?;
    parse_native_overlay_release_version(&metadata.version).ok()
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn installed_native_overlay_dll_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("app data directory not found: {error}"))?;
    Ok(native_overlay_dll_path_for_app_data(&app_data))
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn installed_native_overlay_version_path(
    app: &tauri::AppHandle,
) -> Result<std::path::PathBuf, String> {
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("app data directory not found: {error}"))?;
    Ok(native_overlay_version_path_for_app_data(&app_data))
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn read_installed_native_overlay_version(path: &Path) -> Option<NativeOverlayReleaseVersion> {
    let text = std::fs::read_to_string(path).ok()?;
    parse_installed_native_overlay_version(&text)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn native_overlay_http_client() -> Result<reqwest::blocking::Client, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent(format!("hq-launcher/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("failed to create native overlay downloader: {error}"))?;
    Ok(client)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn fetch_native_overlay_release(
    client: &reqwest::blocking::Client,
) -> Result<NativeOverlayReleaseVersion, String> {
    let response = client
        .get(NATIVE_OVERLAY_RELEASE_MANIFEST_URL)
        .send()
        .map_err(|error| format!("failed to fetch native overlay release manifest: {error}"))?
        .error_for_status()
        .map_err(|error| format!("native overlay release manifest returned an error: {error}"))?;
    if response
        .content_length()
        .is_some_and(|length| length > NATIVE_OVERLAY_RELEASE_MANIFEST_MAX_DOWNLOAD_BYTES)
    {
        return Err("native overlay release manifest is unexpectedly large".to_string());
    }
    let bytes = response
        .bytes()
        .map_err(|error| format!("failed to read native overlay release manifest: {error}"))?;
    if bytes.len() as u64 > NATIVE_OVERLAY_RELEASE_MANIFEST_MAX_DOWNLOAD_BYTES {
        return Err("native overlay release manifest is unexpectedly large".to_string());
    }
    let manifest = serde_json::from_slice::<NativeOverlayReleaseManifest>(&bytes)
        .map_err(|error| format!("failed to parse native overlay release manifest: {error}"))?;
    parse_native_overlay_release_version(&manifest.version)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn native_overlay_update_info_for_release(
    app: &tauri::AppHandle,
    release: &NativeOverlayReleaseVersion,
) -> Result<NativeOverlayUpdateInfo, String> {
    let destination = installed_native_overlay_dll_path(app)?;
    let version_path = installed_native_overlay_version_path(app)?;
    let installed = destination.is_file() && validate_x64_pe_dll(&destination).is_ok();
    let current_version =
        read_installed_native_overlay_version(&version_path).map(|version| version.normalized);
    let available =
        native_overlay_update_available(installed, current_version.as_deref(), &release.normalized);
    let dll_path = installed.then(|| {
        destination
            .canonicalize()
            .unwrap_or(destination)
            .to_string_lossy()
            .into_owned()
    });
    Ok(NativeOverlayUpdateInfo {
        supported: true,
        available,
        installed,
        current_version,
        latest_version: Some(release.normalized.clone()),
        dll_path,
    })
}

#[cfg(target_os = "windows")]
fn native_overlay_proxy_needs_update(
    app: &tauri::AppHandle,
    version_dir: &Path,
    release: &NativeOverlayReleaseVersion,
) -> bool {
    const OVERLAY_VERSION_STAMP: &str = ".hq-overlay-version";
    let target = version_dir.join("version.dll");
    let stamp = version_dir.join(OVERLAY_VERSION_STAMP);
    if !target.is_file() {
        return true;
    }
    // This helper is called while the update-check path holds
    // `NATIVE_OVERLAY_INSTALL_LOCK`. Do not call the resolver here: it tries
    // to acquire the same lock and can deadlock the update UI.
    let source = match installed_native_overlay_dll_path(app) {
        Ok(source) => source,
        Err(_) => return false,
    };
    let size_differs = std::fs::metadata(&target).ok().map(|target| target.len())
        != std::fs::metadata(source).ok().map(|source| source.len());
    if size_differs {
        return true;
    }
    let Some(installed_version) = installed_native_overlay_version_path(app)
        .ok()
        .and_then(|path| read_installed_native_overlay_version(&path))
        .map(|version| version.normalized)
    else {
        return false;
    };
    std::fs::read_to_string(stamp)
        .map(|value| value.trim() != installed_version || installed_version != release.normalized)
        .unwrap_or(true)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn ensure_native_overlay_not_running(app: &tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<GameOverlayState>();
    let native_pid = state.native_pid.load(Ordering::Relaxed);
    let has_managed_pids = !state
        .native_managed_pids
        .lock()
        .map_err(|_| "native overlay managed process lock poisoned".to_string())?
        .is_empty();
    if native_pid != 0 || has_managed_pids {
        return Err(
            "HQ Overlay is active in a running game. Close the game, then retry the update."
                .to_string(),
        );
    }
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[derive(Debug)]
struct StagedFileReplacement {
    destination: std::path::PathBuf,
    backup: std::path::PathBuf,
    had_existing: bool,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn replace_with_staged_file(
    staged: &Path,
    destination: &Path,
    backup: &Path,
    description: &str,
) -> Result<StagedFileReplacement, String> {
    if backup.exists() {
        if destination.exists() {
            std::fs::remove_file(backup)
                .map_err(|error| format!("failed to clear stale {description} backup: {error}"))?;
        } else {
            std::fs::rename(backup, destination).map_err(|error| {
                format!("failed to restore stale {description} backup: {error}")
            })?;
        }
    }

    let had_existing = destination.exists();
    if had_existing {
        std::fs::rename(destination, backup)
            .map_err(|error| format!("failed to preserve existing {description}: {error}"))?;
    }
    if let Err(error) = std::fs::rename(staged, destination) {
        let rollback_error = if had_existing {
            std::fs::rename(backup, destination).err()
        } else {
            None
        };
        let _ = std::fs::remove_file(staged);
        return Err(match rollback_error {
            Some(rollback_error) => format!(
                "failed to install staged {description}: {error}; failed to restore the previous file: {rollback_error}"
            ),
            None => format!("failed to install staged {description}: {error}"),
        });
    }

    Ok(StagedFileReplacement {
        destination: destination.to_path_buf(),
        backup: backup.to_path_buf(),
        had_existing,
    })
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn rollback_staged_file_replacement(replacement: &StagedFileReplacement) -> Result<(), String> {
    if replacement.destination.exists() {
        std::fs::remove_file(&replacement.destination).map_err(|error| {
            format!(
                "failed to remove replacement {} during rollback: {error}",
                replacement.destination.display()
            )
        })?;
    }
    if replacement.had_existing {
        std::fs::rename(&replacement.backup, &replacement.destination).map_err(|error| {
            format!(
                "failed to restore {} during rollback: {error}",
                replacement.destination.display()
            )
        })?;
    }
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn commit_staged_file_replacement(replacement: &StagedFileReplacement) {
    if replacement.had_existing && replacement.backup.exists() {
        if let Err(error) = std::fs::remove_file(&replacement.backup) {
            log::warn!(
                "Failed to remove native overlay update backup {}: {error}",
                replacement.backup.display()
            );
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn install_native_overlay_update_locked(
    app: &tauri::AppHandle,
    _install_guard: &std::sync::MutexGuard<'_, ()>,
) -> Result<NativeOverlayUpdateInfo, String> {
    ensure_native_overlay_not_running(app)?;

    let client = native_overlay_http_client()?;
    let release = fetch_native_overlay_release(&client)?;
    let download_url = native_overlay_download_url_for_version(&release)?;
    let response = client
        .get(&download_url)
        .send()
        .map_err(|error| format!("failed to download native overlay: {error}"))?
        .error_for_status()
        .map_err(|error| format!("native overlay download returned an error: {error}"))?;
    if response
        .content_length()
        .is_some_and(|length| length > NATIVE_OVERLAY_MAX_DOWNLOAD_BYTES)
    {
        return Err("native overlay download is unexpectedly large".to_string());
    }
    let bytes = response
        .bytes()
        .map_err(|error| format!("failed to read native overlay download: {error}"))?;
    if bytes.len() as u64 > NATIVE_OVERLAY_MAX_DOWNLOAD_BYTES {
        return Err("native overlay download is unexpectedly large".to_string());
    }

    let destination = installed_native_overlay_dll_path(app)?;
    let parent = destination
        .parent()
        .ok_or_else(|| "native overlay install directory not found".to_string())?;
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "failed to create native overlay install directory {}: {error}",
            parent.display()
        )
    })?;
    let staged_dll = parent.join("hq_overlay.dll.part");
    std::fs::write(&staged_dll, &bytes).map_err(|error| {
        format!(
            "failed to stage native overlay download {}: {error}",
            staged_dll.display()
        )
    })?;
    if let Err(error) = validate_x64_pe_dll(&staged_dll) {
        let _ = std::fs::remove_file(&staged_dll);
        return Err(error);
    }

    let version_path = installed_native_overlay_version_path(app)?;
    let version_parent = version_path
        .parent()
        .ok_or_else(|| "native overlay version directory not found".to_string())?;
    std::fs::create_dir_all(version_parent).map_err(|error| {
        format!(
            "failed to create native overlay version directory {}: {error}",
            version_parent.display()
        )
    })?;
    let staged_version = version_parent.join("native_overlay_version.json.part");
    let version_json = serde_json::to_vec_pretty(&NativeOverlayInstalledVersion {
        version: release.normalized.clone(),
    })
    .map_err(|error| format!("failed to serialize native overlay version: {error}"))?;
    std::fs::write(&staged_version, version_json).map_err(|error| {
        format!(
            "failed to stage native overlay version {}: {error}",
            staged_version.display()
        )
    })?;

    // A game may have started while the network transfer was in progress.
    // Check again immediately before replacing the on-disk DLL.
    if let Err(error) = ensure_native_overlay_not_running(app) {
        let _ = std::fs::remove_file(&staged_dll);
        let _ = std::fs::remove_file(&staged_version);
        return Err(error);
    }

    let dll_backup = parent.join("hq_overlay.dll.previous");
    let dll_replacement =
        replace_with_staged_file(&staged_dll, &destination, &dll_backup, "native overlay DLL")?;
    let version_backup = version_parent.join("native_overlay_version.json.previous");
    let version_replacement = match replace_with_staged_file(
        &staged_version,
        &version_path,
        &version_backup,
        "native overlay version metadata",
    ) {
        Ok(replacement) => replacement,
        Err(error) => {
            let rollback = rollback_staged_file_replacement(&dll_replacement);
            return Err(match rollback {
                Ok(()) => error,
                Err(rollback_error) => {
                    format!("{error}; failed to restore the previous DLL: {rollback_error}")
                }
            });
        }
    };

    commit_staged_file_replacement(&version_replacement);
    commit_staged_file_replacement(&dll_replacement);
    log::info!(
        "Installed native overlay from {} to {}",
        download_url,
        destination.display()
    );
    native_overlay_update_info_for_release(app, &release)
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn install_native_overlay_update_blocking(
    app: &tauri::AppHandle,
) -> Result<NativeOverlayUpdateInfo, String> {
    let install_guard = NATIVE_OVERLAY_INSTALL_LOCK
        .lock()
        .map_err(|_| "native overlay install lock poisoned".to_string())?;
    install_native_overlay_update_locked(app, &install_guard)
}

/// Try to copy the bundled `hq_overlay.dll` (shipped in `resources/native-overlay/`)
/// into app_data so it can be injected without a network download. Returns
/// `Ok(Some(path))` when the bundled copy was staged successfully, `Ok(None)`
/// when no usable bundled copy exists, or `Err` on a hard failure.
///
/// This is tried before falling back to the GitHub release download so the
/// overlay works offline and does not depend on the user's first launch being
/// online. Only (re)stages when the destination is missing or differs in size.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn stage_bundled_dll_to_app_data(
    app: &tauri::AppHandle,
    destination: &Path,
) -> Result<Option<std::path::PathBuf>, String> {
    const DLL_NAME: &str = "hq_overlay.dll";

    // Locate the bundled DLL across all known layouts. resource_dir() is the
    // canonical packaged location; the dev paths cover cargo run / cargo tauri dev.
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join("native-overlay").join(DLL_NAME));
    }
    candidates.push(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("native-overlay")
            .join(DLL_NAME),
    );
    candidates.push(std::path::PathBuf::from("resources/native-overlay").join(DLL_NAME));
    candidates.push(std::path::PathBuf::from("src-tauri/resources/native-overlay").join(DLL_NAME));

    let Some(source) = candidates.into_iter().find(|candidate| candidate.is_file()) else {
        return Ok(None);
    };
    // Validate the bundled copy before trusting it; a corrupt/placeholder
    // bundle must not clobber a working downloaded copy.
    if validate_x64_pe_dll(&source).is_err() {
        return Ok(None);
    }

    let needs_copy = match std::fs::metadata(destination) {
        Ok(meta) => meta.len() != std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0),
        Err(_) => true,
    };
    if !needs_copy {
        return Ok(Some(destination.to_path_buf()));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create native overlay dir: {error}"))?;
    }
    std::fs::copy(&source, destination)
        .map_err(|error| format!("failed to stage bundled overlay DLL: {error}"))?;
    Ok(Some(destination.to_path_buf()))
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn resolve_native_overlay_dll(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let install_guard = NATIVE_OVERLAY_INSTALL_LOCK
        .lock()
        .map_err(|_| "native overlay install lock poisoned".to_string())?;
    let destination = installed_native_overlay_dll_path(app)?;
    let install_reason = if !destination.is_file() {
        Some("missing".to_string())
    } else {
        validate_x64_pe_dll(&destination)
            .err()
            .map(|error| format!("invalid ({error})"))
    };

    if let Some(reason) = install_reason {
        // Prefer the bundled copy over a network download so the overlay works
        // offline and on first launch without connectivity.
        if stage_bundled_dll_to_app_data(app, &destination)?.is_some()
            && validate_x64_pe_dll(&destination).is_ok()
        {
            set_game_overlay_debug(
                app,
                format!("native overlay DLL was {reason}; staged from bundled copy"),
            );
        } else {
            set_game_overlay_debug(
                app,
                format!("native overlay DLL is {reason}; installing the latest release"),
            );
            install_native_overlay_update_locked(app, &install_guard).map_err(|error| {
                format!(
                    "HQ Overlay DLL is {reason}, and automatic installation of the latest release failed: {error}"
                )
            })?;
        }
    }

    validate_x64_pe_dll(&destination)?;
    Ok(destination.canonicalize().unwrap_or(destination))
}

/// Resolve the native overlay DLL for the current platform.
///
/// On Windows this reads from `app_data/hq_overlay.dll`; on Linux the same
/// Windows DLL is reused for the Wine/Proton path. Both ultimately serve the
/// proxy-DLL flow: the resolved file is copied next to the game exe as
/// `version.dll` and loaded by the OS/Wine PE loader.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn resolve_native_overlay_dll_for_platform(
    app: &tauri::AppHandle,
) -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        resolve_native_overlay_dll(app)
    }
    #[cfg(target_os = "linux")]
    {
        resolve_native_overlay_dll_linux(app)
    }
}

/// Copy the resolved native overlay DLL into the game directory as
/// `version.dll`, the OS/Wine PE loader's hijack name.
///
/// The overlay ships `hq_overlay.dll` (which now also forwards every public
/// `version.dll` export) but it must be materialized next to the game
/// executable under the name `version.dll` so the loader resolves it ahead
/// of `System32\version.dll` via the standard DLL search order. This
/// replaces the former `CreateRemoteThread` injection entirely: there is no
/// cross-process memory write, no remote thread, and therefore no AV
/// signature surface.
///
/// Staging is idempotent: it only touches the file when the size differs or
/// the recorded version stamp no longer matches the installed overlay, so
/// repeated launches do not churn the game folder or fight BepInEx updates,
/// and a same-size overlay update is still propagated reliably.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn stage_native_overlay_as_proxy(
    app: &tauri::AppHandle,
    version_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    const OVERLAY_VERSION_STAMP: &str = ".hq-overlay-version";

    let source = resolve_native_overlay_dll_for_platform(app)?;
    let target = version_dir.join("version.dll");
    let stamp_path = version_dir.join(OVERLAY_VERSION_STAMP);

    // The installed overlay version (e.g. "1.2.3"), read from the app_data
    // metadata. When unavailable (first install, corrupt metadata) the stamp
    // comparison is skipped and the size check alone drives the copy.
    let installed_version = installed_native_overlay_version_path(app)
        .ok()
        .and_then(|path| read_installed_native_overlay_version(&path).map(|v| v.normalized));

    let size_differs = match std::fs::metadata(&target) {
        Ok(target_meta) => {
            let source_len = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
            target_meta.len() != source_len
        }
        Err(_) => true,
    };
    let version_differs = match (
        &installed_version,
        std::fs::read_to_string(&stamp_path).ok(),
    ) {
        (Some(installed), Some(stamped)) => installed.trim() != stamped.trim(),
        // No stamp on disk but we know the installed version: treat as stale.
        (Some(_), None) => true,
        // Unknown installed version: cannot decide, defer to the size check.
        (None, _) => false,
    };

    if size_differs || version_differs {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create game dir for version.dll proxy: {e}"))?;
        }
        std::fs::copy(&source, &target).map_err(|e| {
            format!(
                "failed to stage version.dll proxy into {}: {e}",
                target.display()
            )
        })?;
        if let Some(version) = &installed_version {
            let _ = std::fs::write(&stamp_path, version);
        }
    }
    Ok(target)
}

/// Re-stage the native overlay proxy into every installed game version
/// directory.
///
/// After an overlay update writes a fresh `app_data/hq_overlay.dll`, the
/// `version.dll` copy in each version directory is stale until the next time
/// that version is launched. This walks every installed version (mirroring
/// `restore_stale_vanilla_winhttp_backups`) and re-stages the proxy so all
/// installations pick up the new overlay immediately. Per-directory failures
/// (e.g. a version.dll locked by a running game) are logged and skipped so a
/// single locked file cannot block the rest.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn restage_native_overlay_into_all_versions(app: &tauri::AppHandle) -> Result<(), String> {
    let base = storage::versions_dir(app)?;
    let Ok(entries) = std::fs::read_dir(&base) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Err(error) = stage_native_overlay_as_proxy(app, &path) {
            log::warn!(
                "failed to restage native overlay proxy into {}: {error}",
                path.display()
            );
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn check_native_overlay_update_blocking(
    app: &tauri::AppHandle,
    version: Option<u32>,
) -> Result<NativeOverlayUpdateInfo, String> {
    let client = native_overlay_http_client()?;
    let release = fetch_native_overlay_release(&client)?;
    let _install_guard = NATIVE_OVERLAY_INSTALL_LOCK
        .lock()
        .map_err(|_| "native overlay install lock poisoned".to_string())?;
    let mut info = native_overlay_update_info_for_release(app, &release)?;
    if let Some(version) = version {
        let version_dir = version_dir(app, version)?;
        if native_overlay_proxy_needs_update(app, &version_dir, &release) {
            info.available = true;
        }
    }
    Ok(info)
}

#[tauri::command]
async fn check_native_overlay_update(
    app: tauri::AppHandle,
    version: Option<u32>,
) -> Result<NativeOverlayUpdateInfo, String> {
    #[cfg(target_os = "windows")]
    {
        return tauri::async_runtime::spawn_blocking(move || {
            check_native_overlay_update_blocking(&app, version)
        })
        .await
        .map_err(|error| format!("native overlay update check worker failed: {error}"))?;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, version);
        Ok(unsupported_native_overlay_update_info())
    }
}

#[tauri::command]
async fn install_native_overlay_update(
    app: tauri::AppHandle,
) -> Result<NativeOverlayUpdateInfo, String> {
    #[cfg(target_os = "windows")]
    {
        return tauri::async_runtime::spawn_blocking(move || {
            install_native_overlay_update_blocking(&app)
        })
        .await
        .map_err(|error| format!("native overlay update install worker failed: {error}"))?;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Ok(unsupported_native_overlay_update_info())
    }
}

#[cfg(target_os = "windows")]
fn windows_program_matches_game(
    program: &std::ffi::OsStr,
    exe_path: &Path,
    exe_dir: &Path,
) -> bool {
    let program_path = Path::new(program);
    let program_path = if program_path.is_absolute() {
        program_path.to_path_buf()
    } else {
        exe_dir.join(program_path)
    };
    let left = program_path.canonicalize().unwrap_or(program_path);
    let right = exe_path
        .canonicalize()
        .unwrap_or_else(|_| exe_path.to_path_buf());
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(target_os = "windows")]
fn native_overlay_event_name(kind: &str, pid: u32) -> Vec<u16> {
    std::ffi::OsStr::new(&format!(r"Local\HQOverlay{kind}_{pid}"))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(target_os = "windows")]
struct NativeOverlayEvents {
    ready: windows_sys::Win32::Foundation::HANDLE,
    disable: windows_sys::Win32::Foundation::HANDLE,
    shutdown: windows_sys::Win32::Foundation::HANDLE,
}

// Windows kernel handles may be waited/signalled from any thread. Ownership
// remains unique and Drop closes all three handles after the readiness decision.
#[cfg(target_os = "windows")]
unsafe impl Send for NativeOverlayEvents {}

#[cfg(target_os = "windows")]
impl NativeOverlayEvents {
    fn create(pid: u32) -> Result<Self, String> {
        let ready_name = native_overlay_event_name("Ready", pid);
        let disable_name = native_overlay_event_name("Disable", pid);
        let shutdown_name = native_overlay_event_name("Shutdown", pid);
        let ready = unsafe { CreateEventW(std::ptr::null(), 1, 0, ready_name.as_ptr()) };
        if ready.is_null() {
            return Err(format!(
                "failed to create native overlay ready event for pid {pid} (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }
        let disable = unsafe { CreateEventW(std::ptr::null(), 1, 0, disable_name.as_ptr()) };
        if disable.is_null() {
            let error = unsafe { GetLastError() };
            unsafe { CloseHandle(ready) };
            return Err(format!(
                "failed to create native overlay disable event for pid {pid} (Win32 error {error})"
            ));
        }
        let shutdown = unsafe { CreateEventW(std::ptr::null(), 1, 0, shutdown_name.as_ptr()) };
        if shutdown.is_null() {
            let error = unsafe { GetLastError() };
            unsafe {
                CloseHandle(ready);
                CloseHandle(disable);
            }
            return Err(format!(
                "failed to create native overlay shutdown event for pid {pid} (Win32 error {error})"
            ));
        }
        Ok(Self {
            ready,
            disable,
            shutdown,
        })
    }

    fn wait_ready(&self, timeout_ms: u32) -> Result<bool, String> {
        match unsafe { WaitForSingleObject(self.ready, timeout_ms) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            result => Err(format!(
                "failed while waiting for native overlay readiness (wait result {result}, Win32 error {})",
                unsafe { GetLastError() }
            )),
        }
    }

    fn disable(&self) -> Result<(), String> {
        if unsafe { SetEvent(self.disable) } == 0 {
            return Err(format!(
                "failed to signal native overlay disable event (Win32 error {})",
                unsafe { GetLastError() }
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
impl Drop for NativeOverlayEvents {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.ready);
            CloseHandle(self.disable);
            CloseHandle(self.shutdown);
        }
    }
}

#[cfg(target_os = "windows")]
fn retain_native_overlay_events_until_process_exit(events: NativeOverlayEvents, pid: u32) {
    // A successfully injected DLL starts its bootstrap asynchronously. Keep
    // the already-signalled Disable object alive until target exit so a late
    // bootstrap cannot recreate the same name as a fresh unsignalled event.
    std::thread::spawn(move || {
        const PROCESS_SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE_ACCESS, 0, pid) };
        if !process.is_null() {
            unsafe {
                WaitForSingleObject(process, INFINITE);
                CloseHandle(process);
            }
        } else {
            // Process handles can be denied by policy. A bounded fallback is
            // still longer than the launcher's native ready/bootstrap window.
            std::thread::sleep(std::time::Duration::from_millis(
                u64::from(NATIVE_OVERLAY_READY_TIMEOUT_MS) + 5_000,
            ));
        }
        drop(events);
    });
}

#[cfg(target_os = "windows")]
fn signal_native_overlay_event(kind: &str, pid: u32) -> Result<(), String> {
    let name = native_overlay_event_name(kind, pid);
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if event.is_null() {
        return Err(format!(
            "failed to open Local\\HQOverlay{kind}_{pid} (Win32 error {})",
            unsafe { GetLastError() }
        ));
    }
    let result = unsafe { SetEvent(event) };
    let error = if result == 0 {
        unsafe { GetLastError() }
    } else {
        0
    };
    unsafe { CloseHandle(event) };
    if result == 0 {
        return Err(format!(
            "failed to signal Local\\HQOverlay{kind}_{pid} (Win32 error {error})"
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn get_windows_steam_install_path(configured_path: Option<&str>) -> Option<std::path::PathBuf> {
    if let Some(configured) = configured_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let candidate = std::path::PathBuf::from(configured);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let subkeys = [
        ("SOFTWARE\\Valve\\Steam", KEY_READ | KEY_WOW64_64KEY),
        (
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            KEY_READ | KEY_WOW64_64KEY,
        ),
        ("SOFTWARE\\Valve\\Steam", KEY_READ | KEY_WOW64_32KEY),
        (
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            KEY_READ | KEY_WOW64_32KEY,
        ),
    ];

    for (subkey, flags) in subkeys {
        let Ok(key) = hklm.open_subkey_with_flags(subkey, flags) else {
            continue;
        };
        let Ok(path) = key.get_value::<String, _>("InstallPath") else {
            continue;
        };
        let candidate = std::path::PathBuf::from(path);
        if candidate.exists() {
            return Some(candidate);
        }
    }

    [
        std::env::var_os("ProgramFiles(x86)")
            .map(std::path::PathBuf::from)
            .map(|base| base.join("Steam")),
        std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)
            .map(|base| base.join("Steam")),
        Some(std::path::PathBuf::from(r"C:\Program Files (x86)\Steam")),
    ]
    .into_iter()
    .flatten()
    .find(|path| path.exists())
}

#[cfg(target_os = "windows")]
fn steam_overlay_dlls(steam_path: &std::path::Path) -> Vec<std::path::PathBuf> {
    vec![
        steam_path.join("tier0_s64.dll"),
        steam_path.join("vstdlib_s64.dll"),
        steam_path.join("steamclient64.dll"),
        // steam_path.join("win64").join("gameoverlayui.dll"),
        steam_path.join("GameOverlayRenderer64.dll"),
    ]
}

#[cfg(target_os = "windows")]
fn resume_main_thread(pid: u32) -> Result<(), String> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to enumerate process threads (Win32 error {})",
            unsafe { GetLastError() }
        ));
    }

    let result = (|| {
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };

        let mut has_entry = unsafe { Thread32First(snapshot, &mut entry) } != 0;
        while has_entry {
            if entry.th32OwnerProcessID == pid {
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if thread.is_null() {
                    return Err(format!(
                        "failed to open suspended main thread (Win32 error {})",
                        unsafe { GetLastError() }
                    ));
                }

                let resume_result = unsafe { ResumeThread(thread) };
                unsafe {
                    CloseHandle(thread);
                }
                if resume_result == u32::MAX {
                    return Err(format!(
                        "failed to resume suspended process thread (Win32 error {})",
                        unsafe { GetLastError() }
                    ));
                }

                return Ok(());
            }

            has_entry = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
        }

        Err(format!("no thread found for suspended process {pid}"))
    })();

    unsafe {
        CloseHandle(snapshot);
    }

    result
}

fn merge_mod_entries_prefer_later(
    base: Vec<mod_config::ModEntry>,
    overlay: Vec<mod_config::ModEntry>,
) -> Vec<mod_config::ModEntry> {
    let overlay_names: std::collections::HashSet<String> =
        overlay.iter().map(|m| m.name.to_lowercase()).collect();

    let mut merged: Vec<mod_config::ModEntry> = base
        .into_iter()
        .filter(|m| !overlay_names.contains(&m.name.to_lowercase()))
        .collect();
    merged.extend(overlay);
    merged
}

fn is_ui_hidden_mod(m: &mod_config::ModEntry) -> bool {
    m.tags.iter().any(|t| t.eq_ignore_ascii_case("ui_hidden"))
}

async fn effective_mods_config_for_run_mode(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    version: u32,
    run_mode: &str,
    include_ui_hidden: bool,
    include_practice_mods: bool,
) -> Result<ModsConfig, String> {
    let (_remote_manifest_version, mods_cfg, _chain_config, manifests, preset_tag_constraints) =
        ModsConfig::fetch_manifest(client).await?;
    if run_mode.eq_ignore_ascii_case("diomedes") {
        return Err("The Diomedes preset is no longer available. Select HQ instead.".into());
    }
    let (preset, practice) = preset_and_practice_for_run_mode(run_mode);
    let tags = preset_tags_for_name(&preset);
    let want: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
    let preset_tags_supported = tags
        .iter()
        .all(|tag| preset_tag_supported_for_version(version, &preset_tag_constraints, tag));

    let mut base: Vec<mod_config::ModEntry> = vec![];
    let mut selected_tagged: Vec<mod_config::ModEntry> = vec![];

    for m in mods_cfg.mods {
        if (m.dev.eq_ignore_ascii_case("asta") && m.name.eq_ignore_ascii_case("lcf"))
            || (m.dev.eq_ignore_ascii_case("DiomedesLC") && m.name.eq_ignore_ascii_case("Diomedes")) {
            continue; // Legacy LCF is added explicitly only for its own preset below.
        }
        let has_run_mode_affinity = mod_has_run_mode_affinity(&m);
        let applies_to_preset = !want.is_empty() && want.iter().any(|tag| m.applies_to_tag(tag));
        let can_apply_as_base = !has_run_mode_affinity || m.tags.is_empty();

        if can_apply_as_base && m.is_compatible(version) {
            base.push(m);
            continue;
        }

        if !has_run_mode_affinity {
            continue;
        }

        if !applies_to_preset {
            continue;
        }

        if !preset_tags_supported {
            continue;
        }

        let mut mm = m;
        mm.enabled = true;
        if mm.is_compatible_for_tags(version, &tags) {
            selected_tagged.push(mm);
        }
    }

    let mut effective = base;
    if is_lcf_preset(&preset) {
        effective.extend(
            variable::get_lcf_mod_list()
                .into_iter()
                .filter(|m| m.is_compatible(version)),
        );
    }
    if practice {
        let practice_mods: Vec<mod_config::ModEntry> =
            ModsConfig::fetch_practice_mods(client, None)
                .await?
                .into_iter()
                .filter(|m| m.is_compatible(version))
                .collect();
        let practice_names: std::collections::HashSet<String> = practice_mods
            .iter()
            .map(|m| m.name.to_lowercase())
            .collect();
        effective.retain(|m| !practice_names.contains(&m.name.to_lowercase()));
        if include_practice_mods {
            effective.extend(practice_mods);
        }
    }
    if !selected_tagged.is_empty() {
        effective = merge_mod_entries_prefer_later(effective, selected_tagged);
    }

    if !include_ui_hidden {
        effective.retain(|m| !is_ui_hidden_mod(m));
    }

    Ok(ModsConfig { mods: effective })
}

async fn find_mod_entry_for_install(
    version: u32,
    dev: &str,
    name: &str,
) -> Result<Option<mod_config::ModEntry>, String> {
    let client = reqwest::Client::new();
    let bundled_match = variable::get_lcf_mod_list()
        .into_iter()
        .chain(ModsConfig::fetch_practice_mods(&client, None).await?)
        .find(|m| {
            m.is_compatible(version)
                && m.dev.eq_ignore_ascii_case(dev)
                && m.name.eq_ignore_ascii_case(name)
        });
    if bundled_match.is_some() {
        return Ok(bundled_match);
    }

    let (_remote_manifest_version, mods_cfg, _chain_config, _manifests, _preset_tag_constraints) =
        ModsConfig::fetch_manifest(&client).await?;

    Ok(mods_cfg.mods.into_iter().find(|m| {
        m.enabled
            && m.is_compatible(version)
            && m.dev.eq_ignore_ascii_case(dev)
            && m.name.eq_ignore_ascii_case(name)
    }))
}

async fn prepare_tagged_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    tags: &[String],
    step_name: &str,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    if tags.is_empty() {
        return Ok(vec![]);
    }
    let game_root = version_dir(app, version)?;
    if !game_root.exists() {
        return Err(format!(
            "version folder not found: {}",
            game_root.to_string_lossy()
        ));
    }

    let client = reqwest::Client::new();
    let (_remote_manifest_version, mods_cfg, _chain_config, _manifests, preset_tag_constraints) =
        ModsConfig::fetch_manifest_with_cancel(&client, cancel.as_ref()).await?;
    validate_preset_tags_for_version(version, tags, &preset_tag_constraints)?;

    let want: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
    let mut tagged: Vec<mod_config::ModEntry> = vec![];
    for m in mods_cfg.mods {
        let has = want.iter().any(|tag| m.applies_to_tag(tag));
        if !has {
            continue;
        }
        // Override enabled=false for "optional" tagged mods.
        let mut mm = m;
        mm.enabled = true;
        tagged.push(mm);
    }

    // Only install compatible subset (same semantics as practice list).
    let tagged: Vec<mod_config::ModEntry> = tagged
        .into_iter()
        .filter(|m| m.is_compatible_for_tags(version, tags))
        .collect();
    if tagged.is_empty() {
        return Ok(vec![]);
    }

    // Return ids so the caller can force-enable these mods for this run (even if they overlap practice-disable rules).
    let tagged_ids: Vec<(String, String)> = tagged
        .iter()
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect();

    let missing_tagged_mods = filter_missing_mods_for_version(app, version, &tagged)?;
    if !missing_tagged_mods.is_empty() {
        const STEPS_TOTAL: u32 = 1;
        progress::emit_progress(
            app,
            TaskProgressPayload {
                version,
                steps_total: STEPS_TOTAL,
                step: 1,
                step_name: step_name.to_string(),
                step_progress: 0.0,
                overall_percent: 0.0,
                detail: Some(format!(
                    "Installing missing tagged mods: {}",
                    tags.join(", ")
                )),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(0),
                total_files: Some(missing_tagged_mods.len() as u64),
            },
        );

        let cfg = ModsConfig {
            mods: missing_tagged_mods,
        };
        mods::install_mods_with_progress(
            app,
            &game_root,
            version,
            &cfg,
            tags,
            cancel,
            |done, total, progress_info| {
                let step_progress = if total == 0 {
                    1.0
                } else {
                    (done as f64 / total as f64).clamp(0.0, 1.0)
                };
                progress::emit_progress(
                    app,
                    TaskProgressPayload {
                        version,
                        steps_total: STEPS_TOTAL,
                        step: 1,
                        step_name: step_name.to_string(),
                        step_progress,
                        overall_percent: overall_from_step(1, step_progress, STEPS_TOTAL),
                        detail: progress_info.detail,
                        downloaded_bytes: progress_info.downloaded_bytes,
                        total_bytes: progress_info.total_bytes,
                        extracted_files: progress_info.extracted_files.or(Some(done)),
                        total_files: progress_info.total_files.or(Some(total)),
                    },
                );
            },
        )
        .await?;
    }

    Ok(tagged_ids)
}

async fn run_mode_tagged_mod_ids(
    app: &tauri::AppHandle,
    version: u32,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    let client = reqwest::Client::new();
    let (_remote_manifest_version, mods_cfg, _chain_config, _manifests, _preset_tag_constraints) =
        ModsConfig::fetch_manifest_with_cancel(&client, cancel).await?;

    let base_ids: HashSet<_> = mods_cfg.mods.iter().filter(|m| !mod_has_run_mode_affinity(m)).map(|m| normalize_mod_key(&m.dev, &m.name)).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut tagged_ids: Vec<(String, String)> = variable::get_lcf_mod_list().into_iter().map(|m| (m.dev, m.name)).collect();
    tagged_ids.push(("DiomedesLC".into(), "Diomedes".into()));
    for m in mods_cfg.mods {
        if !mod_has_run_mode_affinity(&m) {
            continue;
        }
        if m.tags.is_empty() && m.is_compatible(version) {
            continue;
        }
        let key = normalize_mod_key(&m.dev, &m.name);
        if seen.insert(key) {
            tagged_ids.push((m.dev, m.name));
        }
    }

    // Disable preset-only packages and resolved dependencies when returning to an HQ mode.
    // Packages shared with the regular manifest keep that mode's existing state rules.
    if let Ok(text) = std::fs::read_to_string(diomedes_profile_path(app, version)?) {
        if let Ok(profile) = serde_json::from_str::<ModsConfig>(&text) {
            for m in profile.mods {
                if base_ids.contains(&normalize_mod_key(&m.dev, &m.name)) { continue; }
                tagged_ids.push((m.dev, m.name));
            }
        }
    }
    Ok(tagged_ids)
}

fn diomedes_profile_path(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<std::path::PathBuf, String> {
    Ok(version_dir(app, version)?
        .join(".hq-launcher")
        .join("diomedes-tracked-mods.json"))
}

async fn prepare_diomedes_for_version(
    app: &tauri::AppHandle,
    version: u32,
    cancel: Option<Arc<AtomicBool>>,
    step_name: &str,
) -> Result<(), String> {
    let game_root = version_dir(app, version)?;
    let active_receipt = game_root.join(".hq-launcher/diomedes-mods.json");
    if active_receipt.is_file() {
        std::fs::remove_file(&active_receipt).map_err(|e| e.to_string())?;
    }
    let client = reqwest::Client::new();
    let (_, _, _, manifests, _) =
        ModsConfig::fetch_manifest_with_cancel(&client, cancel.as_ref()).await?;
    diomedes::validate_version(version, &manifests)?;
    if !game_root.exists() {
        return Err("Game version is not installed".into());
    }
    progress::emit_progress(
        app,
        TaskProgressPayload {
            version,
            steps_total: 1,
            step: 1,
            step_name: step_name.into(),
            step_progress: 0.0,
            overall_percent: 0.0,
            detail: Some("Resolving latest Diomedes packages and dependencies".into()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: Some(0),
            total_files: Some(variable::get_diomedes_mod_list().len() as u64),
        },
    );
    let packages = thunderstore::refresh_community_packages_with_cancel(
        &client,
        &thunderstore_cache_path(app)?,
        cancel.as_ref(),
    )
    .await?;
    let cfg = ModsConfig {
        mods: diomedes::resolve_mods(&variable::get_diomedes_mod_list(), &packages)?,
    };
    let profile = diomedes_profile_path(app, version)?;
    std::fs::create_dir_all(profile.parent().unwrap()).map_err(|e| e.to_string())?;
    // Track all preset dependencies before installation so cancellation cannot leave them enabled in HQ.
    let mut tracked = cfg.clone();
    if let Ok(bytes) = std::fs::read(&profile) {
        if let Ok(previous) = serde_json::from_slice::<ModsConfig>(&bytes) {
            for old in previous.mods {
                if !tracked.mods.iter().any(|m| {
                    m.dev.eq_ignore_ascii_case(&old.dev) && m.name.eq_ignore_ascii_case(&old.name)
                }) {
                    tracked.mods.push(old);
                }
            }
        }
    }
    std::fs::write(
        &profile,
        serde_json::to_vec(&tracked).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    mods::install_mods_with_progress(
        app,
        &game_root,
        version,
        &cfg,
        &["Diomedes".into()],
        cancel.clone(),
        |done, total, info| {
            let p = if total == 0 {
                1.0
            } else {
                (done as f64 / total as f64).clamp(0.0, 1.0)
            };
            progress::emit_progress(
                app,
                TaskProgressPayload {
                    version,
                    steps_total: 1,
                    step: 1,
                    step_name: step_name.into(),
                    step_progress: p,
                    overall_percent: p * 100.0,
                    detail: info.detail,
                    downloaded_bytes: info.downloaded_bytes,
                    total_bytes: info.total_bytes,
                    extracted_files: info.extracted_files.or(Some(done)),
                    total_files: info.total_files.or(Some(total)),
                },
            );
        },
    )
    .await?;
    if cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("Cancelled".into());
    }
    let versions = diomedes::latest_versions_for_mods(&cfg.mods, &packages)?;
    diomedes::verify_installed_versions(
        &versions,
        &read_installed_versions_for_specs(app, version, &cfg.mods)?,
    )?;
    apply_diomedes_mod_states(app, version, &cfg).await?;
    std::fs::write(
        active_receipt,
        serde_json::to_vec(&diomedes::InstallReceipt {
            config: cfg,
            versions,
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn apply_diomedes_mod_states(
    app: &tauri::AppHandle,
    version: u32,
    cfg: &ModsConfig,
) -> Result<(), String> {
    let (_, base, _, _, _) = ModsConfig::fetch_manifest(&reqwest::Client::new()).await?;
    let mut disabled = run_mode_tagged_mod_ids(app, version, None).await?;
    disabled.extend(practice_mode_mod_ids(None).await?);
    disabled.extend(diomedes::excluded_mod_ids(&base.mods));
    let base_keys: HashSet<_> = base.mods.iter().filter(|m| !mod_has_run_mode_affinity(m)).map(|m| normalize_mod_key(&m.dev, &m.name)).collect();
    let enabled: Vec<_> = cfg
        .mods
        .iter()
        .filter(|m| !diomedes::is_excluded_mod(m))
        .filter(|m| !base_keys.contains(&normalize_mod_key(&m.dev, &m.name)))
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect();
    apply_effective_mod_states_for_version(app, version, &disabled, &enabled)?;
    Ok(())
}

async fn apply_installed_diomedes_for_launch(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(), String> {
    let (_, _, _, manifests, _) = ModsConfig::fetch_manifest(&reqwest::Client::new()).await?;
    diomedes::validate_version(version, &manifests)?;
    let path = version_dir(app, version)?.join(".hq-launcher/diomedes-mods.json");
    let receipt: diomedes::InstallReceipt =
        serde_json::from_slice(&std::fs::read(path).map_err(|_| {
            "Select Diomedes to finish installing the preset before launching".to_string()
        })?)
        .map_err(|e| e.to_string())?;
    diomedes::verify_installed_versions(
        &receipt.versions,
        &read_installed_versions_for_specs(app, version, &receipt.config.mods)?,
    )?;
    apply_diomedes_mod_states(app, version, &receipt.config).await
}

fn read_installed_versions_for_specs(
    app: &tauri::AppHandle,
    version: u32,
    specs: &[mod_config::ModEntry],
) -> Result<HashMap<String, String>, String> {
    let plugins = plugins_dir(app, version)?;
    let mut installed = HashMap::new();
    for spec in specs {
        if let Some(directory) = mod_dir_for(&plugins, &spec.dev, &spec.name) {
            for name in ["manifest.json", "manifest.json.old"] {
                if let Ok(manifest) = bepinex_cfg::read_manifest(&directory.join(name)) {
                    installed.insert(
                        normalize_mod_key(&spec.dev, &spec.name),
                        manifest.version_number,
                    );
                    break;
                }
            }
        }
    }
    Ok(installed)
}

async fn restore_hq_shared_pins(
    app: &tauri::AppHandle,
    version: u32,
    run_mode: &str,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<(), String> {
    let Ok(bytes) = std::fs::read(diomedes_profile_path(app, version)?) else {
        return Ok(());
    };
    let profile: ModsConfig = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let client = reqwest::Client::new();
    let normal =
        effective_mods_config_for_run_mode(app, &client, version, run_mode, true, true).await?;
    let plugins = plugins_dir(app, version)?;
    let mut installed = HashMap::new();
    for spec in &profile.mods {
        if let Some(directory) = mod_dir_for(&plugins, &spec.dev, &spec.name) {
            for name in ["manifest.json", "manifest.json.old"] {
                if let Ok(manifest) = bepinex_cfg::read_manifest(&directory.join(name)) {
                    installed.insert(
                        normalize_mod_key(&spec.dev, &spec.name),
                        manifest.version_number,
                    );
                    break;
                }
            }
        }
    }
    let cfg = ModsConfig {
        mods: diomedes::shared_pins_to_restore(&profile.mods, &normal.mods, version, &installed),
    };
    if cfg.mods.is_empty() {
        return Ok(());
    }
    let active_receipt = version_dir(app, version)?.join(".hq-launcher/diomedes-mods.json");
    if active_receipt.is_file() {
        std::fs::remove_file(active_receipt).map_err(|e| e.to_string())?;
    }
    let (preset, _) = preset_and_practice_for_run_mode(run_mode);
    let tags = preset_tags_for_name(&preset);
    let step_name = if cancel.is_some() {
        "Preset Mods"
    } else {
        "Restore Mods"
    };
    mods::install_mods_with_progress(
        app,
        &version_dir(app, version)?,
        version,
        &cfg,
        &tags,
        cancel,
        |done, total, info| {
            let p = if total == 0 {
                1.0
            } else {
                (done as f64 / total as f64).clamp(0.0, 1.0)
            };
            progress::emit_progress(
                app,
                TaskProgressPayload {
                    version,
                    steps_total: 1,
                    step: 1,
                    step_name: step_name.into(),
                    step_progress: p,
                    overall_percent: p * 100.0,
                    detail: info.detail,
                    downloaded_bytes: info.downloaded_bytes,
                    total_bytes: info.total_bytes,
                    extracted_files: Some(done),
                    total_files: Some(total),
                },
            );
        },
    )
    .await?;
    let expected = cfg
        .mods
        .iter()
        .filter_map(|m| {
            m.pinned_version_for(version)
                .map(|pin| (normalize_mod_key(&m.dev, &m.name), pin.to_string()))
        })
        .collect();
    diomedes::verify_installed_versions(
        &expected,
        &read_installed_versions_for_specs(app, version, &cfg.mods)?,
    )
}

fn force_enable_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    mods_to_enable: &[(String, String)],
) -> Result<(), String> {
    if mods_to_enable.is_empty() {
        return Ok(());
    }

    // Remove from disablemod.json (global source of truth used by UI).
    let mut list = read_disablemod(app)?;
    for (dev, name) in mods_to_enable {
        let id = normalize_mod_id(dev, name);
        list.mods.retain(|m| m != &id);
    }
    // Keep deterministic ordering.
    list.mods
        .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    list.mods.dedup();
    write_disablemod(app, &list)?;

    // Apply filesystem state for this version immediately: remove `.old` suffixes.
    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    for (dev, name) in mods_to_enable {
        if let Some(dir) = mod_dir_for(&plugins, dev, name) {
            let _ = set_mod_files_old_suffix(&dir, true);
        }
        if let Some(dir) = mod_dir_for(&patchers, dev, name) {
            let _ = set_mod_files_old_suffix(&dir, true);
        }
    }

    Ok(())
}

fn force_disable_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    mods_to_disable: &[(String, String)],
) -> Result<(), String> {
    if mods_to_disable.is_empty() {
        return Ok(());
    }

    let mut list = read_disablemod(app)?;
    let mut changed = false;
    for (dev, name) in mods_to_disable {
        changed |= add_disabled_mod(&mut list, dev, name);
    }
    if changed {
        list.mods
            .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
        list.mods.dedup();
        write_disablemod(app, &list)?;
    }

    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    for (dev, name) in mods_to_disable {
        if let Some(dir) = mod_dir_for(&plugins, dev, name) {
            let _ = set_mod_files_old_suffix(&dir, false);
        }
        if let Some(dir) = mod_dir_for(&patchers, dev, name) {
            let _ = set_mod_files_old_suffix(&dir, false);
        }
    }

    Ok(())
}

fn legacy_event_selection_state_path(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join(format!("event_state_v{version}.json")))
}

fn event_selection_state_path(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("events")
        .join("state")
        .join(format!("v{version}.json")))
}

fn read_event_selection_state(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<EventSelectionState, String> {
    let path = event_selection_state_path(app, version)?;
    if !path.exists() {
        let legacy = legacy_event_selection_state_path(app, version)?;
        if legacy.exists() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            match std::fs::rename(&legacy, &path) {
                Ok(()) => {}
                Err(_) => {
                    let text = std::fs::read_to_string(&legacy).map_err(|e| e.to_string())?;
                    std::fs::write(&path, text).map_err(|e| e.to_string())?;
                    let _ = std::fs::remove_file(&legacy);
                }
            }
        }
    }
    if !path.exists() {
        return Ok(EventSelectionState::default());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str::<EventSelectionState>(&text).map_err(|e| e.to_string())
}

fn write_event_selection_state(
    app: &tauri::AppHandle,
    version: u32,
    state: &EventSelectionState,
) -> Result<(), String> {
    let path = event_selection_state_path(app, version)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

fn mod_pairs_from_disabled(mods: &[DisabledMod]) -> Vec<(String, String)> {
    mods.iter()
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect()
}

fn mod_entry_pairs(mods: &[mod_config::ModEntry]) -> Vec<(String, String)> {
    mods.iter()
        .filter(|m| m.enabled)
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect()
}

fn disabled_mods_from_pairs(mods: &[(String, String)]) -> Vec<DisabledMod> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for (dev, name) in mods {
        let key = normalize_mod_key(dev, name);
        if seen.insert(key) {
            out.push(normalize_mod_id(dev, name));
        }
    }
    out.sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    out
}

fn remove_mods_from_disablemod(
    app: &tauri::AppHandle,
    mods: &[(String, String)],
) -> Result<(), String> {
    if mods.is_empty() {
        return Ok(());
    }

    let keys = mod_keys_from_pairs(mods);
    let mut list = read_disablemod(app)?;
    let before = list.mods.len();
    list.mods
        .retain(|m| !keys.contains(&normalize_mod_key(&m.dev, &m.name)));
    if list.mods.len() != before {
        write_disablemod(app, &list)?;
    }
    Ok(())
}

fn remove_event_installed_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    mods_to_remove: &[(String, String)],
) -> Result<(), String> {
    if mods_to_remove.is_empty() {
        return Ok(());
    }

    let event_vlog_key = normalize_mod_key("asta", "EVlog");
    let keep_event_vlog = mods_to_remove
        .iter()
        .any(|(dev, name)| normalize_mod_key(dev, name) == event_vlog_key);
    if keep_event_vlog {
        // EVlog is shared by launcher events. Keep the installed files so the
        // next event can reuse them, but make sure they cannot load outside an
        // active event.
        force_disable_mods_for_version(app, version, &[event_vlog_mod_id()])?;
    }

    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    let mut removed_mods = vec![];
    for (dev, name) in mods_to_remove {
        if normalize_mod_key(dev, name) == event_vlog_key {
            continue;
        }
        removed_mods.push((dev.clone(), name.clone()));
        for root in [&plugins, &patchers] {
            let Some(dir) = mod_dir_for(root, dev, name) else {
                continue;
            };
            if !dir.starts_with(root) {
                continue;
            }
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                log::warn!(
                    "Failed to remove expired event mod folder {}: {e}",
                    dir.to_string_lossy()
                );
            }
        }
    }

    remove_mods_from_disablemod(app, &removed_mods)
}

fn normalized_steam_id(value: &str) -> String {
    let digits = value
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>();
    if digits.len() == 17 && digits.starts_with("7656") {
        digits
    } else {
        String::new()
    }
}

fn normalized_tester_name(value: &str) -> String {
    value.trim().to_lowercase()
}

fn event_allows_current_tester(
    app: &tauri::AppHandle,
    event: &event_config::EventEntry,
) -> Result<bool, String> {
    // The tester list grants early access before the event starts. Once the
    // public start time is reached, everyone can see, prepare, and launch it.
    let event_has_started = event
        .starts_at
        .as_deref()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value.trim()).ok())
        .is_none_or(|starts_at| chrono::Utc::now() >= starts_at);
    if event_has_started {
        return Ok(true);
    }

    let tester_steam_ids: HashSet<String> = event
        .testers
        .iter()
        .map(|id| normalized_steam_id(id))
        .filter(|id| !id.is_empty())
        .collect();
    let tester_names: HashSet<String> = event
        .testers
        .iter()
        .filter(|id| normalized_steam_id(id).is_empty())
        .map(|id| normalized_tester_name(id))
        .filter(|id| !id.is_empty())
        .collect();
    if tester_steam_ids.is_empty() && tester_names.is_empty() {
        return Ok(true);
    }

    let login = downloader::depot_get_login_state(app.clone())?;
    let current_steam_id = login
        .steam_id
        .as_deref()
        .map(normalized_steam_id)
        .unwrap_or_default();
    let current_name = login
        .username
        .as_deref()
        .map(normalized_tester_name)
        .unwrap_or_default();
    Ok(
        (!current_steam_id.is_empty() && tester_steam_ids.contains(&current_steam_id))
            || (!current_name.is_empty() && tester_names.contains(&current_name)),
    )
}

async fn event_forced_enabled_mods_for_launch(
    app: &tauri::AppHandle,
    version: u32,
    event_id: Option<String>,
) -> Result<Vec<(String, String)>, String> {
    let event_id = event_id.unwrap_or_default().trim().to_string();
    if event_id.is_empty() {
        clear_event_mods_for_version(app, version)?;
        return Ok(vec![]);
    }

    let client = reqwest::Client::new();
    let events = event_config::fetch_events(&client).await?;
    let event = events
        .events
        .into_iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(&event_id))
        .ok_or_else(|| format!("event not found: {event_id}"))?;

    if !event.versions.is_empty() && !event.versions.contains(&version) {
        return Err(format!("{} is not available for v{}", event.name, version));
    }

    if !event_allows_current_tester(app, &event)? {
        return Err(format!("{} is only available to testers", event.name));
    }

    let event_mods: Vec<mod_config::ModEntry> = with_default_event_mods(
        event
            .mods
            .into_iter()
            .filter(|m| m.is_compatible(version))
            .collect(),
    );
    Ok(mod_entry_pairs(&event_mods))
}

fn clear_event_mods_for_version(app: &tauri::AppHandle, version: u32) -> Result<(), String> {
    let state = read_event_selection_state(app, version)?;
    let had_event = state
        .event_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
        || !state.mods.is_empty()
        || !state.installed_mods.is_empty();
    let mut previous_mods = mod_pairs_from_disabled(&state.mods);
    previous_mods.push(event_vlog_mod_id());
    let installed_mods = mod_pairs_from_disabled(&state.installed_mods);
    force_disable_mods_for_version(app, version, &previous_mods)?;
    remove_event_installed_mods_for_version(app, version, &installed_mods)?;
    if had_event {
        if state.base_vlog_was_disabled == Some(true) {
            force_disable_mods_for_version(app, version, &[base_vlog_mod_id()])?;
        } else {
            // `None` is a legacy event-state file from before this preference
            // was recorded. Enabling VLog repairs the state those versions left behind.
            force_enable_mods_for_version(app, version, &[base_vlog_mod_id()])?;
        }
    }
    write_event_selection_state(app, version, &EventSelectionState::default())
}

fn reconcile_event_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    event_id: Option<String>,
) -> Result<bool, String> {
    let state = read_event_selection_state(app, version)?;
    let saved = state.event_id.as_deref().unwrap_or("").trim();
    if saved.is_empty() {
        return Ok(false);
    }

    let active = event_id.unwrap_or_default();
    let active = active.trim();
    if !active.eq_ignore_ascii_case(saved) {
        clear_event_mods_for_version(app, version)?;
        return Ok(true);
    }

    Ok(false)
}

fn overall_from_step(step: u32, step_progress: f64, steps_total: u32) -> f64 {
    if steps_total == 0 {
        return 0.0;
    }
    let step0 = step.saturating_sub(1) as f64;
    let steps = steps_total as f64;
    (((step0 + step_progress.clamp(0.0, 1.0)) / steps) * 100.0).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Serialize)]
struct ManifestDto {
    version: u32,
    chain_config: Vec<Vec<String>>,
    mods: Vec<mod_config::ModEntry>,
    manifests: BTreeMap<u32, String>,
    preset_tag_constraints: BTreeMap<String, mod_config::TagConstraint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct EventSelectionState {
    event_id: Option<String>,
    mods: Vec<DisabledMod>,
    #[serde(default)]
    installed_mods: Vec<DisabledMod>,
    #[serde(default)]
    base_vlog_was_disabled: Option<bool>,
}

fn preset_tag_constraint_for_name<'a>(
    constraints: &'a BTreeMap<String, mod_config::TagConstraint>,
    tag: &str,
) -> Option<&'a mod_config::TagConstraint> {
    constraints
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(tag))
        .map(|(_, value)| value)
}

fn preset_tag_supported_for_version(
    version: u32,
    constraints: &BTreeMap<String, mod_config::TagConstraint>,
    tag: &str,
) -> bool {
    preset_tag_constraint_for_name(constraints, tag)
        .is_none_or(|rule| mod_config::ModEntry::matches_caps(version, rule.low_cap, rule.high_cap))
}

fn preset_range_text(rule: &mod_config::TagConstraint) -> String {
    match (rule.low_cap, rule.high_cap) {
        (Some(low), Some(high)) => format!("v{low}-v{high}"),
        (Some(low), None) => format!("v{low}+"),
        (None, Some(high)) => format!("up to v{high}"),
        (None, None) => "all versions".to_string(),
    }
}

fn validate_preset_tags_for_version(
    version: u32,
    tags: &[String],
    constraints: &BTreeMap<String, mod_config::TagConstraint>,
) -> Result<(), String> {
    for tag in tags {
        let Some(rule) = preset_tag_constraint_for_name(constraints, tag) else {
            continue;
        };
        if mod_config::ModEntry::matches_caps(version, rule.low_cap, rule.high_cap) {
            continue;
        }
        return Err(format!(
            "{} preset supports {} (current: v{})",
            tag,
            preset_range_text(rule),
            version
        ));
    }
    Ok(())
}

fn shared_config_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("shared"))
}

fn collect_installed_mod_pairs(
    root: &std::path::Path,
    seen: &mut HashSet<String>,
    out: &mut Vec<(String, String)>,
) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }

    for e in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let path = e.path();
        if !path.is_dir() {
            continue;
        }

        let folder = e.file_name().to_string_lossy().to_string();
        let Some((dev, name)) = folder.split_once('-') else {
            continue;
        };

        let key = normalize_mod_key(dev, name);
        if seen.insert(key) {
            out.push((dev.to_string(), name.to_string()));
        }
    }

    Ok(())
}

fn remote_mod_has_active_cap(spec: &mod_config::ModEntry, active_tags: &[String]) -> bool {
    if active_tags.is_empty() {
        return spec.low_cap.is_some() || spec.high_cap.is_some();
    }

    active_tags.iter().any(|active_tag| {
        if !spec.applies_to_tag(active_tag) {
            return false;
        }

        let constraint = spec.constraint_for_tag(active_tag);
        let low_cap = constraint.and_then(|rule| rule.low_cap).or(spec.low_cap);
        let high_cap = constraint.and_then(|rule| rule.high_cap).or(spec.high_cap);
        low_cap.is_some() || high_cap.is_some()
    })
}

async fn purge_capped_incompatible_installed_mods(
    app: &tauri::AppHandle,
    version: u32,
    run_mode: Option<&str>,
) -> Result<u64, String> {
    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;

    let mut seen: HashSet<String> = HashSet::new();
    let mut installed: Vec<(String, String)> = vec![];
    collect_installed_mod_pairs(&plugins, &mut seen, &mut installed)?;
    collect_installed_mod_pairs(&patchers, &mut seen, &mut installed)?;
    if installed.is_empty() {
        return Ok(0);
    }

    let client = reqwest::Client::new();
    let (_remote_manifest_version, mods_cfg, _chain_config, _manifests, _preset_tag_constraints) =
        ModsConfig::fetch_manifest(&client).await?;
    let active_tags = run_mode
        .map(|mode| {
            let (preset, _practice) = preset_and_practice_for_run_mode(mode);
            preset_tags_for_name(&preset)
        })
        .unwrap_or_default();

    let mut capped_incompatible: HashMap<String, mod_config::ModEntry> = HashMap::new();
    for spec in mods_cfg.mods {
        if !spec.enabled {
            continue;
        }
        if active_tags.is_empty() && mod_has_run_mode_affinity(&spec) {
            continue;
        }

        let is_incompatible = if spec.tags.is_empty() {
            if active_tags
                .iter()
                .any(|active_tag| spec.applies_to_tag(active_tag))
            {
                !spec.is_compatible_for_tags(version, &active_tags)
            } else {
                !spec.is_compatible(version)
            }
        } else {
            if run_mode.is_none() {
                continue;
            }

            active_tags
                .iter()
                .any(|active_tag| spec.applies_to_tag(active_tag))
                && !spec.is_compatible_for_tags(version, &active_tags)
        };

        if !is_incompatible || !remote_mod_has_active_cap(&spec, &active_tags) {
            continue;
        }

        capped_incompatible.insert(normalize_mod_key(&spec.dev, &spec.name), spec);
    }

    if capped_incompatible.is_empty() {
        return Ok(0);
    }

    let mut purged: u64 = 0;

    for (installed_dev, installed_name) in installed {
        let key = normalize_mod_key(&installed_dev, &installed_name);
        let Some(spec) = capped_incompatible.get(&key) else {
            continue;
        };

        let mut removed_any = false;

        if let Some(dir) = mod_dir_for(&plugins, &spec.dev, &spec.name) {
            std::fs::remove_dir_all(&dir).map_err(|e| {
                format!(
                    "failed to remove incompatible capped mod {} ({}): {e}",
                    mod_folder_name(&spec.dev, &spec.name),
                    dir.to_string_lossy()
                )
            })?;
            removed_any = true;
        }

        if let Some(dir) = mod_dir_for(&patchers, &spec.dev, &spec.name) {
            std::fs::remove_dir_all(&dir).map_err(|e| {
                format!(
                    "failed to remove incompatible capped patcher {} ({}): {e}",
                    mod_folder_name(&spec.dev, &spec.name),
                    dir.to_string_lossy()
                )
            })?;
            removed_any = true;
        }

        if !removed_any {
            continue;
        }

        purged = purged.saturating_add(1);
        let mod_label = mod_folder_name(&spec.dev, &spec.name);
        log::info!(
            "Purged incompatible capped mod {mod_label} from v{version} while checking installed mods"
        );
    }

    Ok(purged)
}

fn is_safe_rel_path(rel: &std::path::Path) -> bool {
    use std::path::Component;
    rel.components().all(|c| match c {
        Component::Normal(_) => true,
        _ => false, // reject Prefix/RootDir/CurDir/ParentDir
    })
}

fn version_dir(app: &tauri::AppHandle, version: u32) -> Result<std::path::PathBuf, String> {
    Ok(storage::versions_dir(app)?.join(format!("v{version}")))
}

fn version_config_dir(app: &tauri::AppHandle, version: u32) -> Result<std::path::PathBuf, String> {
    Ok(version_dir(app, version)?.join("BepInEx").join("config"))
}

fn parse_font_assets_path_from_cfg(cfg_text: &str) -> Option<String> {
    let mut in_path_section = false;

    for raw_line in cfg_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            in_path_section = line[1..line.len() - 1].trim().eq_ignore_ascii_case("Path");
            continue;
        }

        if !in_path_section {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("FontAssetsPath") {
            continue;
        }

        let value = value.trim().trim_matches('"');
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }

    None
}

fn fontpatcher_assets_dir_for_version(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<std::path::PathBuf, String> {
    let cfg_dir = version_config_dir(app, version)?;
    let default_dir = cfg_dir.join("FontPatcher").join("default");
    let cfg_path = cfg_dir.join("lekakid.lcfontpatcher.cfg");

    if !cfg_path.exists() {
        return Ok(default_dir);
    }

    let cfg_text = std::fs::read_to_string(&cfg_path).map_err(|e| {
        format!(
            "failed to read fontpatcher config {}: {e}",
            cfg_path.to_string_lossy()
        )
    })?;

    let Some(raw_path) = parse_font_assets_path_from_cfg(&cfg_text) else {
        return Ok(default_dir);
    };

    if raw_path.eq_ignore_ascii_case("FontPatcher\\default")
        || raw_path.eq_ignore_ascii_case("FontPatcher/default")
    {
        return Ok(default_dir);
    }

    let rel_path = std::path::Path::new(&raw_path);
    if rel_path.is_absolute() {
        return Ok(rel_path.to_path_buf());
    }

    Ok(cfg_dir.join(rel_path))
}

fn sync_fontpatcher_with_assets_for_version(
    app: &tauri::AppHandle,
    version: u32,
    forced_disabled: bool,
    forced_enabled: bool,
) -> Result<(), String> {
    let assets_dir = fontpatcher_assets_dir_for_version(app, version)?;
    let assets_available = assets_dir.is_dir();
    let disabled = read_disablemod(app)?
        .mods
        .contains(&normalize_mod_id("LeKAKiD", "FontPatcher"));

    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    sync_fontpatcher_files(
        &[plugins.as_path(), patchers.as_path()],
        assets_available,
        disabled,
        forced_disabled,
        forced_enabled,
    )
}

fn sync_fontpatcher_files(
    roots: &[&Path],
    assets_available: bool,
    disabled: bool,
    forced_disabled: bool,
    forced_enabled: bool,
) -> Result<(), String> {
    let enabled = assets_available && (forced_enabled || (!disabled && !forced_disabled));
    for root in roots {
        if let Some(dir) = mod_dir_for(root, "LeKAKiD", "FontPatcher") {
            set_mod_files_old_suffix(&dir, enabled)?;
        }
    }

    Ok(())
}

fn ensure_wesley_moonscripts_cfg(
    app: &tauri::AppHandle,
    version: u32,
    lock_moons: bool,
) -> Result<(), String> {
    // Only meaningful for the Wesley preset (v69+).
    if version < 69 {
        return Ok(());
    }

    let cfg_dir = version_config_dir(app, version)?;
    std::fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;

    let cfg_path = cfg_dir.join("JacobG5.WesleyMoonScripts.cfg");
    if cfg_path.exists() {
        // Preserve everything else in the file and only update LockMoons.
        let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&bytes);

        let mut changed = false;
        let mut out = String::with_capacity(text.len());
        let desired_value = if lock_moons { "true" } else { "false" };

        for seg in text.split_inclusive(['\n', '\r']) {
            // Preserve original newline sequence; only edit the assignment line.
            let (line, nl) = if seg.ends_with("\r\n") {
                (seg.trim_end_matches("\r\n"), "\r\n")
            } else if seg.ends_with('\n') {
                (seg.trim_end_matches('\n'), "\n")
            } else if seg.ends_with('\r') {
                (seg.trim_end_matches('\r'), "\r")
            } else {
                (seg, "")
            };

            let trimmed = line.trim_start();
            let indent_len = line.len().saturating_sub(trimmed.len());
            let indent = &line[..indent_len];

            if trimmed.starts_with("LockMoons") {
                if let Some(eq_idx) = trimmed.find('=') {
                    let (left, right_all) = trimmed.split_at(eq_idx);
                    let right_all = right_all.trim_start_matches('=');

                    // Keep inline comments if any.
                    let (right, comment) = match right_all.find('#') {
                        Some(i) => (&right_all[..i], &right_all[i..]),
                        None => (right_all, ""),
                    };

                    if left.trim() == "LockMoons" {
                        if !right.trim().eq_ignore_ascii_case(desired_value) {
                            out.push_str(indent);
                            out.push_str("LockMoons = ");
                            out.push_str(desired_value);
                            out.push_str(comment);
                            out.push_str(nl);
                            changed = true;
                            continue;
                        }
                    }
                }
            }

            out.push_str(line);
            out.push_str(nl);
        }

        if changed {
            std::fs::write(&cfg_path, out).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }

    let content = format!(
        "## Settings file was created by plugin WesleyMoonScripts v1.1.6\n## Plugin GUID: JacobG5.WesleyMoonScripts\n\n[Core]\n\n## Locks moons that have progression integration set up to enable playing the campaign.\n# Setting type: Boolean\n# Default value: true\nLockMoons = {}\n\n",
        if lock_moons { "true" } else { "false" }
    );

    std::fs::write(&cfg_path, content).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn ensure_reverb_trigger_fix_cfg(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(), String> {
    let plugins = plugins_dir(app, version)?;
    if mod_dir_for(&plugins, "JacobG5", "ReverbTriggerFix").is_none() {
        return Ok(());
    }

    let cfg_dir = version_config_dir(app, version)?;
    std::fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;

    let cfg_path = cfg_dir.join("JacobG5.ReverbTriggerFix.cfg");
    let baseline = "## Settings file was created by plugin ReverbTriggerFix v0.3.0\n## Plugin GUID: JacobG5.ReverbTriggerFix\n\n[Core]\n\n## Disables all reverb trigger modifications.\n## Requires a lobby restart to apply.\n## Game restart *not* required.\n# Setting type: Boolean\n# Default value: false\ndisableMod = false\n\n[Debug]\n\n## Logs more info to the console when enabled.\n## \n## *THIS WILL SPAM YOUR CONSOLE DEPENDING ON YOUR OTHER SETTINGS*\n# Setting type: Boolean\n# Default value: false\nextendedLogging = false\n\n[Experimental]\n\n## I'm not sure why reverb triggers run their calculations every frame when as far as I can tell they only need to run their changes when something enters their collider.\n## I'm leaving this as an experimental toggle because it seems to be very buggy atm.\n## \n## Feel free to try it if you wish. If you're experiencing problems then turn it back off.\n# Setting type: Boolean\n# Default value: false\nTriggerOnEnter = true\n";

    if !cfg_path.exists() {
        std::fs::write(&cfg_path, baseline).map_err(|e| e.to_string())?;
        return Ok(());
    }

    let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);

    let mut changed = false;
    let mut saw_key = false;
    let mut out = String::with_capacity(text.len() + 128);

    for seg in text.split_inclusive(['\n', '\r']) {
        let (line, nl) = if seg.ends_with("\r\n") {
            (seg.trim_end_matches("\r\n"), "\r\n")
        } else if seg.ends_with('\n') {
            (seg.trim_end_matches('\n'), "\n")
        } else if seg.ends_with('\r') {
            (seg.trim_end_matches('\r'), "\r")
        } else {
            (seg, "")
        };

        let trimmed = line.trim_start();
        let indent_len = line.len().saturating_sub(trimmed.len());
        let indent = &line[..indent_len];

        if let Some(eq_idx) = trimmed.find('=') {
            let (left, right_all) = trimmed.split_at(eq_idx);
            if left.trim().eq_ignore_ascii_case("triggerOnEnter") {
                saw_key = true;
                let right_all = right_all.trim_start_matches('=');
                let (right, comment) = match right_all.find('#') {
                    Some(i) => (&right_all[..i], &right_all[i..]),
                    None => (right_all, ""),
                };

                if !left.trim().eq("TriggerOnEnter") || !right.trim().eq_ignore_ascii_case("true") {
                    out.push_str(indent);
                    out.push_str("TriggerOnEnter = true");
                    out.push_str(comment);
                    out.push_str(nl);
                    changed = true;
                    continue;
                }
            }
        }

        out.push_str(line);
        out.push_str(nl);
    }

    if !saw_key {
        if !out.ends_with('\n') && !out.ends_with("\r\n") && !out.ends_with('\r') {
            out.push('\n');
        }
        out.push_str("\n[Experimental]\n\n");
        out.push_str("## I'm not sure why reverb triggers run their calculations every frame when as far as I can tell they only need to run their changes when something enters their collider.\n");
        out.push_str("## I'm leaving this as an experimental toggle because it seems to be very buggy atm.\n");
        out.push_str("## \n");
        out.push_str("## Feel free to try it if you wish. If you're experiencing problems then turn it back off.\n");
        out.push_str("# Setting type: Boolean\n");
        out.push_str("# Default value: false\n");
        out.push_str("TriggerOnEnter = true\n");
        changed = true;
    }

    if changed {
        std::fs::write(&cfg_path, out).map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn replace_cfg_bool_assignment(text: &str, key: &str, desired_value: bool) -> (String, bool) {
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    let desired = if desired_value { "true" } else { "false" };

    for seg in text.split_inclusive(['\n', '\r']) {
        let (line, nl) = if seg.ends_with("\r\n") {
            (seg.trim_end_matches("\r\n"), "\r\n")
        } else if seg.ends_with('\n') {
            (seg.trim_end_matches('\n'), "\n")
        } else if seg.ends_with('\r') {
            (seg.trim_end_matches('\r'), "\r")
        } else {
            (seg, "")
        };

        let trimmed = line.trim_start();
        let indent_len = line.len().saturating_sub(trimmed.len());
        let indent = &line[..indent_len];

        if let Some(eq_idx) = trimmed.find('=') {
            let (left, right_all) = trimmed.split_at(eq_idx);
            if left.trim().eq_ignore_ascii_case(key) {
                let right_all = right_all.trim_start_matches('=');
                let (right, comment) = match right_all.find('#') {
                    Some(i) => (&right_all[..i], &right_all[i..]),
                    None => (right_all, ""),
                };

                if !right.trim().eq_ignore_ascii_case(desired) {
                    out.push_str(indent);
                    out.push_str(left.trim());
                    out.push_str(" = ");
                    out.push_str(desired);
                    out.push_str(comment);
                    out.push_str(nl);
                    changed = true;
                    continue;
                }
            }
        }

        out.push_str(line);
        out.push_str(nl);
    }

    (out, changed)
}

fn ensure_unity_explorer_eventsystem_override_in_dir(
    config_dir: &std::path::Path,
) -> Result<bool, String> {
    let cfg_path = config_dir.join("com.sinai.unityexplorer.cfg");
    if !cfg_path.exists() {
        return Ok(false);
    }

    let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let (updated, changed) =
        replace_cfg_bool_assignment(&text, "Disable EventSystem override", true);
    if changed {
        std::fs::write(&cfg_path, updated).map_err(|e| e.to_string())?;
    }

    Ok(changed)
}

fn migrate_disablemod_v6_unity_explorer_cfg(app: &tauri::AppHandle) -> Result<(), String> {
    let mut config_dirs = vec![shared_config_dir(app)?];

    for version in list_installed_versions(app.clone())? {
        config_dirs.push(version_config_dir(app, version)?);
    }

    let mut seen = HashSet::new();
    for config_dir in config_dirs {
        let key = std::fs::canonicalize(&config_dir)
            .unwrap_or(config_dir.clone())
            .to_string_lossy()
            .to_lowercase();
        if !seen.insert(key) {
            continue;
        }

        if let Err(e) = ensure_unity_explorer_eventsystem_override_in_dir(&config_dir) {
            log::warn!(
                "Failed to migrate UnityExplorer config in {}: {e}",
                config_dir.to_string_lossy()
            );
        }
    }

    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
struct HqolDontStoreBackupEntry {
    file_name: String,
    rhs: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct HqolDontStoreBackup {
    version: u32,
    files: Vec<HqolDontStoreBackupEntry>,
}

fn hqol_dont_store_backup_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("hqol_wesley_dont_store_backup.json"))
}

fn read_hqol_dont_store_backup(
    app: &tauri::AppHandle,
) -> Result<Option<HqolDontStoreBackup>, String> {
    let path = hqol_dont_store_backup_path(app)?;
    if !path.exists() {
        return Ok(None);
    }

    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    match serde_json::from_str::<HqolDontStoreBackup>(&text) {
        Ok(backup) => Ok(Some(backup)),
        Err(e) => {
            log::warn!("Failed to parse HQoL Wesley dont-store backup, clearing stale file: {e}");
            let _ = std::fs::remove_file(&path);
            Ok(None)
        }
    }
}

fn write_hqol_dont_store_backup(
    app: &tauri::AppHandle,
    backup: Option<&HqolDontStoreBackup>,
) -> Result<(), String> {
    let path = hqol_dont_store_backup_path(app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    if let Some(backup) = backup {
        let json = serde_json::to_string_pretty(backup).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn extract_hqol_dont_store_rhs(text: &str) -> Option<String> {
    let mut in_general = false;

    for seg in text.split_inclusive(['\n', '\r']) {
        let line = if seg.ends_with("\r\n") {
            seg.trim_end_matches("\r\n")
        } else if seg.ends_with('\n') {
            seg.trim_end_matches('\n')
        } else if seg.ends_with('\r') {
            seg.trim_end_matches('\r')
        } else {
            seg
        };

        let trimmed = line.trim_start();
        let trimmed_all = line.trim();

        if trimmed_all.starts_with('[') && trimmed_all.ends_with(']') {
            in_general = trimmed_all.eq_ignore_ascii_case("[General]");
        }

        if !in_general {
            continue;
        }

        let Some(eq_idx) = trimmed.find('=') else {
            continue;
        };
        let (left, _) = trimmed.split_at(eq_idx);
        if left.trim() == "Dont store list" {
            return Some(trimmed[eq_idx + 1..].to_string());
        }
    }

    None
}

fn replace_hqol_dont_store_rhs(text: &str, replacement_rhs: &str) -> (String, bool) {
    let mut changed = false;
    let mut in_general = false;
    let mut out = String::with_capacity(text.len() + replacement_rhs.len());

    for seg in text.split_inclusive(['\n', '\r']) {
        let (line, nl) = if seg.ends_with("\r\n") {
            (seg.trim_end_matches("\r\n"), "\r\n")
        } else if seg.ends_with('\n') {
            (seg.trim_end_matches('\n'), "\n")
        } else if seg.ends_with('\r') {
            (seg.trim_end_matches('\r'), "\r")
        } else {
            (seg, "")
        };

        let trimmed = line.trim_start();
        let trimmed_all = line.trim();

        if trimmed_all.starts_with('[') && trimmed_all.ends_with(']') {
            in_general = trimmed_all.eq_ignore_ascii_case("[General]");
        }

        if in_general {
            if let Some(eq_idx) = trimmed.find('=') {
                let (left, _) = trimmed.split_at(eq_idx);
                if left.trim() == "Dont store list" {
                    let indent_len = line.len().saturating_sub(trimmed.len());
                    let indent = &line[..indent_len];
                    let current_rhs = &trimmed[eq_idx + 1..];
                    changed |= current_rhs != replacement_rhs;
                    out.push_str(indent);
                    out.push_str("Dont store list =");
                    out.push_str(replacement_rhs);
                    out.push_str(nl);
                    continue;
                }
            }
        }

        out.push_str(line);
        out.push_str(nl);
    }

    (out, changed)
}

fn wesley_hqol_dont_store_rhs(current_rhs: &str) -> String {
    let comment = current_rhs
        .find('#')
        .map(|idx| &current_rhs[idx..])
        .unwrap_or("");
    let leading_ws_len = current_rhs.len() - current_rhs.trim_start().len();
    let leading_ws = &current_rhs[..leading_ws_len];
    let prefix = if leading_ws.is_empty() {
        " "
    } else {
        leading_ws
    };

    format!(
        "{}{}{}",
        prefix,
        WESLEY_HQOL_DONT_STORE_ITEMS.join(", "),
        comment
    )
}

fn apply_wesley_hqol_dont_store_override(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(), String> {
    let _ = restore_hqol_wesley_dont_store_backup_if_present(app)?;

    let cfg_dir = version_config_dir(app, version)?;
    let mut backup = HqolDontStoreBackup {
        version,
        files: vec![],
    };

    for file_name in HQOL_DONT_STORE_CFG_FILES {
        let cfg_path = cfg_dir.join(file_name);
        if !cfg_path.exists() {
            continue;
        }

        let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&bytes);
        let Some(current_rhs) = extract_hqol_dont_store_rhs(&text) else {
            continue;
        };

        backup.files.push(HqolDontStoreBackupEntry {
            file_name: file_name.to_string(),
            rhs: current_rhs.clone(),
        });

        let override_rhs = wesley_hqol_dont_store_rhs(&current_rhs);
        let (updated, changed) = replace_hqol_dont_store_rhs(&text, &override_rhs);
        if changed {
            std::fs::write(&cfg_path, updated).map_err(|e| e.to_string())?;
        }
    }

    if backup.files.is_empty() {
        write_hqol_dont_store_backup(app, None)?;
    } else {
        write_hqol_dont_store_backup(app, Some(&backup))?;
    }

    Ok(())
}

pub(crate) fn restore_hqol_wesley_dont_store_backup_if_present(
    app: &tauri::AppHandle,
) -> Result<bool, String> {
    let Some(backup) = read_hqol_dont_store_backup(app)? else {
        return Ok(false);
    };

    let cfg_dir = version_config_dir(app, backup.version)?;
    let mut restored = false;

    for entry in &backup.files {
        let cfg_path = cfg_dir.join(&entry.file_name);
        if !cfg_path.exists() {
            continue;
        }

        let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&bytes);
        let (updated, changed) = replace_hqol_dont_store_rhs(&text, &entry.rhs);
        if changed {
            std::fs::write(&cfg_path, updated).map_err(|e| e.to_string())?;
            restored = true;
        }
    }

    write_hqol_dont_store_backup(app, None)?;
    Ok(restored)
}

fn ensure_weather_registry_cfg(app: &tauri::AppHandle, version: u32) -> Result<(), String> {
    // Only meaningful for the Wesley preset (v69+). Never overwrite entire configs.
    if version < 69 {
        return Ok(());
    }

    let cfg_dir = version_config_dir(app, version)?;
    std::fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;

    let cfg_path = cfg_dir.join("mrov.WeatherRegistry.cfg");
    let desired_first_day = "true";
    let desired_algo = "Hybrid";

    // If missing, create using the provided baseline.
    if !cfg_path.exists() {
        let content = r#"## Settings file was created by plugin WeatherRegistry v0.7.5
## Plugin GUID: mrov.WeatherRegistry

[|General]

## Enable colored weathers on map screen
# Setting type: Boolean
# Default value: true
Colored Weathers = true

## Display planet videos on map screen
# Setting type: Boolean
# Default value: true
Planet Videos = true

## Show weather multipliers on map screen
# Setting type: Boolean
# Default value: false
Show Weather Multipliers = false

## Use Registry's scrap multipliers. Disable if you prefer to use other mod's multiplier settings.
# Setting type: Boolean
# Default value: true
Scrap multipliers = true

[|Logging]

## Select which logs to show.
# Setting type: LoggingType
# Default value: Basic
# Acceptable values: Basic, Debug, Developer
Display Log Levels = Basic

[|WeatherSelection]

## Select the algorithm to use during weather selection.
# Setting type: WeatherAlgorithm
# Default value: Registry
# Acceptable values: Registry, Vanilla, Hybrid
Weather Selection Algorithm = Hybrid

## If enabled, the first day will always have clear weather, on all planets, regardless of the selected algorithm.
# Setting type: Boolean
# Default value: false
First Day Clear Weather = true

[Modded Weather: Earthquakes]

## The default weight of this weather
# Setting type: Int32
# Default value: 40
# Acceptable value range: From 0 to 10000
Default weight = 40

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1.1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1.1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;Galetry;Calist;Berunah
Level filter = Company;Galetry;Calist;Berunah

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50
Level weights = MoonName@50

## Semicolon-separated list of weather-to-weather weights - if previous day was Earthquakes, next day should have weights:
# Setting type: String
# Default value: WeatherName@50
WeatherToWeather weights = WeatherName@50

[Modded Weather: Forsaken]

## The default weight of this weather
# Setting type: Int32
# Default value: 30
# Acceptable value range: From 0 to 10000
Default weight = 30

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1.2
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1.2

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1.2
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1.2

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;Galetry;Berunah;Calist;Repress;Cosmocos
Level filter = Company;Galetry;Berunah;Calist;Repress;Cosmocos

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@20
Level weights = MoonName@20

## Semicolon-separated list of weather-to-weather weights - if previous day was Forsaken, next day should have weights:
# Setting type: String
# Default value: WeatherName@20
WeatherToWeather weights = WeatherName@20

[Modded Weather: Hallowed]

## The default weight of this weather
# Setting type: Int32
# Default value: 8
# Acceptable value range: From 0 to 10000
Default weight = 8

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;Galetry;Calist;Berunah;Asteroid-13;Thalasso;Roart;Repress;Cosmocos
Level filter = Company;Galetry;Calist;Berunah;Asteroid-13;Thalasso;Roart;Repress;Cosmocos

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@8
Level weights = MoonName@8

## Semicolon-separated list of weather-to-weather weights - if previous day was Hallowed, next day should have weights:
# Setting type: String
# Default value: WeatherName@8
WeatherToWeather weights = WeatherName@8

[Modded Weather: Hurricane]

## The default weight of this weather
# Setting type: Int32
# Default value: 80
# Acceptable value range: From 0 to 10000
Default weight = 80

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;Galetry;Calist;Berunah;Asteroid-13,Roart;Repress;Cosmocos
Level filter = Company;Galetry;Calist;Berunah;Asteroid-13,Roart;Repress;Cosmocos

## Semicolon-separated list of level weights
# Setting type: String
# Default value: WeatherName@20
Level weights = WeatherName@20

## Semicolon-separated list of weather-to-weather weights - if previous day was Hurricane, next day should have weights:
# Setting type: String
# Default value: WeatherName@20
WeatherToWeather weights = WeatherName@20

[Vanilla Weather: DustClouds]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Dust Clouds, next day should have weights:
# Setting type: String
# Default value: WeatherName@50
WeatherToWeather weights = WeatherName@50

[Vanilla Weather: Eclipsed]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Eclipsed, next day should have weights:
# Setting type: String
# Default value: None@300; Rainy@40; Stormy@16; Flooded@20; Foggy@60; Eclipsed@10;
WeatherToWeather weights = None@300; Rainy@40; Stormy@16; Flooded@20; Foggy@60; Eclipsed@10;

[Vanilla Weather: Flooded]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Flooded, next day should have weights:
# Setting type: String
# Default value: None@160; Rainy@60; Stormy@50; Flooded@10; Foggy@60; Eclipsed@40;
WeatherToWeather weights = None@160; Rainy@60; Stormy@50; Flooded@10; Foggy@60; Eclipsed@40;

[Vanilla Weather: Foggy]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Foggy, next day should have weights:
# Setting type: String
# Default value: None@200; Rainy@60; Stormy@50; Flooded@10; Foggy@30; Eclipsed@20;
WeatherToWeather weights = None@200; Rainy@60; Stormy@50; Flooded@10; Foggy@30; Eclipsed@20;

[Vanilla Weather: None]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was None, next day should have weights:
# Setting type: String
# Default value: None@160; Rainy@100; Stormy@70; Flooded@20; Foggy@40; Eclipsed@10;
WeatherToWeather weights = None@160; Rainy@100; Stormy@70; Flooded@20; Foggy@40; Eclipsed@10;

[Vanilla Weather: Rainy]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Rainy, next day should have weights:
# Setting type: String
# Default value: None@100; Rainy@60; Stormy@40; Flooded@30; Foggy@50; Eclipsed@20;
WeatherToWeather weights = None@100; Rainy@60; Stormy@40; Flooded@30; Foggy@50; Eclipsed@20;

[Vanilla Weather: Stormy]

## The default weight of this weather
# Setting type: Int32
# Default value: 100
# Acceptable value range: From 0 to 10000
Default weight = 100

## Multiplier for the amount of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap amount multiplier = 1

## Multiplier for the value of scrap spawned
# Setting type: Single
# Default value: 1
# Acceptable value range: From 0 to 100
Scrap value multiplier = 1

## Whether to make the filter a whitelist (false is blacklist, true is whitelist)
# Setting type: Boolean
# Default value: false
Filtering option = false

## Semicolon-separated list of level names to filter (use `Filtering Option` config to select filter type)
# Setting type: String
# Default value: Company;
Level filter = Company;

## Semicolon-separated list of level weights
# Setting type: String
# Default value: MoonName@50;
Level weights = MoonName@50;

## Semicolon-separated list of weather-to-weather weights - if previous day was Stormy, next day should have weights:
# Setting type: String
# Default value: None@160; Rainy@110; Stormy@10; Flooded@120; Foggy@20; Eclipsed@80;
WeatherToWeather weights = None@160; Rainy@110; Stormy@10; Flooded@120; Foggy@20; Eclipsed@80;




[|WeatherSelection]
First Day Clear Weather = true
Weather Selection Algorithm = Hybrid
"#;

        std::fs::write(&cfg_path, content).map_err(|e| e.to_string())?;
        return Ok(());
    }

    // If exists: enforce only these two keys (preserve everything else).
    let bytes = std::fs::read(&cfg_path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);

    let mut changed = false;
    let mut saw_first_day = false;
    let mut saw_algo = false;
    let mut out = String::with_capacity(text.len());

    for seg in text.split_inclusive(['\n', '\r']) {
        let (line, nl) = if seg.ends_with("\r\n") {
            (seg.trim_end_matches("\r\n"), "\r\n")
        } else if seg.ends_with('\n') {
            (seg.trim_end_matches('\n'), "\n")
        } else if seg.ends_with('\r') {
            (seg.trim_end_matches('\r'), "\r")
        } else {
            (seg, "")
        };

        let trimmed = line.trim_start();
        let indent_len = line.len().saturating_sub(trimmed.len());
        let indent = &line[..indent_len];

        let mut handled = false;
        for (key, desired, flag) in [
            (
                "First Day Clear Weather",
                desired_first_day,
                &mut saw_first_day,
            ),
            ("Weather Selection Algorithm", desired_algo, &mut saw_algo),
        ] {
            if trimmed.starts_with(key) {
                if let Some(eq_idx) = trimmed.find('=') {
                    let (left, right_all) = trimmed.split_at(eq_idx);
                    if left.trim() == key {
                        let right_all = right_all.trim_start_matches('=');
                        let (right, comment) = match right_all.find('#') {
                            Some(i) => (&right_all[..i], &right_all[i..]),
                            None => (right_all, ""),
                        };
                        *flag = true;
                        if right.trim() != desired {
                            out.push_str(indent);
                            out.push_str(key);
                            out.push_str(" = ");
                            out.push_str(desired);
                            out.push_str(comment);
                            out.push_str(nl);
                            changed = true;
                        } else {
                            out.push_str(line);
                            out.push_str(nl);
                        }
                        handled = true;
                        break;
                    }
                }
            }
        }
        if handled {
            continue;
        }

        out.push_str(line);
        out.push_str(nl);
    }

    if !saw_first_day || !saw_algo {
        // Append a minimal section at end if missing.
        if !out.ends_with('\n') && !out.ends_with("\r\n") && !out.ends_with('\r') {
            out.push('\n');
        }
        out.push_str("\n[|WeatherSelection]\n");
        if !saw_first_day {
            out.push_str("First Day Clear Weather = true\n");
        }
        if !saw_algo {
            out.push_str("Weather Selection Algorithm = Hybrid\n");
        }
        changed = true;
    }

    if changed {
        std::fs::write(&cfg_path, out).map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn find_file_named(
    root: &std::path::Path,
    target_name: &str,
    max_depth: usize,
) -> Option<std::path::PathBuf> {
    let target_lower = target_name.to_lowercase();
    let mut stack: Vec<(std::path::PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth {
            continue;
        }
        let rd = std::fs::read_dir(&dir).ok()?;
        for e in rd.flatten() {
            let path = e.path();
            let ft = e.file_type().ok()?;
            if ft.is_dir() {
                stack.push((path, depth + 1));
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let name = path.file_name().and_then(|s| s.to_str())?;
            if name.to_lowercase() == target_lower {
                return Some(path);
            }
        }
    }
    None
}

fn plugins_dir(app: &tauri::AppHandle, version: u32) -> Result<std::path::PathBuf, String> {
    Ok(version_dir(app, version)?.join("BepInEx").join("plugins"))
}

fn patchers_dir(app: &tauri::AppHandle, version: u32) -> Result<std::path::PathBuf, String> {
    Ok(version_dir(app, version)?.join("BepInEx").join("patchers"))
}

fn mod_folder_name(dev: &str, name: &str) -> String {
    format!("{dev}-{name}")
}

fn mod_dir_for(plugins_dir: &std::path::Path, dev: &str, name: &str) -> Option<std::path::PathBuf> {
    // Fast paths (common on Windows; case-insensitive FS).
    let direct = plugins_dir.join(mod_folder_name(dev, name));
    if direct.exists() {
        return Some(direct);
    }

    let dev_l = dev.trim().to_lowercase();
    let name_l = name.trim().to_lowercase();
    let lowered = plugins_dir.join(mod_folder_name(&dev_l, &name_l));
    if lowered.exists() {
        return Some(lowered);
    }

    // Fallback: scan directories and match case-insensitively.
    let target = mod_folder_name(&dev_l, &name_l);
    let Ok(rd) = std::fs::read_dir(plugins_dir) else {
        return None;
    };
    for e in rd.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if folder.to_lowercase() == target {
            return Some(path);
        }
    }
    None
}

fn find_mod_icon_src(mod_dir: &std::path::Path) -> Option<String> {
    for file_name in ["icon.png", "icon.png.old"] {
        let path = mod_dir.join(file_name);
        if path.is_file() {
            let bytes = std::fs::read(path).ok()?;
            use base64::Engine as _;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            return Some(format!("data:image/png;base64,{encoded}"));
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct DisabledMod {
    dev: String,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstalledModVersion {
    dev: String,
    name: String,
    version: String,
    icon_path: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DisableModFile {
    version: u32,
    mods: Vec<DisabledMod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SteamOverlayConfig {
    enabled: bool,
    steam_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct SteamOverlayConfigDto {
    enabled: bool,
    steam_path: Option<String>,
    resolved_steam_path: Option<String>,
}

impl Default for SteamOverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            steam_path: None,
        }
    }
}

impl SteamOverlayConfig {
    fn into_dto(self) -> SteamOverlayConfigDto {
        #[cfg(target_os = "windows")]
        let resolved_steam_path = get_windows_steam_install_path(self.steam_path.as_deref())
            .map(|path| path.to_string_lossy().to_string());
        #[cfg(not(target_os = "windows"))]
        let resolved_steam_path = None;

        SteamOverlayConfigDto {
            enabled: self.enabled,
            steam_path: self.steam_path,
            resolved_steam_path,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct GameOverlayConfig {
    general: GameOverlayGeneralConfig,
    crosshair: CrosshairConfig,
    widgets: HashMap<String, OverlayWidgetPosition>,
    module_settings: HashMap<String, serde_json::Value>,
    end_summary: EndSummaryConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct GameOverlayGeneralConfig {
    enabled: bool,
    backend: GameOverlayBackend,
    #[serde(default)]
    backend_migration_version: u32,
    inject_all_processes: bool,
    use_stream_overlays_api: bool,
    obs_capture_armed: bool,
    overlay_key: String,
    end_summary_duration_ms: u64,
    monitor_interval_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum GameOverlayBackend {
    Auto,
    Native,
    Legacy,
    Off,
}

impl GameOverlayBackend {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Native => "native",
            Self::Legacy => "legacy",
            Self::Off => "off",
        }
    }

    fn requests_native(self) -> bool {
        matches!(self, Self::Auto | Self::Native)
    }

    fn allows_legacy_fallback(self) -> bool {
        matches!(self, Self::Auto | Self::Legacy)
    }
}

impl Default for GameOverlayBackend {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Legacy
        } else {
            Self::Native
        }
    }
}

fn migrate_game_overlay_native_backend(cfg: &mut GameOverlayConfig) -> bool {
    if cfg.general.backend_migration_version >= GAME_OVERLAY_NATIVE_BACKEND_MIGRATION_VERSION {
        return false;
    }
    // Configs written before the injected HTML renderer existed either lack a
    // backend or were materialized as Legacy by the transitional build. Move
    // both to Native exactly once; later explicit Legacy choices are kept.
    cfg.general.backend = GameOverlayBackend::default();
    cfg.general.backend_migration_version = GAME_OVERLAY_NATIVE_BACKEND_MIGRATION_VERSION;
    true
}

#[cfg(any(target_os = "windows", test))]
fn should_block_concurrent_native_overlay_launch(
    has_active_game: bool,
    active_native_or_pending: bool,
    native_injection_will_be_attempted: bool,
) -> bool {
    has_active_game && (active_native_or_pending || native_injection_will_be_attempted)
}

#[cfg(any(target_os = "windows", test))]
fn should_promote_native_overlay(
    readiness_succeeded: bool,
    keep_native: bool,
    pid_matches: bool,
    captured_epoch: u64,
    current_epoch: u64,
) -> bool {
    readiness_succeeded && keep_native && pid_matches && captured_epoch == current_epoch
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct CrosshairConfig {
    enabled: bool,
    style: String,
    color: String,
    size: f64,
    thickness: f64,
    gap: f64,
    opacity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct OverlayWidgetPosition {
    x: f64,
    y: f64,
    snap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct EndSummaryConfig {
    position: String,
    duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GameOverlayEndSummaryPayload {
    title: String,
    lines: Vec<String>,
    duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
struct GameOverlayModuleDto {
    id: String,
    file_name: String,
    source: String,
}

const DEFAULT_OVERLAY_MODULES: &[(&str, &str)] = &[
    (
        "crosshair.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Crosshair");
setDescription("Locked center overlay. Size and color are controlled here, while layout dragging stays disabled.");
setLocked(true);
setDefaultPosition({ x: 50, y: 50 });
setCss(`
  .overlay-module-crosshair {
    transform: translate(-50%, -50%);
  }
`);
register("settings", [
  Setting.toggle("enabled", "Enabled", false),
  Setting.key("toggleKey", "Toggle Key", ""),
  Setting.selectMenu("style", "Style", [
    { label: "Plus", value: "plus" },
    { label: "Dot", value: "dot" },
    { label: "Circle", value: "circle" },
    { label: "X", value: "x" },
    { label: "Square", value: "square" }
  ], "plus"),
  Setting.color("color", "Color", "#ffffff"),
  Setting.range("size", "Size", 4, 96, 1, 24),
  Setting.range("thickness", "Thickness", 1, 12, 1, 2),
  Setting.range("gap", "Gap", 0, 32, 1, 5),
  Setting.range("opacity", "Opacity", 0.05, 1, 0.05, 0.9)
]);
let runtimeEnabled = null;
let lastSettingEnabled = null;
function crosshairEnabled(settings, api) {
  const settingEnabled = settings.enabled !== false;
  if (runtimeEnabled == null || lastSettingEnabled !== settingEnabled) {
    runtimeEnabled = settingEnabled;
    lastSettingEnabled = settingEnabled;
  }
  if (settings.toggleKey && api.input.consumePress(settings.toggleKey)) {
    runtimeEnabled = !runtimeEnabled;
  }
  return runtimeEnabled;
}
register("tick", ({ settings, api }) => {
  crosshairEnabled(settings, api);
});
register("visible", ({ settings, api }) => crosshairEnabled(settings, api));
register("renderOverlay", ({ settings }) => {
  const size = Number(settings.size ?? 24);
  const thickness = Number(settings.thickness ?? 2);
  const gap = Number(settings.gap ?? 5);
  const arm = Math.max(1, (size - gap) / 2);
  const color = settings.color ?? "#ffffff";
  const opacity = Number(settings.opacity ?? 0.9);
  const line = `position:absolute;background:${color};opacity:${opacity};`;
  const center = size / 2 - thickness / 2;
  if (settings.style === "dot") {
    return `<div style="width:${size}px;height:${size}px;position:relative"><div style="${line}left:${center}px;top:${center}px;width:${thickness}px;height:${thickness}px;border-radius:999px"></div></div>`;
  }
  if (settings.style === "circle") {
    return `<div style="width:${size}px;height:${size}px;border:${thickness}px solid ${color};opacity:${opacity};border-radius:999px"></div>`;
  }
  if (settings.style === "x") {
    const xLine = `position:absolute;left:${gap / 2}px;top:${center}px;width:${Math.max(1, size - gap)}px;height:${thickness}px;background:${color};opacity:${opacity};transform-origin:center;`;
    return `<div style="position:relative;width:${size}px;height:${size}px"><div style="${xLine}transform:rotate(45deg)"></div><div style="${xLine}transform:rotate(-45deg)"></div></div>`;
  }
  if (settings.style === "square") {
    return `<div style="width:${size}px;height:${size}px;border:${thickness}px solid ${color};opacity:${opacity}"></div>`;
  }
  return `<div style="position:relative;width:${size}px;height:${size}px">
    <div style="${line}left:0;top:${size / 2 - thickness / 2}px;width:${arm}px;height:${thickness}px"></div>
    <div style="${line}right:0;top:${size / 2 - thickness / 2}px;width:${arm}px;height:${thickness}px"></div>
    <div style="${line}left:${size / 2 - thickness / 2}px;top:0;width:${thickness}px;height:${arm}px"></div>
    <div style="${line}left:${size / 2 - thickness / 2}px;bottom:0;width:${thickness}px;height:${arm}px"></div>
  </div>`;
});
"##,
    ),
    (
        "game_timer.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Game Timer");
setDescription("A simple always-on module. The styling lives in this JS file through css.");
setDefaultPosition({ x: 4, y: 6 });
setCss(`
  .overlay-module-game_timer .timer-box {
    min-width: 118px;
    padding: 20px;
  }
  .overlay-module-game_timer .timer-label {
    color: rgba(255,255,255,.52);
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
  }
  .overlay-module-game_timer .timer-value {
    color: white;
    font-size: 24px;
    font-weight: 760;
    line-height: 1.05;
    font-variant-numeric: tabular-nums;
  }
`);
register("settings", [Setting.toggle("enabled", "Enabled", false)]);
register("visible", ({ settings }) => settings.enabled !== false);
register("renderOverlay", ({ context, api }) =>
  `<div class="timer-box"><div class="timer-label">Game Timer</div><div class="timer-value">${api.formatSeconds(context.elapsedSeconds)}</div></div>`
);
"##,
    ),
    (
        "image.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Image");
setDescription("Displays an uploaded image on the overlay.");
setDefaultPosition({ x: 64, y: 16 });
register("settings", [
  Setting.toggle("enabled", "Enabled", false),
  Setting.image("image", "Image", ""),
  Setting.range("width", "Width", 48, 900, 1, 240),
  Setting.range("opacity", "Opacity", 0.05, 1, 0.05, 1),
  Setting.range("radius", "Corner Radius", 0, 48, 1, 0)
]);
register("visible", ({ context, settings }) => settings.enabled !== false && (context.editMode || settings.image));
register("renderOverlay", ({ settings, api }) => {
  const src = String(settings.image ?? "");
  if (!src) {
    return `<div style="border:1px dashed rgba(255,255,255,.25);background:rgba(0,0,0,.45);padding:12px 16px;border-radius:6px;color:rgba(255,255,255,.58);font-size:14px">Upload an image</div>`;
  }
  const width = Math.max(48, Math.min(900, Number(settings.width ?? 240) || 240));
  const opacity = Math.max(0.05, Math.min(1, Number(settings.opacity ?? 1) || 1));
  const radius = Math.max(0, Math.min(48, Number(settings.radius ?? 0) || 0));
  return `<img src="${api.html(src)}" alt="" style="display:block;width:${width}px;max-width:90vw;height:auto;opacity:${opacity};border-radius:${radius}px;" />`;
});
"##,
    ),
    (
        "multi_image_uploads.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Multi Image Uploads");
setDescription("Upload several images in one setting. Each uploaded image becomes its own draggable overlay.");
setDefaultPosition({ x: 60, y: 12 });
register("settings", [
  Setting.toggle("enabled", "Enabled", true),
  Setting.images("images", "Images", []),
  Setting.range("width", "Width", 48, 900, 1, 220),
  Setting.range("opacity", "Opacity", 0.05, 1, 0.05, 1),
  Setting.range("radius", "Corner Radius", 0, 48, 1, 0)
]);
register("visible", ({ context, settings }) => settings.enabled !== false && (context.editMode || (settings.images ?? []).length > 0));
register("renderOverlay", ({ context, settings, api }) => {
  const images = Array.isArray(settings.images) ? settings.images.filter((src) => String(src).startsWith("data:image/")) : [];
  if (images.length === 0) {
    return context.editMode
      ? [{ id: "empty", html: `<div style="border:1px dashed rgba(255,255,255,.25);background:rgba(0,0,0,.45);padding:12px 16px;border-radius:6px;color:rgba(255,255,255,.58);font-size:14px">Upload images</div>` }]
      : [];
  }
  const width = Math.max(48, Math.min(900, Number(settings.width ?? 220) || 220));
  const opacity = Math.max(0.05, Math.min(1, Number(settings.opacity ?? 1) || 1));
  const radius = Math.max(0, Math.min(48, Number(settings.radius ?? 0) || 0));
  return images.map((src, index) => ({
    id: `image-${index + 1}`,
    defaultPosition: { x: 60 + index * 4, y: 12 + index * 8 },
    html: `<img src="${api.html(src)}" alt="" style="display:block;width:${width}px;max-width:90vw;height:auto;opacity:${opacity};border-radius:${radius}px;" />`
  }));
});
"##,
    ),
    (
        "real_bottom_line.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Real Bottom Line");
setDescription("Uses normalized overlay API values to show bottom/top line after a run payload arrives.");
setDefaultPosition({ x: 4, y: 34 });
setCss(`
    .overlay-module-real_bottom_line .rl-card {
      min-width: 210px;
      border: 1px solid rgba(255,255,255,.14);
      border-radius: 6px;
      background: rgba(12,14,18,.86);
      padding: 11px 12px;
    }
    .overlay-module-real_bottom_line .rl-head {
      margin-bottom: 7px;
      color: rgba(255,255,255,.58);
      font-size: 11px;
      font-weight: 700;
      letter-spacing: 0;
      text-transform: uppercase;
    }
    .overlay-module-real_bottom_line .rl-main {
      color: #f5f7ff;
      font-size: 22px;
      font-weight: 750;
      line-height: 1.05;
    }
    .overlay-module-real_bottom_line .rl-grid {
      display: grid;
      gap: 3px;
      margin-top: 8px;
      color: rgba(255,255,255,.72);
      font-size: 12px;
    }
`);
register("settings", [
  Setting.toggle("enabled", "Enabled", false)
]);
register("derive", ({ context, api }) => {
    const stats = context.lcstats;
    if (!stats) return null;
    const scrap = api.scrap.summary();
    const lostScrap = api.intish(scrap.remaining);
    const real = api.intish(stats.totalAvailableValue);
    return {
      moon: scrap.moon || stats.moon || "Unknown",
      collected: api.intish(stats.collectedTotal),
      real,
      topLine: real + lostScrap,
      lostScrap
    };
});
register("visible", ({ context, settings }) => {
    if (settings.enabled === false) return false;
    if (context.editMode) return true;
    return context.lcstatsAgeMs != null && context.lcstatsAgeMs <= Number(context.displayTimeMs ?? 10000);
});
register("renderOverlay", ({ data, api }) => {
    if (!data) {
      return `<div class="rl-card"><div class="rl-head">Real Bottom Line</div><div class="rl-grid">Waiting for LCStatsTracker...</div></div>`;
    }
    return `<div class="rl-card">
      <div class="rl-head">${api.html(data.moon)} - Real Bottom Line</div>
      <div class="rl-main">${api.number(data.real)}</div>
      <div class="rl-grid">
        <div>Collected: ${api.number(data.collected)}</div>
        <div>Top Line: ${api.number(data.topLine)}</div>
        <div>Lost Scrap: ${api.number(data.lostScrap)}</div>
      </div>
    </div>`;
});
"##,
    ),
    (
        "leaderboard.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("Leaderboard");
setDescription("Shows your estimated HighQuotaHQ rank from the latest LCStatsTracker payload.");
setDefaultPosition({ x: 4, y: 18 });
setWrapperClass("rounded border border-white/15 bg-black/70 p-3");
register("settings", [
  Setting.toggle("enabled", "Enabled", false),
  Setting.selectMenu("track", "Track", [
    { label: "Vanilla", value: "vanilla" },
    { label: "Modded", value: "modded" }
  ], "vanilla"),
  Setting.toggle("includeCurrentVersion", "Current Version Only", false),
  Setting.selectMenu("displayMode", "Display Mode", [
    { label: "Detailed", value: "detailed" },
    { label: "Compact", value: "compact" }
  ], "detailed")
]);
register("visible", ({ context, settings }) => {
  if (settings.enabled === false) return false;
  if (context.editMode) return true;
  return context.lcstatsAgeMs != null && context.lcstatsAgeMs <= Number(context.displayTimeMs ?? 10000);
});
register("renderOverlay", ({ context, settings, api }) => {
  const leaderboard = context.leaderboard ?? { status: "idle" };
  if (leaderboard.status === "idle") {
    return `<div class="overlay-title">Leaderboard</div><div class="overlay-line">Waiting for LCStatsTracker...</div>`;
  }
  if (leaderboard.status === "loading") {
    return `<div class="overlay-title">Leaderboard</div><div class="overlay-line">Loading HighQuotaHQ ${api.html(leaderboard.boardType?.toUpperCase() ?? "")}...</div>`;
  }
  if (leaderboard.status === "error") {
    return `<div class="overlay-title">Leaderboard</div><div class="overlay-line">HighQuotaHQ lookup failed</div><div class="overlay-line">${api.html(leaderboard.error)}</div>`;
  }
  if (leaderboard.status === "waiting") {
    return `<div class="overlay-title">Leaderboard</div><div class="overlay-line">${api.html(leaderboard.reason)}</div>`;
  }
  const scoreLabel = leaderboard.metricLabel ?? "Score";
  const nextScore = leaderboard.nextScore != null ? api.number(leaderboard.nextScore) : "None";
  const versionLine = leaderboard.includeCurrentVersion ? `<div class="overlay-line">Version: ${api.html(leaderboard.version)}</div>` : "";
  if (settings.displayMode === "compact") {
    return `<div class="overlay-title">${api.html(leaderboard.boardType.toUpperCase())} #${api.number(leaderboard.rank)}</div>
      <div class="overlay-line">${api.html(scoreLabel)}: ${api.number(leaderboard.score)} / Top: ${leaderboard.top ? api.number(leaderboard.top.score) : "None"}</div>`;
  }
  return `<div class="overlay-title">Leaderboard - ${api.html(leaderboard.boardType.toUpperCase())}</div>
    <div class="overlay-line">${api.html(scoreLabel)}: ${api.number(leaderboard.score)}</div>
    <div class="overlay-line">Rank: #${api.number(leaderboard.rank)} / ${api.number(leaderboard.totalRecords + 1)}</div>
    ${versionLine}
    <div class="overlay-line">Top: ${leaderboard.top ? api.number(leaderboard.top.score) : "None"}</div>
    <div class="overlay-line">Next Below: ${nextScore}</div>`;
});
"##,
    ),
    (
        "end_summary.js",
        r##"/// <reference path="./hq-overlay-module.d.ts" />
// @ts-check

setName("End Summary");
setDescription("Shows a temporary end summary event or a preview while editing layout.");
setDefaultPosition({ x: 72, y: 8 });
setWrapperClass("rounded border border-white/15 bg-black/70 p-3");
register("visible", ({ context }) => context.editMode || !!context.endSummary);
register("renderOverlay", ({ context, api }) => {
  const summary = context.endSummary ?? {
    title: "Run Summary Preview",
    lines: ["Top: #1 12,430", "You: #8 9,180", "Next: #9 8,940"]
  };
  return `<div class="overlay-title">${api.html(summary.title ?? "Run Summary")}</div>${
    (summary.lines ?? []).map((line) => `<div class="overlay-line">${api.html(line)}</div>`).join("")
  }`;
});
"##,
    ),
];

const OVERLAY_MODULE_TYPES_FILE_NAME: &str = "hq-overlay-module.d.ts";
const OVERLAY_MODULE_TYPES_VERSION_FILE_NAME: &str = ".hq-overlay-module-types-version";
const OVERLAY_MODULE_TYPES: &str = r##"type OverlaySettingSchema =
  | { key: string; label: string; type: "boolean"; default?: boolean }
  | { key: string; label: string; type: "color"; default?: string }
  | { key: string; label: string; type: "number"; min?: number; max?: number; step?: number; default?: number }
  | { key: string; label: string; type: "range"; min: number; max: number; step?: number; default?: number }
  | { key: string; label: string; type: "text" | "textarea" | "key" | "image"; default?: string }
  | { key: string; label: string; type: "images"; default?: string[] }
  | { key: string; label: string; type: "select"; options: Array<{ label: string; value: string }>; default?: string };

/** Shortcut strings captured by key buttons, for example "Insert", "Ctrl+Shift+K", or "Ctrl+Shift+*". */
type OverlayShortcutString = string;

type OverlayRegisterType = "metadata" | "settings" | "defaults" | "css" | "visible" | "derive" | "renderOverlay" | "tick" | "lcstats";

type LeaderboardBoardType = "hq" | "sdc" | "smhq";
type LeaderboardCollectionName =
  | "leaderboards_hq" | "leaderboards_sdc" | "leaderboards_smhq"
  | "modded_hq" | "modded_sdc" | "modded_smhq"
  | "lc_modded_brutal_hq" | "lc_modded_brutal_sdc" | "lc_modded_brutal_smhq"
  | "lc_modded_eclipsed_hq" | "lc_modded_eclipsed_smhq"
  | "lc_modded_wesleysmoons_hq" | "lc_modded_wesleysmoons_sdc" | "lc_modded_wesleysmoons_smhq"
  | "lc_modded_classicmoons_hq" | "lc_modded_classicmoons_sdc" | "lc_modded_classicmoons_smhq";

type LeaderboardRun = {
  id?: string;
  collectionName?: LeaderboardCollectionName | string;
  players?: string[];
  version?: string;
  verified?: boolean;
  quotaAmount?: number;
  quotaReached?: number;
  totalScrap?: number;
  moon?: string;
  scrapType?: string;
  videos?: any;
  date?: any;
  verifiedAt?: any;
  verifier?: string;
  [key: string]: any;
};

type LeaderboardState = {
  status: "idle" | "waiting" | "loading" | "ready" | "error";
  error?: string;
  reason?: string;
  track?: "vanilla" | "modded";
  boardType?: LeaderboardBoardType;
  collectionName?: LeaderboardCollectionName | string;
  metricKey?: "quotaAmount" | "totalScrap" | string;
  metricLabel?: string;
  score?: number;
  rank?: number;
  totalRecords?: number;
  top?: { rank: number; score: number; players: string[] } | null;
  next?: LeaderboardRun | null;
  nextScore?: number | null;
  includeCurrentVersion?: boolean;
  playerCount?: number;
  version?: string;
  moon?: string;
  collections: {
    vanilla: Record<LeaderboardBoardType, LeaderboardCollectionName>;
    modded: Record<LeaderboardBoardType, LeaderboardCollectionName>;
    legacyModded: Record<string, Partial<Record<LeaderboardBoardType, LeaderboardCollectionName>>>;
  };
  boardTypes: Record<LeaderboardBoardType, { id: LeaderboardBoardType; name: string; metricLabel: string; metricKey: "quotaAmount" | "totalScrap" }>;
  runFields: string[];
};

type OverlayEndSummary = {
  id?: number;
  title?: string;
  lines?: string[];
  payload?: any;
  expiresAt?: number;
};

type OverlayStreamOverlays = {
  type?: string;
  messageType?: string;
  showOverlay?: boolean;
  crewCount?: number;
  moonName?: string;
  weatherName?: string;
  quotaValue?: number;
  quotaIndex?: number;
  lootValue?: number;
  [key: string]: any;
};

type OverlayScrapItem = {
  /** Normalized scrap display name, for example "Cash Register". */
  name: string;
  /** Scrap value. Missing or unparsable values become 0. */
  value: number;
  /** Original payload item for debugging or advanced modules. */
  raw?: any;
};

type OverlayScrapGroup = {
  /** Shared normalized item name for this group. */
  name: string;
  /** Individual values in this group, sorted high to low. */
  values: number[];
  /** Sum of all values in this group. */
  total: number;
  /** Highest individual value in this group. */
  max: number;
  /** Number of items in this group. */
  count: number;
  /** Original normalized scrap items in this group. */
  items: OverlayScrapItem[];
};

type OverlayScrapSummary = {
  /** Normalized moon/run name, or "Unknown" when unavailable. */
  moon: string;
  /** Normalized scrap left behind. Same value as remaining. */
  total: number | null;
  /** Normalized scrap left behind, or null when unavailable. */
  remaining: number | null;
  /** Missed/remaining scrap items, sorted high value first. */
  items: OverlayScrapItem[];
  /** Missed/remaining scrap items grouped by name, sorted by max desc, total desc, then name asc. */
  groups: OverlayScrapGroup[];
};

type OverlayScrapApi = {
  /** Full normalized end-run scrap summary. */
  summary(): OverlayScrapSummary;
  /** Shortcut for summary().moon. */
  moon(): string;
  /** Shortcut for summary().remaining. */
  remaining(): number | null;
  /** Alias for remaining(). */
  total(): number | null;
  /** Shortcut for summary().items. */
  items(): OverlayScrapItem[];
  /** Shortcut for summary().groups. */
  groups(): OverlayScrapGroup[];
};

type OverlayEnemyCounts = {
  /** Stable catalog id, for example "bracken". */
  id: string;
  /** Human display name, for example "Bracken". */
  name: string;
  /** LCStatsTracker code names and aliases matched for this enemy. */
  names: string[];
  /** Custom Layout style: bool enemies usually display presence, count enemies display counts. */
  kind: "bool" | "count" | string;
  /** Spawn source used for the count. */
  source: OverlayEnemySource;
  /** Best-effort killed count from available payloads. */
  killed: number;
  /** Spawn count from IndoorSpawns, DayTimeSpawns, and/or NightTimeSpawns. */
  spawned: number;
  /** Math.max(0, spawned - killed). */
  alive: number;
  /** True when spawned > 0. */
  present: boolean;
};

/** Spawn groups to read when counting enemies. */
type OverlayEnemySource = "all" | "indoor" | "inside" | "day" | "daytime" | "night" | "nighttime" | "outside";
/** Typed enemy ids, display names, and LCStatsTracker code names accepted by api.enemies helpers. */
type OverlayEnemyName =
  | "jester" | "Jester"
  | "barber" | "Barber" | "Clay Surgeon" | "ClaySurgeon"
  | "bunkerSpider" | "Bunker Spider" | "SandSpider"
  | "bracken" | "Bracken" | "Flowerman"
  | "cadaver" | "Cadaver" | "Cadaver Growth" | "Cadaver Growths"
  | "ghostGirl" | "Ghost Girl" | "Girl"
  | "maneater" | "Maneater" | "CaveDweller"
  | "backwaterGunkfish" | "Backwater Gunkfish" | "Stingray"
  | "coilHead" | "Coil Head" | "Spring"
  | "hoardingBug" | "Hoarding Bug" | "Hoarding bug"
  | "hygrodere" | "Hygrodere" | "Blob"
  | "masked" | "Masked" | "MaskedPlayerEnemy"
  | "snareFlea" | "Snare Flea" | "Centipede"
  | "sporeLizard" | "Spore Lizard" | "Puffer"
  | "thumper" | "Thumper" | "Crawler"
  | "nutcracker" | "Nutcracker"
  | "butler" | "Butler"
  | "manticoil" | "Manticoil" | "Mantacoil"
  | "roamingLocusts" | "Roaming Locusts" | "Docile Locust Bees"
  | "circuitBees" | "Circuit Bees" | "Red Locust Bees"
  | "tulipSnake" | "Tulip Snake" | "FlowerSnake"
  | "giantSapsucker" | "Giant Sapsucker" | "Giant Kiwi"
  | "earthLeviathan" | "Earth Leviathan"
  | "forestGiant" | "Forest Giant" | "ForestGiant"
  | "baboonHawk" | "Baboon Hawk" | "Baboon hawk"
  | "oldBird" | "Old Bird" | "RadMech"
  | "bushWolf" | "Bush Wolf" | "Kidnapper Fox"
  | "feiopar" | "Feiopar"
  | "eyelessDog" | "Eyeless Dog" | "MouthDog";

type OverlayEnemyQuery = {
  /** Optional stable id for your custom/modded enemy. */
  id?: string;
  /** Human display name for your custom/modded enemy. */
  name?: string;
  /** LCStatsTracker names/aliases to match exactly after normalization. */
  names: string[];
  /** Suggested display style for consumers of this query. */
  kind?: "bool" | "count" | string;
  /** Default source to use when no options.source override is supplied. */
  source?: OverlayEnemySource;
};

type OverlayEnemyDefinition = {
  /** Stable catalog id used by OverlayEnemyName. */
  id: string;
  /** Human display name. */
  name: string;
  /** LCStatsTracker code names and aliases. */
  names: string[];
  /** Custom Layout style. */
  kind: "bool" | "count" | string;
  /** Default source used by counts(). */
  source: "all" | "indoor" | "night" | string;
};

type OverlayEnemiesApi = {
  /** Known typed enemy catalog. Use this to render dynamic enemy lists. */
  list(): OverlayEnemyDefinition[];
  /** Full normalized counts for a known enemy name or custom query object. */
  counts(enemy: OverlayEnemyName | OverlayEnemyQuery, options?: { source?: OverlayEnemySource }): OverlayEnemyCounts;
  /** Shortcut for counts(...).spawned. */
  spawned(enemy: OverlayEnemyName | OverlayEnemyQuery, options?: { source?: OverlayEnemySource }): number;
  /** Shortcut for counts(...).killed. */
  killed(enemy: OverlayEnemyName | OverlayEnemyQuery, options?: { source?: OverlayEnemySource }): number;
  /** Shortcut for counts(...).alive. */
  alive(enemy: OverlayEnemyName | OverlayEnemyQuery, options?: { source?: OverlayEnemySource }): number;
  /** Shortcut for counts(...).present. */
  present(enemy: OverlayEnemyName | OverlayEnemyQuery, options?: { source?: OverlayEnemySource }): boolean;
  /** Convenience shortcut for counts("Butler"). */
  butler(options?: { source?: OverlayEnemySource }): OverlayEnemyCounts;
  /** Convenience shortcut for counts("Nutcracker"). */
  nutcracker(options?: { source?: OverlayEnemySource }): OverlayEnemyCounts;
};

type OverlayContext = {
  editMode: boolean;
  controlsOpen: boolean;
  elapsedSeconds: number;
  lcstats: any;
  lcstatsRaw: string | null;
  lcstatsPayload: { raw: string; stats: any } | null;
  lcstatsAgeMs: number | null;
  streamOverlays: OverlayStreamOverlays | null;
  streamOverlay: OverlayStreamOverlays | null;
  streamOverlaysAgeMs: number | null;
  displayTimeMs: number;
  leaderboard: LeaderboardState;
  /** @deprecated Use context.leaderboard. */
  recordChecker: LeaderboardState;
  endSummary: OverlayEndSummary | null;
  events: any[];
  inputSequence: number;
  formatSeconds(totalSeconds: number): string;
  escapeHtml(value: any): string;
  html(value: any): string;
  number(value: any): string;
  stripLcQuote(value: any): any;
  intish(value: any, fallback?: number): number;
  scrap: OverlayScrapApi;
  enemies: OverlayEnemiesApi;
};

type OverlayInputEvent = {
  id: string | number;
  type: "keydown" | "keyup";
  key: string;
  shortcut: OverlayShortcutString;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  source: "window" | "module-key" | "overlay-key" | "global-shortcut" | string;
  receivedAt: number;
};

type OverlayInputApi = {
  down(shortcut: OverlayShortcutString): boolean;
  held(shortcut: OverlayShortcutString): boolean;
  shortcut(shortcut: OverlayShortcutString): boolean;
  pressed(shortcut: OverlayShortcutString): boolean;
  released(shortcut: OverlayShortcutString): boolean;
  /** One-shot key down check. Optional scope lets one module bind the same key to multiple independent actions. */
  consumePress(shortcut: OverlayShortcutString, scope?: string): boolean;
  /** One-shot key release check. Optional scope lets one module bind the same key to multiple independent actions. */
  consumeRelease(shortcut: OverlayShortcutString, scope?: string): boolean;
  events(): OverlayInputEvent[];
  last(): OverlayInputEvent | null;
};

type OverlayHandlerArgs<TData = any> = {
  context: OverlayContext;
  data: TData;
  settings: Record<string, any>;
  config: any;
  api: OverlayModuleApi;
};

type OverlayRenderItem = {
  id?: string;
  html: string | number | null | undefined;
  defaultPosition?: { x: number; y: number };
};

type OverlayModuleApi = {
  id: string;
  formatSeconds(totalSeconds: number): string;
  escapeHtml(value: any): string;
  html(value: any): string;
  number(value: any): string;
  stripLcQuote(value: any): any;
  intish(value: any, fallback?: number): number;
  scrap: OverlayScrapApi;
  enemies: OverlayEnemiesApi;
  className(name?: string): string;
  now(): number;
  input: OverlayInputApi;
  readonly context: OverlayContext | null;
  getLcStats(): any;
  getLcStatsRaw(): string | null;
  getStreamOverlay(): OverlayStreamOverlays | null;
};

declare const Setting: {
  toggle(key: string, label: string, defaultValue?: boolean): OverlaySettingSchema;
  color(key: string, label: string, defaultValue?: string): OverlaySettingSchema;
  number(key: string, label: string, defaultValue?: number, min?: number, max?: number, step?: number): OverlaySettingSchema;
  range(key: string, label: string, min: number, max: number, step?: number, defaultValue?: number): OverlaySettingSchema;
  text(key: string, label: string, defaultValue?: string): OverlaySettingSchema;
  textarea(key: string, label: string, defaultValue?: string): OverlaySettingSchema;
  image(key: string, label: string, defaultValue?: string): OverlaySettingSchema;
  images(key: string, label: string, defaultValue?: string[]): OverlaySettingSchema;
  key(key: string, label: string, defaultValue?: OverlayShortcutString): OverlaySettingSchema;
  hotkey(key: string, label: string, defaultValue?: OverlayShortcutString): OverlaySettingSchema;
  select(key: string, label: string, options: Array<{ label: string; value: string }>, defaultValue?: string): OverlaySettingSchema;
  selectMenu(key: string, label: string, options: Array<{ label: string; value: string }>, defaultValue?: string): OverlaySettingSchema;
};

declare function register(type: "settings", payload: OverlaySettingSchema[]): unknown;
declare function register(type: "defaults" | "metadata", payload: Record<string, any>): unknown;
declare function register(type: "css", payload: string): unknown;
declare function register(type: "visible", payload: (args: OverlayHandlerArgs) => boolean | void): unknown;
declare function register<TData = any>(type: "derive", payload: (args: OverlayHandlerArgs) => TData): unknown;
declare function register<TData = any>(type: "renderOverlay", payload: (args: OverlayHandlerArgs<TData>) => string | number | null | undefined | OverlayRenderItem[]): unknown;
declare function register<TData = any>(type: "tick" | "lcstats", payload: (args: OverlayHandlerArgs<TData>) => unknown): unknown;
declare function register(type: OverlayRegisterType, payload: any): unknown;

declare function setName(name: string): unknown;
declare function setDescription(description: string): unknown;
declare function setLocked(locked?: boolean): unknown;
declare function setDefaultPosition(position: { x: number; y: number }): unknown;
declare function setDefaultSettings(settings: Record<string, any>): unknown;
declare function setWrapperClass(wrapperClass: string): unknown;
declare function setCss(css: string): unknown;

declare const api: OverlayModuleApi;
declare const html: OverlayModuleApi["html"];
declare const formatSeconds: OverlayModuleApi["formatSeconds"];
declare const number: OverlayModuleApi["number"];
declare const intish: OverlayModuleApi["intish"];
"##;

impl Default for CrosshairConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "plus".to_string(),
            color: "#ffffff".to_string(),
            size: 24.0,
            thickness: 2.0,
            gap: 5.0,
            opacity: 0.9,
        }
    }
}

impl Default for GameOverlayGeneralConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            backend: GameOverlayBackend::default(),
            backend_migration_version: GAME_OVERLAY_NATIVE_BACKEND_MIGRATION_VERSION,
            inject_all_processes: false,
            use_stream_overlays_api: false,
            obs_capture_armed: false,
            overlay_key: "Insert".to_string(),
            end_summary_duration_ms: 10_000,
            monitor_interval_ms: GAME_OVERLAY_MONITOR_INTERVAL_DEFAULT_MS,
        }
    }
}

impl Default for OverlayWidgetPosition {
    fn default() -> Self {
        Self {
            x: 50.0,
            y: 50.0,
            snap: true,
        }
    }
}

impl Default for EndSummaryConfig {
    fn default() -> Self {
        Self {
            position: "top-right".to_string(),
            duration_ms: 10_000,
        }
    }
}

impl Default for GameOverlayConfig {
    fn default() -> Self {
        Self {
            general: GameOverlayGeneralConfig::default(),
            crosshair: CrosshairConfig::default(),
            widgets: default_overlay_widget_positions(),
            module_settings: HashMap::new(),
            end_summary: EndSummaryConfig::default(),
        }
    }
}

#[cfg(test)]
mod game_overlay_backend_tests {
    use super::*;

    #[test]
    fn missing_backend_uses_platform_defaults() {
        let general: GameOverlayGeneralConfig = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "overlay_key": "Insert"
        }))
        .unwrap();

        assert_eq!(general.backend, GameOverlayBackend::default());
        assert_eq!(general.backend_migration_version, 0);
        assert!(!general.inject_all_processes);
    }

    #[test]
    fn backend_values_use_the_public_lowercase_contract() {
        for (backend, expected) in [
            (GameOverlayBackend::Auto, "\"auto\""),
            (GameOverlayBackend::Native, "\"native\""),
            (GameOverlayBackend::Legacy, "\"legacy\""),
            (GameOverlayBackend::Off, "\"off\""),
        ] {
            assert_eq!(serde_json::to_string(&backend).unwrap(), expected);
        }
    }

    #[test]
    fn retired_auto_backend_is_sanitized_to_platform_default() {
        let mut config = GameOverlayConfig::default();
        config.general.backend = GameOverlayBackend::Auto;
        let sanitized = sanitize_game_overlay_config(config);
        assert_eq!(sanitized.general.backend, GameOverlayBackend::default());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_uses_legacy_for_windows_overlay_but_preserves_off() {
        let mut config = GameOverlayConfig::default();
        config.general.backend = GameOverlayBackend::Native;
        assert_eq!(
            sanitize_game_overlay_config(config.clone()).general.backend,
            GameOverlayBackend::Legacy
        );
        config.general.backend = GameOverlayBackend::Off;
        assert_eq!(
            sanitize_game_overlay_config(config).general.backend,
            GameOverlayBackend::Off
        );
    }

    #[test]
    fn pre_native_backend_is_migrated_once_but_explicit_legacy_is_preserved() {
        let mut old = GameOverlayConfig::default();
        old.general.backend = GameOverlayBackend::Legacy;
        old.general.backend_migration_version = 0;
        assert!(migrate_game_overlay_native_backend(&mut old));
        assert_eq!(old.general.backend, GameOverlayBackend::default());
        assert_eq!(old.general.backend_migration_version, 1);

        old.general.backend = GameOverlayBackend::Legacy;
        assert!(!migrate_game_overlay_native_backend(&mut old));
        assert_eq!(old.general.backend, GameOverlayBackend::Legacy);
    }

    #[test]
    fn native_overlay_blocks_only_unsafe_concurrent_launches() {
        assert!(!should_block_concurrent_native_overlay_launch(
            false, true, true
        ));
        assert!(!should_block_concurrent_native_overlay_launch(
            true, false, false
        ));
        assert!(should_block_concurrent_native_overlay_launch(
            true, false, true
        ));
        assert!(should_block_concurrent_native_overlay_launch(
            true, true, false
        ));
    }

    #[test]
    fn native_ready_promotion_requires_the_same_transition_epoch() {
        assert!(should_promote_native_overlay(true, true, true, 7, 7));
        assert!(!should_promote_native_overlay(true, true, true, 7, 8));
        assert!(!should_promote_native_overlay(true, false, true, 7, 7));
        assert!(!should_promote_native_overlay(false, true, true, 7, 7));
        assert!(!should_promote_native_overlay(true, true, false, 7, 7));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn polled_overlay_shortcut_emits_only_state_transitions() {
        let down = Mutex::new(HashSet::new());
        assert!(matches!(
            update_game_overlay_shortcut_state(&down, "Insert", true),
            Some(ShortcutState::Pressed)
        ));
        assert!(update_game_overlay_shortcut_state(&down, "Insert", true).is_none());
        assert!(matches!(
            update_game_overlay_shortcut_state(&down, "Insert", false),
            Some(ShortcutState::Released)
        ));
        assert!(update_game_overlay_shortcut_state(&down, "Insert", false).is_none());
    }

    #[test]
    fn native_overlay_uses_app_data_root() {
        let app_data = Path::new("app-data");
        assert_eq!(
            native_overlay_dll_path_for_app_data(app_data),
            app_data.join("hq_overlay.dll")
        );
        assert_eq!(
            native_overlay_version_path_for_app_data(app_data),
            app_data.join("config").join("native_overlay_version.json")
        );
    }

    #[test]
    fn native_overlay_update_status_handles_missing_same_and_different_versions() {
        assert!(native_overlay_update_available(true, None, "1.0.0"));
        assert!(!native_overlay_update_available(
            true,
            Some("1.0.0"),
            "1.0.0"
        ));
        assert!(native_overlay_update_available(
            true,
            Some("0.9.0"),
            "1.0.0"
        ));
        assert!(native_overlay_update_available(
            true,
            Some("2.0.0"),
            "1.0.0"
        ));
        assert!(native_overlay_update_available(
            false,
            Some("1.0.0"),
            "1.0.0"
        ));
    }

    #[test]
    fn corrupt_native_overlay_version_metadata_is_treated_as_missing() {
        for metadata in ["", "{}", r#"{"version":""}"#, r#"{"version":"not-semver"}"#] {
            assert!(parse_installed_native_overlay_version(metadata).is_none());
        }
    }

    #[test]
    fn native_overlay_release_version_builds_version_specific_url() {
        let release = parse_native_overlay_release_version("1.2.3-beta.1+build.7").unwrap();
        assert_eq!(release.normalized, "1.2.3-beta.1+build.7");
        assert_eq!(release.tag, "v1.2.3-beta.1+build.7");
        assert_eq!(
            native_overlay_download_url_for_version(&release).unwrap(),
            "https://github.com/P-Asta/hq-overlay/releases/download/v1.2.3-beta.1+build.7/hq_overlay.dll"
        );

        let prefixed = parse_native_overlay_release_version("v1.2.3").unwrap();
        assert_eq!(prefixed.normalized, "1.2.3");
        assert_eq!(prefixed.tag, "v1.2.3");
    }

    #[test]
    fn native_overlay_release_version_rejects_unsafe_or_invalid_values() {
        for version in [
            "",
            "   ",
            "v",
            "V1.0.0",
            "1.0.0%2F..",
            "1.0.0/other",
            "1.0.0\\other",
            "1.0.0?asset=other",
            "https://example.com/1.0.0",
        ] {
            assert!(
                parse_native_overlay_release_version(version).is_err(),
                "expected {version:?} to be rejected"
            );
        }
    }
}

fn default_overlay_widget_positions() -> HashMap<String, OverlayWidgetPosition> {
    HashMap::from([(
        "crosshair".to_string(),
        OverlayWidgetPosition {
            x: 50.0,
            y: 50.0,
            snap: false,
        },
    )])
}

struct GameOverlayState {
    controls_open: AtomicBool,
    monitor_running: AtomicBool,
    controls_suspended_for_focus_loss: AtomicBool,
    file_dialog_active: AtomicBool,
    preview_mode: AtomicBool,
    obs_capture_enabled: AtomicBool,
    obs_capture_owned_preview: AtomicBool,
    overlay_enabled: AtomicBool,
    overlay_frontend_active: AtomicBool,
    input_monitor_running: AtomicBool,
    monitor_interval_ms: AtomicU64,
    stream_overlays_monitor_running: AtomicBool,
    window_visible: AtomicBool,
    last_foreground_pid: AtomicU32,
    last_match: AtomicBool,
    show_count: AtomicU64,
    input_count: AtomicU64,
    native_pid: AtomicU32,
    native_ready: AtomicBool,
    native_all_processes_enabled: AtomicBool,
    native_process_monitor_running: AtomicBool,
    native_transition_epoch: AtomicU64,
    native_transition_lock: Mutex<()>,
    last_window_rect: Mutex<Option<GameOverlayWindowRect>>,
    open_hint_focus_started: Mutex<Option<(u32, std::time::Instant)>>,
    open_hint_shown_pids: Mutex<HashSet<u32>>,
    registered_overlay_shortcut: Mutex<Option<String>>,
    overlay_shortcut_down: Mutex<HashSet<String>>,
    registered_overlay_input_shortcuts: Mutex<HashSet<String>>,
    overlay_input_down_shortcuts: Mutex<HashSet<String>>,
    last_message: Mutex<String>,
    last_error: Mutex<Option<String>>,
    requested_backend: Mutex<String>,
    effective_backend: Mutex<String>,
    native_dll_path: Mutex<Option<String>>,
    native_error: Mutex<Option<String>>,
    native_managed_pids: Mutex<HashSet<u32>>,
    native_retry_after: Mutex<HashMap<u32, std::time::Instant>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct GameOverlayWindowRect {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
}

impl Default for GameOverlayState {
    fn default() -> Self {
        Self {
            controls_open: AtomicBool::new(false),
            monitor_running: AtomicBool::new(false),
            controls_suspended_for_focus_loss: AtomicBool::new(false),
            file_dialog_active: AtomicBool::new(false),
            preview_mode: AtomicBool::new(false),
            obs_capture_enabled: AtomicBool::new(false),
            obs_capture_owned_preview: AtomicBool::new(false),
            overlay_enabled: AtomicBool::new(true),
            overlay_frontend_active: AtomicBool::new(false),
            input_monitor_running: AtomicBool::new(false),
            monitor_interval_ms: AtomicU64::new(GAME_OVERLAY_MONITOR_INTERVAL_DEFAULT_MS),
            stream_overlays_monitor_running: AtomicBool::new(false),
            window_visible: AtomicBool::new(false),
            last_foreground_pid: AtomicU32::new(0),
            last_match: AtomicBool::new(false),
            show_count: AtomicU64::new(0),
            input_count: AtomicU64::new(0),
            native_pid: AtomicU32::new(0),
            native_ready: AtomicBool::new(false),
            native_all_processes_enabled: AtomicBool::new(false),
            native_process_monitor_running: AtomicBool::new(false),
            native_transition_epoch: AtomicU64::new(0),
            native_transition_lock: Mutex::new(()),
            last_window_rect: Mutex::new(None),
            open_hint_focus_started: Mutex::new(None),
            open_hint_shown_pids: Mutex::new(HashSet::new()),
            registered_overlay_shortcut: Mutex::new(None),
            overlay_shortcut_down: Mutex::new(HashSet::new()),
            registered_overlay_input_shortcuts: Mutex::new(HashSet::new()),
            overlay_input_down_shortcuts: Mutex::new(HashSet::new()),
            last_message: Mutex::new(String::new()),
            last_error: Mutex::new(None),
            requested_backend: Mutex::new("native".to_string()),
            effective_backend: Mutex::new("off".to_string()),
            native_dll_path: Mutex::new(None),
            native_error: Mutex::new(None),
            native_managed_pids: Mutex::new(HashSet::new()),
            native_retry_after: Mutex::new(HashMap::new()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameOverlayDebugStatus {
    controls_open: bool,
    monitor_running: bool,
    last_foreground_pid: u32,
    last_match: bool,
    show_count: u64,
    last_message: String,
    last_error: Option<String>,
    requested_backend: String,
    effective_backend: String,
    native_pid: u32,
    native_ready: bool,
    native_all_processes_enabled: bool,
    native_managed_pids: Vec<u32>,
    native_dll_path: Option<String>,
    native_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameOverlayInputShortcutPayload {
    id: u64,
    shortcut: String,
    state: String,
    source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GameOverlayOpenHintPayload {
    shortcut: String,
    duration_ms: u64,
}

fn disablemod_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("disablemod.json"))
}

fn steam_overlay_config_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("steam_overlay.json"))
}

fn legacy_game_overlay_config_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("game_overlay.json"))
}

fn game_overlay_config_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("config")
        .join("overlay"))
}

fn game_overlay_module_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("overlayModule"))
}

pub(crate) fn thunderstore_cache_path(
    app: &tauri::AppHandle,
) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("cache")
        .join("thunderstore.json"))
}

fn read_disablemod(app: &tauri::AppHandle) -> Result<DisableModFile, String> {
    let path = disablemod_path(app)?;
    let mut default_mods: Vec<_> = android_mod_support::DEFAULT_DISABLED_MODS
        .iter()
        .map(|(dev, name)| normalize_mod_id(dev, name))
        .collect();
    default_mods.sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    if !path.exists() {
        // Include opt-in mods and default disabled layer mods.
        let f = DisableModFile {
            version: DISABLEMOD_FILE_VERSION,
            mods: default_mods,
        };
        // best-effort persist so frontend sees stable state
        let _ = write_disablemod(app, &f);
        return Ok(f);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut f = match serde_json::from_str::<DisableModFile>(&text) {
        Ok(v) => v,
        Err(e) => {
            // If the file is corrupted, recover with defaults rather than breaking the UI.
            log::warn!("Failed to parse disablemod.json, resetting: {e}");
            let f = DisableModFile {
                version: DISABLEMOD_FILE_VERSION,
                mods: default_mods,
            };
            let _ = write_disablemod(app, &f);
            return Ok(f);
        }
    };

    let original_version = f.version;

    // Migration: v1 -> v2
    if f.version == 1 {
        f.version = 2;
        f.mods
            .push(normalize_mod_id("SlushyRH", "FreeeeeeMoooooons"));
        f.mods
            .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
        f.mods.dedup();
        let _ = write_disablemod(app, &f);
    }
    if f.version < 3 {
        f.version = 3;
        f.mods.push(normalize_mod_id("stormytuna", "EclipseOnly"));
        f.mods
            .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
        f.mods.dedup();
        let _ = write_disablemod(app, &f);
    }
    if f.version == 4 {
        f.mods
            .retain(|m| m != &normalize_mod_id("MikuOreo", "LCStatsTracker"));
        f.version = 5;
        let _ = write_disablemod(app, &f);
    }
    if original_version <= 5 {
        if let Err(e) = migrate_disablemod_v6_unity_explorer_cfg(app) {
            log::warn!("Failed to migrate UnityExplorer config for disablemod v6: {e}");
        }
        f.version = 6;
        let _ = write_disablemod(app, &f);
    }
    if migrate_replay_default(&mut f) {
        write_disablemod(app, &f)?;
    }

    Ok(f)
}

fn migrate_replay_default(file: &mut DisableModFile) -> bool {
    if file.version >= 7 {
        return false;
    }
    add_disabled_mod(file, "asta", "Replay");
    file.version = 7;
    true
}

#[cfg(test)]
mod replay_default_tests {
    use super::*;

    #[test]
    fn existing_settings_disable_replay_once_and_preserve_other_choices() {
        for version in 1..7 {
            let other = normalize_mod_id("asta", "StreamChats");
            let replay = normalize_mod_id("asta", "Replay");
            let mut file = DisableModFile {
                version,
                mods: vec![other.clone()],
            };
            assert!(migrate_replay_default(&mut file));
            assert!(file.mods.contains(&other));
            assert!(file.mods.contains(&replay));
            assert!(!migrate_replay_default(&mut file));
            file.mods.retain(|id| id != &replay);
            assert!(!migrate_replay_default(&mut file));
            assert!(!file.mods.contains(&replay));
        }
    }
}

async fn migrate_disablemod_v4_on_startup(app: &tauri::AppHandle) -> Result<(), String> {
    let path = disablemod_path(app)?;
    if !path.exists() {
        let _ = read_disablemod(app)?;
        return Ok(());
    }

    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let current_version = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("version").and_then(|version| version.as_u64()))
        .unwrap_or(0) as u32;

    if current_version > 3 {
        return Ok(());
    }

    let patchable_count = installer::patchable_instance_count(app)? as u32;
    let steps_total = patchable_count + 2;

    progress::emit_progress(
        app,
        TaskProgressPayload {
            version: 0,
            steps_total,
            step: 1,
            step_name: "Security Migration".to_string(),
            step_progress: 0.0,
            overall_percent: overall_from_step(1, 0.0, steps_total),
            detail: Some("Preparing UnityApplicationPatcher".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: None,
            total_files: None,
        },
    );

    installer::ensure_app_patcher_installed_with_progress(app, steps_total, 1).await?;
    installer::patch_all_instances_with_progress(app, steps_total, 2).await?;

    let final_step = steps_total;
    progress::emit_progress(
        app,
        TaskProgressPayload {
            version: 0,
            steps_total,
            step: final_step,
            step_name: "Security Migration".to_string(),
            step_progress: 0.0,
            overall_percent: overall_from_step(final_step, 0.0, steps_total),
            detail: Some("Updating disablemod.json".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: None,
            total_files: None,
        },
    );

    let mut f = read_disablemod(app)?;
    f.mods.push(normalize_mod_id("asta", "StreamChats"));
    f.mods
        .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    f.mods.dedup();
    f.version = 4;
    write_disablemod(app, &f)?;

    progress::emit_progress(
        app,
        TaskProgressPayload {
            version: 0,
            steps_total,
            step: final_step,
            step_name: "Security Migration".to_string(),
            step_progress: 1.0,
            overall_percent: overall_from_step(final_step, 1.0, steps_total),
            detail: Some("Security migration complete".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: None,
            total_files: None,
        },
    );
    progress::emit_finished(
        app,
        TaskFinishedPayload {
            version: 0,
            run_mode: None,
            path: path.to_string_lossy().to_string(),
        },
    );

    Ok(())
}

fn write_disablemod(app: &tauri::AppHandle, f: &DisableModFile) -> Result<(), String> {
    let path = disablemod_path(app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(f).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

fn read_steam_overlay_config(app: &tauri::AppHandle) -> Result<SteamOverlayConfig, String> {
    let path = steam_overlay_config_path(app)?;
    if !path.exists() {
        let cfg = SteamOverlayConfig::default();
        let _ = write_steam_overlay_config(app, &cfg);
        return Ok(cfg);
    }

    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    match serde_json::from_str::<SteamOverlayConfig>(&text) {
        Ok(cfg) => Ok(cfg),
        Err(e) => {
            log::warn!("Failed to parse steam_overlay.json, resetting: {e}");
            let cfg = SteamOverlayConfig::default();
            let _ = write_steam_overlay_config(app, &cfg);
            Ok(cfg)
        }
    }
}

fn write_steam_overlay_config(
    app: &tauri::AppHandle,
    cfg: &SteamOverlayConfig,
) -> Result<(), String> {
    let path = steam_overlay_config_path(app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

fn read_json_file_or_default<T>(path: &Path) -> T
where
    T: DeserializeOwned + Default,
{
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str::<T>(&text).unwrap_or_else(|e| {
        log::warn!("Failed to parse {}: {e}", path.display());
        T::default()
    })
}

fn write_json_file<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

fn overlay_module_settings_file_name(module_id: &str) -> String {
    let stem: String = module_id
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim_matches('_');
    if stem.is_empty() {
        "module".to_string()
    } else {
        stem.to_string()
    }
}

fn read_game_overlay_config(app: &tauri::AppHandle) -> Result<GameOverlayConfig, String> {
    let dir = game_overlay_config_dir(app)?;
    if !dir.exists() {
        let legacy_path = legacy_game_overlay_config_path(app)?;
        if legacy_path.exists() {
            let text = std::fs::read_to_string(&legacy_path).map_err(|e| e.to_string())?;
            match serde_json::from_str::<GameOverlayConfig>(&text) {
                Ok(mut cfg) => {
                    migrate_game_overlay_native_backend(&mut cfg);
                    let cfg = sanitize_game_overlay_config(cfg);
                    let _ = write_game_overlay_config(app, &cfg);
                    return Ok(cfg);
                }
                Err(e) => {
                    log::warn!("Failed to parse legacy game_overlay.json, resetting: {e}");
                }
            }
        }

        let cfg = GameOverlayConfig::default();
        let _ = write_game_overlay_config(app, &cfg);
        return Ok(cfg);
    }

    let mut cfg = GameOverlayConfig {
        general: read_json_file_or_default(&dir.join("general.json")),
        crosshair: read_json_file_or_default(&dir.join("crosshair.json")),
        widgets: read_json_file_or_default(&dir.join("widgets.json")),
        module_settings: HashMap::new(),
        end_summary: read_json_file_or_default(&dir.join("end_summary.json")),
    };

    let modules_dir = dir.join("modules");
    if modules_dir.exists() {
        for entry in std::fs::read_dir(&modules_dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(module_id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let value: serde_json::Value = read_json_file_or_default(&path);
            if !value.is_null() {
                cfg.module_settings.insert(module_id.to_string(), value);
            }
        }
    }

    let retired_auto_backend = cfg.general.backend == GameOverlayBackend::Auto;
    let mut cfg = sanitize_game_overlay_config(cfg);
    if migrate_game_overlay_native_backend(&mut cfg) || retired_auto_backend {
        // Persist only the migrated general section. Module files are user
        // content and must not be rewritten by a backend preference upgrade.
        write_json_file(&dir.join("general.json"), &cfg.general)?;
    }
    Ok(cfg)
}

fn write_game_overlay_config(
    app: &tauri::AppHandle,
    cfg: &GameOverlayConfig,
) -> Result<(), String> {
    let dir = game_overlay_config_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_json_file(&dir.join("general.json"), &cfg.general)?;
    write_json_file(&dir.join("crosshair.json"), &cfg.crosshair)?;
    write_json_file(&dir.join("widgets.json"), &cfg.widgets)?;
    write_json_file(&dir.join("end_summary.json"), &cfg.end_summary)?;

    let modules_dir = dir.join("modules");
    std::fs::create_dir_all(&modules_dir).map_err(|e| e.to_string())?;
    for (module_id, settings) in &cfg.module_settings {
        let file_name = format!("{}.json", overlay_module_settings_file_name(module_id));
        write_json_file(&modules_dir.join(file_name), settings)?;
    }
    Ok(())
}

fn set_game_overlay_obs_capture_armed(
    app: &tauri::AppHandle,
    armed: bool,
) -> Result<GameOverlayConfig, String> {
    #[cfg(target_os = "windows")]
    let transition_state = app.state::<GameOverlayState>();
    #[cfg(target_os = "windows")]
    let transition_guard = transition_state
        .native_transition_lock
        .lock()
        .map_err(|_| "native overlay transition lock poisoned".to_string())?;
    let mut cfg = read_game_overlay_config(app)?;
    cfg.general.obs_capture_armed = armed;
    let cfg = sanitize_game_overlay_config(cfg);
    write_game_overlay_config(app, &cfg)?;
    sync_game_overlay_runtime_state(app, &cfg);
    #[cfg(target_os = "windows")]
    drop(transition_guard);
    let _ = app.emit("overlay://config-changed", cfg.clone());
    Ok(cfg)
}

fn ensure_game_overlay_module_examples(dir: &Path) -> Result<(), String> {
    let example_dir = dir.join("example");
    std::fs::create_dir_all(&example_dir).map_err(|e| e.to_string())?;
    for (file_name, source) in DEFAULT_OVERLAY_MODULES {
        if *file_name == "crosshair.js" {
            continue;
        }
        let example_path = example_dir.join(file_name);
        if !example_path.exists() {
            std::fs::write(&example_path, source).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn ensure_default_game_overlay_modules(app: &tauri::AppHandle) -> Result<(), String> {
    let dir = game_overlay_module_dir(app)?;
    if dir.exists() {
        let app_version = app.package_info().version.to_string();
        let types_version_path = dir.join(OVERLAY_MODULE_TYPES_VERSION_FILE_NAME);
        let last_types_version = std::fs::read_to_string(&types_version_path).unwrap_or_default();
        if last_types_version.trim() != app_version {
            std::fs::write(
                dir.join(OVERLAY_MODULE_TYPES_FILE_NAME),
                OVERLAY_MODULE_TYPES,
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(&types_version_path, app_version).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join(OVERLAY_MODULE_TYPES_FILE_NAME),
        OVERLAY_MODULE_TYPES,
    )
    .map_err(|e| e.to_string())?;
    for (file_name, source) in DEFAULT_OVERLAY_MODULES {
        if *file_name != "crosshair.js" {
            continue;
        }
        let path = dir.join(file_name);
        std::fs::write(&path, source).map_err(|e| e.to_string())?;
    }
    ensure_game_overlay_module_examples(&dir)?;
    std::fs::write(
        dir.join(OVERLAY_MODULE_TYPES_VERSION_FILE_NAME),
        app.package_info().version.to_string(),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn read_game_overlay_modules(app: &tauri::AppHandle) -> Result<Vec<GameOverlayModuleDto>, String> {
    ensure_default_game_overlay_modules(app)?;
    let dir = game_overlay_module_dir(app)?;
    let mut modules = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("js") {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let source = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let id = file_name
            .strip_suffix(".js")
            .unwrap_or(&file_name)
            .trim()
            .to_string();
        if id.is_empty() {
            continue;
        }
        modules.push(GameOverlayModuleDto {
            id,
            file_name,
            source,
        });
    }
    modules.sort_by(|left, right| left.file_name.cmp(&right.file_name));
    Ok(modules)
}

fn sanitize_game_overlay_config(mut cfg: GameOverlayConfig) -> GameOverlayConfig {
    let fallback = GameOverlayConfig::default();
    // Auto remains deserializable for configs written by older builds, but it
    // is no longer a user-facing/runtime mode.
    if cfg.general.backend == GameOverlayBackend::Auto
        || (cfg!(target_os = "macos") && cfg.general.backend == GameOverlayBackend::Native)
    {
        cfg.general.backend = GameOverlayBackend::default();
    }
    cfg.general.overlay_key = sanitize_overlay_key(&cfg.general.overlay_key);
    cfg.general.end_summary_duration_ms = cfg.general.end_summary_duration_ms.clamp(2_000, 30_000);
    cfg.general.monitor_interval_ms = cfg.general.monitor_interval_ms.clamp(
        GAME_OVERLAY_MONITOR_INTERVAL_MIN_MS,
        GAME_OVERLAY_MONITOR_INTERVAL_MAX_MS,
    );
    let style = cfg.crosshair.style.trim().to_lowercase();
    cfg.crosshair.style = match style.as_str() {
        "plus" | "dot" | "circle" | "x" | "square" => style,
        _ => fallback.crosshair.style,
    };

    let color = cfg.crosshair.color.trim();
    cfg.crosshair.color = if color.len() == 7
        && color.starts_with('#')
        && color.chars().skip(1).all(|ch| ch.is_ascii_hexdigit())
    {
        color.to_string()
    } else {
        fallback.crosshair.color
    };

    cfg.crosshair.size = cfg.crosshair.size.clamp(4.0, 96.0);
    cfg.crosshair.thickness = cfg.crosshair.thickness.clamp(1.0, 12.0);
    cfg.crosshair.gap = cfg.crosshair.gap.clamp(0.0, 32.0);
    cfg.crosshair.opacity = cfg.crosshair.opacity.clamp(0.05, 1.0);
    for (id, default_position) in default_overlay_widget_positions() {
        cfg.widgets.entry(id).or_insert(default_position);
    }
    for position in cfg.widgets.values_mut() {
        sanitize_widget_position(position);
    }
    cfg.end_summary.position = sanitize_overlay_position(&cfg.end_summary.position);
    cfg.end_summary.duration_ms = cfg.end_summary.duration_ms.clamp(2_000, 30_000);
    cfg
}

fn sync_game_overlay_runtime_state(app: &tauri::AppHandle, cfg: &GameOverlayConfig) {
    let state = app.state::<GameOverlayState>();
    if let Ok(mut requested) = state.requested_backend.lock() {
        *requested = cfg.general.backend.as_str().to_string();
    }

    #[cfg(target_os = "windows")]
    let manage_all_native = cfg.general.enabled
        && cfg.general.backend.requests_native()
        && cfg.general.inject_all_processes;
    #[cfg(target_os = "windows")]
    let previously_managed_all = state
        .native_all_processes_enabled
        .swap(manage_all_native, Ordering::Relaxed);
    #[cfg(target_os = "windows")]
    if previously_managed_all && !manage_all_native {
        signal_all_managed_native_overlays(app, "Disable");
    }

    // A launch decision owns the effective backend until that game exits. A
    // settings refresh must not turn the WebView back on over a ready native
    // overlay. Before a launch, Auto intentionally starts in legacy/fallback.
    let launch_owns_effective_backend = state.native_pid.load(Ordering::Relaxed) != 0
        && (state.native_ready.load(Ordering::Relaxed)
            || state
                .effective_backend
                .lock()
                .map(|backend| backend.as_str() == "pending")
                .unwrap_or(false));
    if !launch_owns_effective_backend {
        let legacy_enabled = cfg.general.enabled && cfg.general.backend.allows_legacy_fallback();
        let explicit_preview = cfg.general.enabled && state.preview_mode.load(Ordering::Relaxed);
        state
            .overlay_enabled
            .store(legacy_enabled || explicit_preview, Ordering::Relaxed);
        if let Ok(mut effective) = state.effective_backend.lock() {
            *effective = if legacy_enabled {
                "legacy".to_string()
            } else if cfg!(target_os = "windows")
                && cfg.general.enabled
                && cfg.general.backend.requests_native()
                && cfg.general.inject_all_processes
            {
                "native".to_string()
            } else {
                "off".to_string()
            };
        }
        state.native_ready.store(false, Ordering::Relaxed);
    }
    state
        .obs_capture_enabled
        .store(cfg.general.obs_capture_armed, Ordering::Relaxed);
    state
        .monitor_interval_ms
        .store(cfg.general.monitor_interval_ms, Ordering::Relaxed);
}

fn set_game_overlay_backend_runtime(
    app: &tauri::AppHandle,
    requested: GameOverlayBackend,
    effective: &str,
    pid: u32,
    native_ready: bool,
    native_dll_path: Option<&Path>,
    native_error: Option<String>,
) {
    let state = app.state::<GameOverlayState>();
    let explicit_preview = state.preview_mode.load(Ordering::Relaxed);
    state
        .overlay_enabled
        .store(effective == "legacy" || explicit_preview, Ordering::Relaxed);
    state.native_pid.store(pid, Ordering::Relaxed);
    state.native_ready.store(native_ready, Ordering::Relaxed);
    if let Ok(mut value) = state.requested_backend.lock() {
        *value = requested.as_str().to_string();
    }
    if let Ok(mut value) = state.effective_backend.lock() {
        *value = effective.to_string();
    }
    if let Ok(mut value) = state.native_dll_path.lock() {
        *value = native_dll_path.map(|path| path.to_string_lossy().to_string());
    }
    if let Ok(mut value) = state.native_error.lock() {
        *value = native_error;
    }

    // An explicitly opened OBS preview is allowed to keep using the legacy
    // WebView even while the in-game backend is native or pending.
    if effective != "legacy" && !explicit_preview {
        state.controls_open.store(false, Ordering::Relaxed);
        request_hide_game_overlay_window(app, true);
    }
}

fn sanitize_widget_position(position: &mut OverlayWidgetPosition) {
    position.x = position.x.clamp(0.0, 100.0);
    position.y = position.y.clamp(0.0, 100.0);
}

fn sanitize_overlay_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(|ch| ch.is_control()) {
        "Insert".to_string()
    } else {
        trimmed.to_string()
    }
}

fn overlay_shortcut_keys() -> &'static [(&'static str, Code)] {
    &[
        ("A", Code::KeyA),
        ("B", Code::KeyB),
        ("C", Code::KeyC),
        ("D", Code::KeyD),
        ("E", Code::KeyE),
        ("F", Code::KeyF),
        ("G", Code::KeyG),
        ("H", Code::KeyH),
        ("I", Code::KeyI),
        ("J", Code::KeyJ),
        ("K", Code::KeyK),
        ("L", Code::KeyL),
        ("M", Code::KeyM),
        ("N", Code::KeyN),
        ("O", Code::KeyO),
        ("P", Code::KeyP),
        ("Q", Code::KeyQ),
        ("R", Code::KeyR),
        ("S", Code::KeyS),
        ("T", Code::KeyT),
        ("U", Code::KeyU),
        ("V", Code::KeyV),
        ("W", Code::KeyW),
        ("X", Code::KeyX),
        ("Y", Code::KeyY),
        ("Z", Code::KeyZ),
        ("0", Code::Digit0),
        ("1", Code::Digit1),
        ("2", Code::Digit2),
        ("3", Code::Digit3),
        ("4", Code::Digit4),
        ("5", Code::Digit5),
        ("6", Code::Digit6),
        ("7", Code::Digit7),
        ("8", Code::Digit8),
        ("9", Code::Digit9),
        (")", Code::Digit0),
        ("!", Code::Digit1),
        ("@", Code::Digit2),
        ("#", Code::Digit3),
        ("$", Code::Digit4),
        ("%", Code::Digit5),
        ("^", Code::Digit6),
        ("&", Code::Digit7),
        ("*", Code::Digit8),
        ("(", Code::Digit9),
        ("F1", Code::F1),
        ("F2", Code::F2),
        ("F3", Code::F3),
        ("F4", Code::F4),
        ("F5", Code::F5),
        ("F6", Code::F6),
        ("F7", Code::F7),
        ("F8", Code::F8),
        ("F9", Code::F9),
        ("F10", Code::F10),
        ("F11", Code::F11),
        ("F12", Code::F12),
        ("F13", Code::F13),
        ("F14", Code::F14),
        ("F15", Code::F15),
        ("F16", Code::F16),
        ("F17", Code::F17),
        ("F18", Code::F18),
        ("F19", Code::F19),
        ("F20", Code::F20),
        ("F21", Code::F21),
        ("F22", Code::F22),
        ("F23", Code::F23),
        ("F24", Code::F24),
        ("Insert", Code::Insert),
        ("Delete", Code::Delete),
        ("Home", Code::Home),
        ("End", Code::End),
        ("PageUp", Code::PageUp),
        ("PageDown", Code::PageDown),
        ("ArrowUp", Code::ArrowUp),
        ("ArrowDown", Code::ArrowDown),
        ("ArrowLeft", Code::ArrowLeft),
        ("ArrowRight", Code::ArrowRight),
        ("Escape", Code::Escape),
        ("Tab", Code::Tab),
        ("Enter", Code::Enter),
        ("Space", Code::Space),
        ("Backspace", Code::Backspace),
        ("`", Code::Backquote),
        ("-", Code::Minus),
        ("=", Code::Equal),
        ("[", Code::BracketLeft),
        ("]", Code::BracketRight),
        ("\\", Code::Backslash),
        (";", Code::Semicolon),
        ("'", Code::Quote),
        (",", Code::Comma),
        (".", Code::Period),
        ("/", Code::Slash),
        ("~", Code::Backquote),
        ("_", Code::Minus),
        ("+", Code::Equal),
        ("{", Code::BracketLeft),
        ("}", Code::BracketRight),
        ("|", Code::Backslash),
        (":", Code::Semicolon),
        ("\"", Code::Quote),
        ("<", Code::Comma),
        (">", Code::Period),
        ("?", Code::Slash),
        ("Numpad0", Code::Numpad0),
        ("Numpad1", Code::Numpad1),
        ("Numpad2", Code::Numpad2),
        ("Numpad3", Code::Numpad3),
        ("Numpad4", Code::Numpad4),
        ("Numpad5", Code::Numpad5),
        ("Numpad6", Code::Numpad6),
        ("Numpad7", Code::Numpad7),
        ("Numpad8", Code::Numpad8),
        ("Numpad9", Code::Numpad9),
        ("NumpadAdd", Code::NumpadAdd),
        ("+", Code::NumpadAdd),
        ("NumpadMultiply", Code::NumpadMultiply),
        ("*", Code::NumpadMultiply),
        ("NumpadSubtract", Code::NumpadSubtract),
        ("NumpadDecimal", Code::NumpadDecimal),
        ("NumpadDivide", Code::NumpadDivide),
        ("NumpadEnter", Code::NumpadEnter),
    ]
}

#[cfg(not(target_os = "windows"))]
fn parse_overlay_shortcut_modifiers(prefix: &str) -> Option<Option<Modifiers>> {
    let prefix = prefix.trim();
    if prefix.is_empty() {
        return Some(None);
    }

    let mut modifiers = Modifiers::empty();
    for part in prefix.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "alt" => modifiers |= Modifiers::ALT,
            "meta" | "super" | "cmd" | "win" | "windows" => modifiers |= Modifiers::SUPER,
            _ => return None,
        }
    }
    Some(Some(modifiers))
}

#[cfg(not(target_os = "windows"))]
fn overlay_shortcuts_for_key(key: &str) -> Vec<Shortcut> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut shortcuts = Vec::new();

    for &(shortcut_key, shortcut_code) in overlay_shortcut_keys() {
        let shortcut_lower = shortcut_key.to_ascii_lowercase();
        let modifier_prefix = if lower == shortcut_lower {
            Some("")
        } else if lower.ends_with(&shortcut_lower) {
            let prefix_end = trimmed.len().saturating_sub(shortcut_key.len());
            let prefix = &trimmed[..prefix_end];
            prefix
                .strip_suffix('+')
                .filter(|without_separator| !without_separator.is_empty())
        } else {
            None
        };

        let Some(modifier_prefix) = modifier_prefix else {
            continue;
        };
        let Some(modifiers) = parse_overlay_shortcut_modifiers(modifier_prefix) else {
            continue;
        };
        shortcuts.push(Shortcut::new(modifiers, shortcut_code));
    }

    shortcuts
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct OverlayShortcutModifierState {
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct OverlayShortcutSpec {
    vk_code: u32,
    modifiers: OverlayShortcutModifierState,
}

#[cfg(target_os = "windows")]
fn parse_overlay_shortcut_modifier_state(prefix: &str) -> Option<OverlayShortcutModifierState> {
    let mut state = OverlayShortcutModifierState {
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    };
    let prefix = prefix.trim();
    if prefix.is_empty() {
        return Some(state);
    }

    for part in prefix.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => state.ctrl = true,
            "shift" => state.shift = true,
            "alt" => state.alt = true,
            "meta" | "super" | "cmd" | "win" | "windows" => state.meta = true,
            _ => return None,
        }
    }
    Some(state)
}

#[cfg(target_os = "windows")]
fn overlay_shortcut_vk_for_code(code: Code) -> Option<u32> {
    Some(match code {
        Code::KeyA => 0x41,
        Code::KeyB => 0x42,
        Code::KeyC => 0x43,
        Code::KeyD => 0x44,
        Code::KeyE => 0x45,
        Code::KeyF => 0x46,
        Code::KeyG => 0x47,
        Code::KeyH => 0x48,
        Code::KeyI => 0x49,
        Code::KeyJ => 0x4A,
        Code::KeyK => 0x4B,
        Code::KeyL => 0x4C,
        Code::KeyM => 0x4D,
        Code::KeyN => 0x4E,
        Code::KeyO => 0x4F,
        Code::KeyP => 0x50,
        Code::KeyQ => 0x51,
        Code::KeyR => 0x52,
        Code::KeyS => 0x53,
        Code::KeyT => 0x54,
        Code::KeyU => 0x55,
        Code::KeyV => 0x56,
        Code::KeyW => 0x57,
        Code::KeyX => 0x58,
        Code::KeyY => 0x59,
        Code::KeyZ => 0x5A,
        Code::Digit0 => 0x30,
        Code::Digit1 => 0x31,
        Code::Digit2 => 0x32,
        Code::Digit3 => 0x33,
        Code::Digit4 => 0x34,
        Code::Digit5 => 0x35,
        Code::Digit6 => 0x36,
        Code::Digit7 => 0x37,
        Code::Digit8 => 0x38,
        Code::Digit9 => 0x39,
        Code::F1 => 0x70,
        Code::F2 => 0x71,
        Code::F3 => 0x72,
        Code::F4 => 0x73,
        Code::F5 => 0x74,
        Code::F6 => 0x75,
        Code::F7 => 0x76,
        Code::F8 => 0x77,
        Code::F9 => 0x78,
        Code::F10 => 0x79,
        Code::F11 => 0x7A,
        Code::F12 => 0x7B,
        Code::F13 => 0x7C,
        Code::F14 => 0x7D,
        Code::F15 => 0x7E,
        Code::F16 => 0x7F,
        Code::F17 => 0x80,
        Code::F18 => 0x81,
        Code::F19 => 0x82,
        Code::F20 => 0x83,
        Code::F21 => 0x84,
        Code::F22 => 0x85,
        Code::F23 => 0x86,
        Code::F24 => 0x87,
        Code::Insert => 0x2D,
        Code::Delete => 0x2E,
        Code::Home => 0x24,
        Code::End => 0x23,
        Code::PageUp => 0x21,
        Code::PageDown => 0x22,
        Code::ArrowUp => 0x26,
        Code::ArrowDown => 0x28,
        Code::ArrowLeft => 0x25,
        Code::ArrowRight => 0x27,
        Code::Escape => 0x1B,
        Code::Tab => 0x09,
        Code::Enter => 0x0D,
        Code::Space => 0x20,
        Code::Backspace => 0x08,
        Code::Backquote => 0xC0,
        Code::Minus => 0xBD,
        Code::Equal => 0xBB,
        Code::BracketLeft => 0xDB,
        Code::BracketRight => 0xDD,
        Code::Backslash => 0xDC,
        Code::Semicolon => 0xBA,
        Code::Quote => 0xDE,
        Code::Comma => 0xBC,
        Code::Period => 0xBE,
        Code::Slash => 0xBF,
        Code::Numpad0 => 0x60,
        Code::Numpad1 => 0x61,
        Code::Numpad2 => 0x62,
        Code::Numpad3 => 0x63,
        Code::Numpad4 => 0x64,
        Code::Numpad5 => 0x65,
        Code::Numpad6 => 0x66,
        Code::Numpad7 => 0x67,
        Code::Numpad8 => 0x68,
        Code::Numpad9 => 0x69,
        Code::NumpadAdd => 0x6B,
        Code::NumpadMultiply => 0x6A,
        Code::NumpadSubtract => 0x6D,
        Code::NumpadDecimal => 0x6E,
        Code::NumpadDivide => 0x6F,
        Code::NumpadEnter => 0x0D,
        _ => return None,
    })
}

#[cfg(target_os = "windows")]
fn overlay_shortcut_specs_for_key(key: &str) -> Vec<OverlayShortcutSpec> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut specs = Vec::new();

    for &(shortcut_key, shortcut_code) in overlay_shortcut_keys() {
        let shortcut_lower = shortcut_key.to_ascii_lowercase();
        let modifier_prefix = if lower == shortcut_lower {
            Some("")
        } else if lower.ends_with(&shortcut_lower) {
            let prefix_end = trimmed.len().saturating_sub(shortcut_key.len());
            let prefix = &trimmed[..prefix_end];
            prefix
                .strip_suffix('+')
                .filter(|without_separator| !without_separator.is_empty())
        } else {
            None
        };

        let Some(modifier_prefix) = modifier_prefix else {
            continue;
        };
        let Some(modifiers) = parse_overlay_shortcut_modifier_state(modifier_prefix) else {
            continue;
        };
        let Some(vk_code) = overlay_shortcut_vk_for_code(shortcut_code) else {
            continue;
        };
        let spec = OverlayShortcutSpec { vk_code, modifiers };
        if !specs.contains(&spec) {
            specs.push(spec);
        }
    }

    specs
}

#[cfg(target_os = "windows")]
fn current_overlay_shortcut_modifier_state() -> OverlayShortcutModifierState {
    fn key_down(vkey: i32) -> bool {
        unsafe { GetAsyncKeyState(vkey) < 0 }
    }

    OverlayShortcutModifierState {
        ctrl: key_down(VK_CONTROL_KEY),
        shift: key_down(VK_SHIFT_KEY),
        alt: key_down(VK_ALT_KEY),
        meta: key_down(VK_LWIN_KEY) || key_down(VK_RWIN_KEY),
    }
}

#[cfg(target_os = "windows")]
fn overlay_shortcut_is_pressed(shortcut: &str, current: OverlayShortcutModifierState) -> bool {
    overlay_shortcut_specs_for_key(shortcut)
        .into_iter()
        .any(|spec| {
            spec.modifiers == current && unsafe { GetAsyncKeyState(spec.vk_code as i32) < 0 }
        })
}

fn sanitize_overlay_position(position: &str) -> String {
    match position.trim().to_lowercase().as_str() {
        "top-left" | "top-right" | "bottom-left" | "bottom-right" | "center" => {
            position.trim().to_lowercase()
        }
        _ => "top-right".to_string(),
    }
}

#[cfg(target_os = "windows")]
fn apply_game_overlay_window_style(window: &tauri::WebviewWindow) -> Result<(), String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as HWND;
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let next = (current | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
    if next != current {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn apply_game_overlay_selector_window_style(window: &tauri::WebviewWindow) -> Result<(), String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as HWND;
    let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let next = (current | WS_EX_APPWINDOW as isize) & !(WS_EX_TOOLWINDOW as isize);
    if next != current {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn apply_game_overlay_window_style(_window: &tauri::WebviewWindow) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn apply_game_overlay_selector_window_style(_window: &tauri::WebviewWindow) -> Result<(), String> {
    Ok(())
}

fn ensure_game_overlay_window(app: &tauri::AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(window) = app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL) {
        apply_game_overlay_capture_style_if_needed(app, &window)?;
        return Ok(window);
    }

    let page_load_app = app.clone();
    let mut builder = tauri::WebviewWindowBuilder::new(
        app,
        GAME_OVERLAY_WINDOW_LABEL,
        tauri::WebviewUrl::App("index.html#window=game-overlay".into()),
    )
    .on_page_load(move |_window, payload| {
        let event = match payload.event() {
            tauri::webview::PageLoadEvent::Started => "started",
            tauri::webview::PageLoadEvent::Finished => "finished",
        };
        set_game_overlay_debug(
            &page_load_app,
            format!("page load {event}: {}", payload.url()),
        );
    })
    .title(GAME_OVERLAY_WINDOW_TITLE)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .focused(false)
    .visible(false);

    #[cfg(target_os = "windows")]
    {
        builder = builder
            .always_on_top(true)
            .skip_taskbar(true)
            .fullscreen(true)
            .focusable(false);
    }

    #[cfg(not(target_os = "windows"))]
    {
        builder = builder
            .always_on_top(true)
            .skip_taskbar(true)
            .fullscreen(true)
            .focusable(false);
    }

    let window = builder
        .build()
        .map_err(|e| format!("failed to create game overlay window: {e}"))?;

    apply_game_overlay_capture_style_if_needed(app, &window)?;
    apply_game_overlay_interaction(&window, false)?;
    set_game_overlay_debug(app, "window created");
    Ok(window)
}

#[cfg(not(target_os = "windows"))]
fn request_game_overlay_ui_task<F>(app: &tauri::AppHandle, label: &'static str, task: F)
where
    F: FnOnce(&tauri::AppHandle) -> Result<(), String> + Send + 'static,
{
    let app_handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        if let Err(e) = task(&app_handle) {
            set_game_overlay_error(&app_handle, format!("{label} failed: {e}"));
        }
    }) {
        set_game_overlay_error(app, format!("{label} main-thread dispatch failed: {e}"));
    }
}

fn apply_game_overlay_capture_style_if_needed(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Result<(), String> {
    if app
        .state::<GameOverlayState>()
        .obs_capture_enabled
        .load(Ordering::Relaxed)
    {
        apply_game_overlay_selector_window_style(window)
    } else {
        apply_game_overlay_window_style(window)
    }
}

#[cfg(target_os = "windows")]
fn apply_game_overlay_interaction(
    window: &tauri::WebviewWindow,
    controls_open: bool,
) -> Result<(), String> {
    window
        .set_ignore_cursor_events(!controls_open)
        .map_err(|e| e.to_string())?;
    window
        .set_focusable(controls_open)
        .map_err(|e| e.to_string())?;
    if controls_open {
        let _ = window.set_focus();
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn apply_game_overlay_interaction(
    window: &tauri::WebviewWindow,
    controls_open: bool,
) -> Result<(), String> {
    // tao's Linux backend can panic if cursor-ignore is applied before GTK
    // materializes the window, so non-Windows only toggles focusability.
    window
        .set_focusable(controls_open)
        .map_err(|e| e.to_string())?;
    if controls_open {
        let _ = window.set_focus();
    }
    Ok(())
}

fn set_game_overlay_controls_open_inner(
    app: &tauri::AppHandle,
    state: &GameOverlayState,
    open: bool,
) -> Result<bool, String> {
    #[cfg(not(target_os = "windows"))]
    {
        state
            .controls_suspended_for_focus_loss
            .store(false, Ordering::Relaxed);
        state.controls_open.store(open, Ordering::Relaxed);
        request_game_overlay_ui_task(app, "set overlay controls", move |app| {
            let state = app.state::<GameOverlayState>();
            let window = ensure_game_overlay_window(app)?;
            window.show().map_err(|e| e.to_string())?;
            apply_game_overlay_interaction(&window, open)?;
            app.emit_to(
                GAME_OVERLAY_WINDOW_LABEL,
                "overlay://controls-open-changed",
                open,
            )
            .map_err(|e| e.to_string())?;
            state.window_visible.store(true, Ordering::Relaxed);
            set_game_overlay_frontend_active(app, true);
            set_game_overlay_debug(app, format!("controls_open={open}"));
            Ok(())
        });
        return Ok(open);
    }

    #[cfg(target_os = "windows")]
    {
        state
            .controls_suspended_for_focus_loss
            .store(false, Ordering::Relaxed);
        state.controls_open.store(open, Ordering::Relaxed);
        let window = ensure_game_overlay_window(app)?;
        window.show().map_err(|e| e.to_string())?;
        window.set_always_on_top(true).map_err(|e| e.to_string())?;
        force_game_overlay_topmost(&window)?;
        apply_game_overlay_interaction(&window, open)?;
        app.emit_to(
            GAME_OVERLAY_WINDOW_LABEL,
            "overlay://controls-open-changed",
            open,
        )
        .map_err(|e| e.to_string())?;
        if !open {
            focus_lethal_company_window(app);
        }
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let _ = app_handle.emit_to(
                GAME_OVERLAY_WINDOW_LABEL,
                "overlay://controls-open-changed",
                open,
            );
        });
        set_game_overlay_debug(app, format!("controls_open={open}"));
        Ok(open)
    }
}

fn suspend_game_overlay_controls_for_focus_loss_inner(
    app: &tauri::AppHandle,
    state: &GameOverlayState,
) -> Result<bool, String> {
    if !state.controls_open.load(Ordering::Relaxed) {
        return Ok(false);
    }
    state
        .controls_suspended_for_focus_loss
        .store(false, Ordering::Relaxed);
    state.controls_open.store(false, Ordering::Relaxed);
    #[cfg(not(target_os = "windows"))]
    {
        request_game_overlay_ui_task(app, "suspend overlay controls", move |app| {
            if let Some(window) = app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL) {
                apply_game_overlay_interaction(&window, false)?;
            }
            app.emit_to(
                GAME_OVERLAY_WINDOW_LABEL,
                "overlay://controls-open-changed",
                false,
            )
            .map_err(|e| e.to_string())?;
            set_game_overlay_debug(app, "controls closed after focus loss");
            Ok(())
        });
        return Ok(true);
    }

    #[cfg(target_os = "windows")]
    {
        let window = ensure_game_overlay_window(app)?;
        apply_game_overlay_interaction(&window, false)?;
        app.emit_to(
            GAME_OVERLAY_WINDOW_LABEL,
            "overlay://controls-open-changed",
            false,
        )
        .map_err(|e| e.to_string())?;
        set_game_overlay_debug(app, "controls closed after focus loss");
        Ok(true)
    }
}

#[cfg(target_os = "windows")]
fn force_game_overlay_topmost(window: &tauri::WebviewWindow) -> Result<(), String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    let ok = unsafe {
        SetWindowPos(
            hwnd.0 as HWND,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    if ok == 0 {
        return Err("SetWindowPos(HWND_TOPMOST) failed".to_string());
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn force_game_overlay_topmost(_window: &tauri::WebviewWindow) -> Result<(), String> {
    Ok(())
}

fn hide_game_overlay_window(app: &tauri::AppHandle, close_controls: bool) {
    let state = app.state::<GameOverlayState>();
    if !close_controls && !state.window_visible.load(Ordering::Relaxed) {
        return;
    }
    if let Some(window) = app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL) {
        if close_controls {
            state.controls_open.store(false, Ordering::Relaxed);
            let _ = apply_game_overlay_interaction(&window, false);
            let _ = app.emit_to(
                GAME_OVERLAY_WINDOW_LABEL,
                "overlay://controls-open-changed",
                false,
            );
        }
        let _ = window.hide();
        set_game_overlay_frontend_active(app, false);
        if state.window_visible.swap(false, Ordering::Relaxed) {
            if let Ok(mut last_rect) = state.last_window_rect.lock() {
                *last_rect = None;
            }
            set_game_overlay_debug(
                app,
                format!("window hidden close_controls={close_controls}"),
            );
        }
    }
}

fn request_hide_game_overlay_window(app: &tauri::AppHandle, close_controls: bool) {
    #[cfg(not(target_os = "windows"))]
    request_game_overlay_ui_task(app, "hide overlay window", move |app| {
        hide_game_overlay_window(app, close_controls);
        Ok(())
    });

    #[cfg(target_os = "windows")]
    hide_game_overlay_window(app, close_controls);
}

fn close_game_overlay_for_app_exit(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    #[cfg(target_os = "windows")]
    {
        state
            .native_process_monitor_running
            .store(false, Ordering::Relaxed);
        signal_all_managed_native_overlays(app, "Shutdown");
        let native_pid = state.native_pid.load(Ordering::Relaxed);
        if native_pid != 0 {
            if let Err(error) = signal_native_overlay_event("Shutdown", native_pid) {
                log::warn!("Failed to shut down native overlay for pid {native_pid}: {error}");
            }
        }
    }
    state.monitor_running.store(false, Ordering::Relaxed);
    state
        .stream_overlays_monitor_running
        .store(false, Ordering::Relaxed);
    state.controls_open.store(false, Ordering::Relaxed);
    state.preview_mode.store(false, Ordering::Relaxed);
    state.obs_capture_enabled.store(false, Ordering::Relaxed);
    state
        .obs_capture_owned_preview
        .store(false, Ordering::Relaxed);
    state
        .overlay_frontend_active
        .store(false, Ordering::Relaxed);
    state.window_visible.store(false, Ordering::Relaxed);
    if let Ok(mut last_rect) = state.last_window_rect.lock() {
        *last_rect = None;
    }

    if let Some(window) = app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL) {
        let _ = apply_game_overlay_interaction(&window, false);
        let _ = window.close();
        set_game_overlay_debug(app, "window closed because main window is closing");
    }
}

fn hide_game_overlay(app: &tauri::AppHandle) {
    if app
        .state::<GameOverlayState>()
        .controls_open
        .load(Ordering::Relaxed)
    {
        set_game_overlay_debug(app, "hide skipped because overlay controls are open");
        return;
    }
    #[cfg(target_os = "windows")]
    if find_lethal_company_window(&HashSet::new()).is_some() {
        set_game_overlay_debug(
            app,
            "hide skipped because Lethal Company window still exists",
        );
        return;
    }
    request_hide_game_overlay_window(app, true);
}

fn set_game_overlay_debug(app: &tauri::AppHandle, message: impl Into<String>) {
    let message = message.into();
    log::info!("game overlay: {message}");
    let state = app.state::<GameOverlayState>();
    {
        if let Ok(mut last_message) = state.last_message.lock() {
            *last_message = message;
        };
    }
}

fn set_game_overlay_error(app: &tauri::AppHandle, message: impl Into<String>) {
    let message = message.into();
    log::error!("game overlay: {message}");
    let state = app.state::<GameOverlayState>();
    {
        if let Ok(mut last_error) = state.last_error.lock() {
            *last_error = Some(message.clone());
        };
    }
    {
        if let Ok(mut last_message) = state.last_message.lock() {
            *last_message = message;
        };
    }
}

fn game_overlay_debug_status(state: &GameOverlayState) -> GameOverlayDebugStatus {
    let mut native_managed_pids = state
        .native_managed_pids
        .lock()
        .map(|pids| pids.iter().copied().collect::<Vec<_>>())
        .unwrap_or_default();
    native_managed_pids.sort_unstable();
    GameOverlayDebugStatus {
        controls_open: state.controls_open.load(Ordering::Relaxed),
        monitor_running: state.monitor_running.load(Ordering::Relaxed),
        last_foreground_pid: state.last_foreground_pid.load(Ordering::Relaxed),
        last_match: state.last_match.load(Ordering::Relaxed),
        show_count: state.show_count.load(Ordering::Relaxed),
        last_message: state
            .last_message
            .lock()
            .map(|message| message.clone())
            .unwrap_or_default(),
        last_error: state
            .last_error
            .lock()
            .map(|error| error.clone())
            .unwrap_or_else(|_| Some("overlay debug lock failed".to_string())),
        requested_backend: state
            .requested_backend
            .lock()
            .map(|backend| backend.clone())
            .unwrap_or_else(|_| "unknown".to_string()),
        effective_backend: state
            .effective_backend
            .lock()
            .map(|backend| backend.clone())
            .unwrap_or_else(|_| "unknown".to_string()),
        native_pid: state.native_pid.load(Ordering::Relaxed),
        native_ready: state.native_ready.load(Ordering::Relaxed),
        native_all_processes_enabled: state.native_all_processes_enabled.load(Ordering::Relaxed),
        native_managed_pids,
        native_dll_path: state
            .native_dll_path
            .lock()
            .map(|path| path.clone())
            .unwrap_or_default(),
        native_error: state
            .native_error
            .lock()
            .map(|error| error.clone())
            .unwrap_or_else(|_| Some("native overlay debug lock failed".to_string())),
    }
}

fn start_stream_overlays_monitor(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    if state
        .stream_overlays_monitor_running
        .swap(true, Ordering::Relaxed)
    {
        return;
    }

    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let enabled = read_game_overlay_config(&app_handle)
                .map(|cfg| cfg.general.use_stream_overlays_api && cfg.general.enabled)
                .unwrap_or(false);
            if !enabled {
                app_handle
                    .state::<GameOverlayState>()
                    .stream_overlays_monitor_running
                    .store(false, Ordering::Relaxed);
                break;
            }

            match discord_presence::receive_stream_overlays_data() {
                Some(payload) => {
                    let _ = app_handle.emit("overlay://stream-overlays-updated", &payload);
                }
                None => {}
            }

            std::thread::sleep(std::time::Duration::from_millis(900));
        }
    });
}

#[cfg(target_os = "windows")]
fn foreground_window_pid_and_rect() -> Option<(u32, RECT)> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }

    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return None;
    }

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { GetWindowRect(hwnd, &mut rect) };
    if ok == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }

    Some((pid, rect))
}

#[cfg(target_os = "windows")]
fn windows_process_image_path(pid: u32) -> Option<std::path::PathBuf> {
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_QUERY_INFORMATION,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return None;
    }

    let mut buffer = vec![0u16; 32_768];
    let mut size = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 || size == 0 {
        return None;
    }

    buffer.truncate(size as usize);
    Some(std::path::PathBuf::from(OsString::from_wide(&buffer)))
}

#[cfg(target_os = "windows")]
fn is_lethal_company_process(pid: u32) -> bool {
    windows_process_image_path(pid)
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .map(|name| name.eq_ignore_ascii_case("Lethal Company.exe"))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn lethal_company_process_ids() -> Result<HashSet<u32>, String> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(format!(
            "failed to enumerate Lethal Company processes (Win32 error {})",
            unsafe { GetLastError() }
        ));
    }

    let result = (|| {
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut pids = HashSet::new();
        if unsafe { Process32FirstW(snapshot, &mut entry) } == 0 {
            return Ok(pids);
        }
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if name.eq_ignore_ascii_case("Lethal Company.exe") && entry.th32ProcessID != 0 {
                pids.insert(entry.th32ProcessID);
            }
            if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                break;
            }
        }
        Ok(pids)
    })();
    unsafe { CloseHandle(snapshot) };
    result
}

#[cfg(target_os = "windows")]
fn signal_all_managed_native_overlays(app: &tauri::AppHandle, kind: &str) {
    let pids = app
        .state::<GameOverlayState>()
        .native_managed_pids
        .lock()
        .map(|pids| pids.iter().copied().collect::<Vec<_>>())
        .unwrap_or_default();
    for pid in pids {
        if let Err(error) = signal_native_overlay_event(kind, pid) {
            log::warn!("Failed to signal managed native overlay pid={pid}: {error}");
        }
    }
}

#[cfg(target_os = "windows")]
fn release_managed_native_injection_after_failure(app: &tauri::AppHandle, pid: u32, error: String) {
    let state = app.state::<GameOverlayState>();
    if let Ok(mut pids) = state.native_managed_pids.lock() {
        pids.remove(&pid);
    }
    if let Ok(mut retry_after) = state.native_retry_after.lock() {
        retry_after.insert(
            pid,
            std::time::Instant::now() + std::time::Duration::from_secs(10),
        );
    }
    set_game_overlay_error(app, format!("Native process monitor pid={pid}: {error}"));
}

#[cfg(target_os = "windows")]
fn inject_managed_native_overlay(app: tauri::AppHandle, pid: u32, dll_path: std::path::PathBuf) {
    // The native overlay now loads through the OS PE loader as a `version.dll`
    // proxy placed in the game directory. The watcher cannot stage that proxy
    // into an externally-launched game folder reliably, so a managed
    // injection is no longer possible; only the readiness handshake is kept
    // for a proxy that the loader already mapped (e.g. a game launched from a
    // version dir where the overlay DLL was previously staged).
    let events = match NativeOverlayEvents::create(pid) {
        Ok(events) => events,
        Err(error) => {
            release_managed_native_injection_after_failure(&app, pid, error);
            return;
        }
    };

    if let Ok(mut path) = app.state::<GameOverlayState>().native_dll_path.lock() {
        *path = Some(dll_path.to_string_lossy().to_string());
    }
    set_game_overlay_debug(
        &app,
        format!(
            "native process monitor watching pid={pid}; waiting up to {}s for HTML readiness",
            NATIVE_OVERLAY_READY_TIMEOUT_MS / 1_000
        ),
    );

    let readiness = events.wait_ready(NATIVE_OVERLAY_READY_TIMEOUT_MS);
    match readiness {
        Ok(true) => set_game_overlay_debug(&app, format!("native process monitor ready pid={pid}")),
        Ok(false) => {
            let _ = events.disable();
            set_game_overlay_error(
                &app,
                format!(
                    "Native process monitor pid={pid} did not become ready within {} seconds",
                    NATIVE_OVERLAY_READY_TIMEOUT_MS / 1_000
                ),
            );
        }
        Err(error) => {
            let _ = events.disable();
            set_game_overlay_error(
                &app,
                format!("Native process monitor pid={pid} readiness failed: {error}"),
            );
        }
    }

    const PROCESS_SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE_ACCESS, 0, pid) };
    if !process.is_null() {
        unsafe {
            WaitForSingleObject(process, INFINITE);
            CloseHandle(process);
        }
    } else {
        while is_lethal_company_process(pid) {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    drop(events);
    let state = app.state::<GameOverlayState>();
    if let Ok(mut pids) = state.native_managed_pids.lock() {
        pids.remove(&pid);
    }
    if let Ok(mut retry_after) = state.native_retry_after.lock() {
        retry_after.remove(&pid);
    };
}

#[cfg(target_os = "windows")]
fn start_native_overlay_process_monitor(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    if state
        .native_process_monitor_running
        .swap(true, Ordering::Relaxed)
    {
        return;
    }

    let app_handle = app.clone();
    std::thread::spawn(move || loop {
        let interval_ms = app_handle
            .state::<GameOverlayState>()
            .monitor_interval_ms
            .load(Ordering::Relaxed)
            .clamp(
                GAME_OVERLAY_MONITOR_INTERVAL_MIN_MS,
                GAME_OVERLAY_MONITOR_INTERVAL_MAX_MS,
            );
        std::thread::sleep(std::time::Duration::from_millis(interval_ms));

        let state = app_handle.state::<GameOverlayState>();
        if !state.native_process_monitor_running.load(Ordering::Relaxed) {
            break;
        }
        if !state.native_all_processes_enabled.load(Ordering::Relaxed) {
            continue;
        }

        let active_pids = match lethal_company_process_ids() {
            Ok(pids) => pids,
            Err(error) => {
                set_game_overlay_error(&app_handle, error);
                continue;
            }
        };
        if let Ok(mut retry_after) = state.native_retry_after.lock() {
            retry_after.retain(|pid, _| active_pids.contains(pid));
        }

        for pid in active_pids {
            if pid == state.native_pid.load(Ordering::Relaxed) {
                continue;
            }
            let now = std::time::Instant::now();
            let retry_blocked = state
                .native_retry_after
                .lock()
                .map(|retry_after| retry_after.get(&pid).is_some_and(|at| *at > now))
                .unwrap_or(true);
            if retry_blocked {
                continue;
            }
            let claimed = state
                .native_managed_pids
                .lock()
                .map(|mut pids| pids.insert(pid))
                .unwrap_or(false);
            if !claimed {
                continue;
            }

            let dll_path = match resolve_native_overlay_dll(&app_handle) {
                Ok(path) => path,
                Err(error) => {
                    release_managed_native_injection_after_failure(&app_handle, pid, error);
                    continue;
                }
            };
            let injection_app = app_handle.clone();
            std::thread::spawn(move || {
                inject_managed_native_overlay(injection_app, pid, dll_path);
            });
        }
    });
}

#[cfg(target_os = "windows")]
fn windows_window_title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; len as usize + 1];
    let written = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if written <= 0 {
        return String::new();
    }
    buffer.truncate(written as usize);
    String::from_utf16_lossy(&buffer)
}

#[cfg(target_os = "windows")]
fn is_lethal_company_window_title(title: &str) -> bool {
    title.to_ascii_lowercase().contains("lethal company")
}

#[cfg(target_os = "windows")]
fn foreground_matches_game(foreground_pid: u32, active_pids: &HashSet<u32>) -> bool {
    active_pids.contains(&foreground_pid) || is_lethal_company_process(foreground_pid)
}

#[cfg(target_os = "windows")]
struct FindLethalCompanyWindowState {
    active_pids: HashSet<u32>,
    result: Option<(u32, HWND, RECT)>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_lethal_company_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }

    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return 1;
    }

    let title = windows_window_title(hwnd);
    let matches = state_matches_window_pid_or_title(pid, &title, unsafe {
        &*(lparam as *const FindLethalCompanyWindowState)
    });
    if !matches {
        return 1;
    }

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { GetWindowRect(hwnd, &mut rect) };
    if ok == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return 1;
    }

    let state = unsafe { &mut *(lparam as *mut FindLethalCompanyWindowState) };
    state.result = Some((pid, hwnd, rect));
    0
}

#[cfg(target_os = "windows")]
fn state_matches_window_pid_or_title(
    pid: u32,
    title: &str,
    state: &FindLethalCompanyWindowState,
) -> bool {
    state.active_pids.contains(&pid)
        || is_lethal_company_window_title(title)
        || is_lethal_company_process(pid)
}

#[cfg(target_os = "windows")]
fn find_lethal_company_window(active_pids: &HashSet<u32>) -> Option<(u32, RECT)> {
    find_lethal_company_window_with_handle(active_pids).map(|(pid, _hwnd, rect)| (pid, rect))
}

#[cfg(target_os = "windows")]
fn find_lethal_company_window_with_handle(active_pids: &HashSet<u32>) -> Option<(u32, HWND, RECT)> {
    let mut state = FindLethalCompanyWindowState {
        active_pids: active_pids.clone(),
        result: None,
    };
    unsafe {
        EnumWindows(
            Some(enum_lethal_company_window),
            &mut state as *mut FindLethalCompanyWindowState as LPARAM,
        );
    }
    state.result
}

#[cfg(target_os = "windows")]
fn focus_lethal_company_window(app: &tauri::AppHandle) -> bool {
    let active_pids: HashSet<u32> = app
        .state::<GameState>()
        .active
        .lock()
        .map(|active_games| {
            active_games
                .iter()
                .map(|active| active.child.id())
                .collect()
        })
        .unwrap_or_default();
    let Some((_pid, hwnd, _rect)) = find_lethal_company_window_with_handle(&active_pids) else {
        set_game_overlay_debug(
            app,
            "focus restore skipped because no Lethal Company window was found",
        );
        return false;
    };
    let ok = unsafe { SetForegroundWindow(hwnd) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        set_game_overlay_error(
            app,
            format!("failed to restore Lethal Company focus: {err}"),
        );
        return false;
    }
    set_game_overlay_debug(
        app,
        "Lethal Company focus restored after overlay menu close",
    );
    true
}

#[cfg(target_os = "windows")]
fn overlay_target_window(active_pids: &HashSet<u32>) -> Option<(u32, RECT)> {
    if let Some((foreground_pid, rect)) = foreground_window_pid_and_rect() {
        if foreground_matches_game(foreground_pid, active_pids) {
            return Some((foreground_pid, rect));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn foreground_lethal_company_window() -> Option<(u32, RECT)> {
    let (foreground_pid, rect) = foreground_window_pid_and_rect()?;
    if is_lethal_company_process(foreground_pid) {
        Some((foreground_pid, rect))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn show_game_overlay_attached_to_rect(
    app: &tauri::AppHandle,
    overlay_state: &GameOverlayState,
    controls_open: bool,
    target_pid: u32,
    rect: RECT,
    source: &str,
) {
    let Ok(window) = ensure_game_overlay_window(app) else {
        set_game_overlay_error(app, "failed to create overlay window in monitor");
        return;
    };
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;
    let was_visible = overlay_state.window_visible.load(Ordering::Relaxed);
    let next_rect = GameOverlayWindowRect {
        left: rect.left,
        top: rect.top,
        width,
        height,
    };
    let should_update_rect = overlay_state
        .last_window_rect
        .lock()
        .map(|mut last_rect| {
            if last_rect.as_ref() == Some(&next_rect) && was_visible {
                false
            } else {
                *last_rect = Some(next_rect);
                true
            }
        })
        .unwrap_or(true);

    if should_update_rect {
        if let Err(e) = window.set_fullscreen(false) {
            set_game_overlay_error(app, format!("{source} set_fullscreen(false) failed: {e}"));
        }
        if let Err(e) = window.set_position(tauri::PhysicalPosition::new(rect.left, rect.top)) {
            set_game_overlay_error(app, format!("{source} set_position failed: {e}"));
        }
        if let Err(e) = window.set_size(tauri::PhysicalSize::new(width, height)) {
            set_game_overlay_error(app, format!("{source} set_size failed: {e}"));
        }
    }

    if !was_visible || controls_open {
        if let Err(e) = window.set_always_on_top(true) {
            set_game_overlay_error(app, format!("{source} set_always_on_top failed: {e}"));
        }
        if let Err(e) = force_game_overlay_topmost(&window) {
            set_game_overlay_error(app, format!("{source} force topmost failed: {e}"));
        }
        if let Err(e) = apply_game_overlay_interaction(&window, controls_open) {
            set_game_overlay_error(app, format!("{source} apply interaction failed: {e}"));
        }
        if let Err(e) = window.show() {
            set_game_overlay_error(app, format!("{source} show failed: {e}"));
            return;
        }
    }

    overlay_state.window_visible.store(true, Ordering::Relaxed);
    set_game_overlay_frontend_active(app, true);
    overlay_state
        .last_foreground_pid
        .store(target_pid, Ordering::Relaxed);
    overlay_state.last_match.store(true, Ordering::Relaxed);
    if !was_visible || controls_open {
        let count = overlay_state.show_count.fetch_add(1, Ordering::Relaxed) + 1;
        if count <= 6 || controls_open {
            set_game_overlay_debug(
                app,
                format!(
                    "{source} window shown pid={target_pid} rect=({},{} {}x{}) controls_open={controls_open} count={count}",
                    rect.left, rect.top, width, height
                ),
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn maybe_emit_game_overlay_open_hint(
    app: &tauri::AppHandle,
    overlay_state: &GameOverlayState,
    target_pid: u32,
    controls_open: bool,
) {
    if controls_open {
        if let Ok(mut focus_started) = overlay_state.open_hint_focus_started.lock() {
            *focus_started = None;
        }
        return;
    }
    let focus_started_at = match overlay_state.open_hint_focus_started.lock() {
        Ok(mut focus_started) => match *focus_started {
            Some((pid, started_at)) if pid == target_pid => started_at,
            _ => {
                let started_at = std::time::Instant::now();
                *focus_started = Some((target_pid, started_at));
                return;
            }
        },
        Err(_) => return,
    };
    if focus_started_at.elapsed() < GAME_OVERLAY_OPEN_HINT_FOCUS_DELAY {
        return;
    }
    let should_emit = overlay_state
        .open_hint_shown_pids
        .lock()
        .map(|mut shown| shown.insert(target_pid))
        .unwrap_or(false);
    if !should_emit {
        return;
    }
    let shortcut = read_game_overlay_config(app)
        .map(|cfg| cfg.general.overlay_key)
        .unwrap_or_else(|_| "Insert".to_string());
    let payload = GameOverlayOpenHintPayload {
        shortcut,
        duration_ms: GAME_OVERLAY_OPEN_HINT_DURATION_MS,
    };
    let _ = app.emit_to(
        GAME_OVERLAY_WINDOW_LABEL,
        "overlay://open-config-hint",
        payload.clone(),
    );
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let _ = app_handle.emit_to(
            GAME_OVERLAY_WINDOW_LABEL,
            "overlay://open-config-hint",
            payload,
        );
    });
}

#[cfg(target_os = "windows")]
fn foreground_is_game_overlay_window(app: &tauri::AppHandle) -> bool {
    let foreground_hwnd = unsafe { GetForegroundWindow() };
    if foreground_hwnd.is_null() {
        return false;
    }
    app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL)
        .and_then(|window| window.hwnd().ok())
        .map(|hwnd| hwnd.0 as HWND == foreground_hwnd)
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn suspend_game_overlay_controls_after_focus_loss(
    app: &tauri::AppHandle,
    overlay_state: &GameOverlayState,
) {
    if let Err(e) = suspend_game_overlay_controls_for_focus_loss_inner(app, overlay_state) {
        log::warn!("Failed to suspend game overlay controls after focus loss: {e}");
    }
}

#[cfg(target_os = "windows")]
fn restore_game_overlay_controls_after_focus_return(
    app: &tauri::AppHandle,
    overlay_state: &GameOverlayState,
) {
    if !overlay_state
        .controls_suspended_for_focus_loss
        .load(Ordering::Relaxed)
        || overlay_state.controls_open.load(Ordering::Relaxed)
    {
        return;
    }
    if let Err(e) = set_game_overlay_controls_open_inner(app, overlay_state, true) {
        log::warn!("Failed to restore game overlay controls after focus return: {e}");
    }
}

fn set_game_overlay_frontend_active(app: &tauri::AppHandle, active: bool) {
    let overlay_state = app.state::<GameOverlayState>();
    if overlay_state
        .overlay_frontend_active
        .swap(active, Ordering::Relaxed)
        == active
    {
        return;
    }
    let _ = app.emit_to(
        GAME_OVERLAY_WINDOW_LABEL,
        "overlay://active-changed",
        active,
    );
    set_game_overlay_debug(app, format!("frontend_active={active}"));
}

fn deactivate_game_overlay_frontend_after_focus_loss(
    app: &tauri::AppHandle,
    overlay_state: &GameOverlayState,
    close_controls: bool,
) {
    if close_controls || overlay_state.controls_open.load(Ordering::Relaxed) {
        overlay_state.controls_open.store(false, Ordering::Relaxed);
        if let Some(window) = app.get_webview_window(GAME_OVERLAY_WINDOW_LABEL) {
            let _ = apply_game_overlay_interaction(&window, false);
        }
        let _ = app.emit_to(
            GAME_OVERLAY_WINDOW_LABEL,
            "overlay://controls-open-changed",
            false,
        );
    }
    set_game_overlay_frontend_active(app, false);
}

#[cfg(target_os = "windows")]
fn game_overlay_should_ignore_window_management_shortcut() -> bool {
    fn key_down(vkey: i32) -> bool {
        unsafe { GetAsyncKeyState(vkey) < 0 }
    }

    let alt_tab = key_down(VK_ALT_KEY) && key_down(VK_TAB_KEY);
    let win_down = key_down(VK_LWIN_KEY) || key_down(VK_RWIN_KEY);
    let win_tab = win_down && key_down(VK_TAB_KEY);
    let win_arrow = win_down
        && (key_down(VK_LEFT_KEY)
            || key_down(VK_RIGHT_KEY)
            || key_down(VK_UP_KEY)
            || key_down(VK_DOWN_KEY));

    alt_tab || win_tab || win_arrow
}

#[cfg(target_os = "windows")]
fn start_game_overlay_monitor(app: &tauri::AppHandle) {
    let overlay_state = app.state::<GameOverlayState>();
    if overlay_state.monitor_running.swap(true, Ordering::Relaxed) {
        return;
    }
    set_game_overlay_debug(app, "monitor started");

    let app_handle = app.clone();
    std::thread::spawn(move || loop {
        let interval_ms = app_handle
            .state::<GameOverlayState>()
            .monitor_interval_ms
            .load(Ordering::Relaxed)
            .clamp(
                GAME_OVERLAY_MONITOR_INTERVAL_MIN_MS,
                GAME_OVERLAY_MONITOR_INTERVAL_MAX_MS,
            );
        std::thread::sleep(std::time::Duration::from_millis(interval_ms));

        let overlay_state = app_handle.state::<GameOverlayState>();
        if !overlay_state.monitor_running.load(Ordering::Relaxed) {
            break;
        }
        if game_overlay_should_ignore_window_management_shortcut() {
            continue;
        }
        if !overlay_state.overlay_enabled.load(Ordering::Relaxed) {
            hide_game_overlay_window(&app_handle, true);
            continue;
        }

        let active_pids: HashSet<u32> = app_handle
            .state::<GameState>()
            .active
            .lock()
            .map(|active_games| {
                active_games
                    .iter()
                    .map(|active| active.child.id())
                    .collect()
            })
            .unwrap_or_default();

        let mut controls_open = overlay_state.controls_open.load(Ordering::Relaxed);
        if active_pids.is_empty() {
            overlay_state.last_match.store(false, Ordering::Relaxed);

            if let Some((target_pid, rect)) = foreground_lethal_company_window() {
                restore_game_overlay_controls_after_focus_return(
                    &app_handle,
                    overlay_state.inner(),
                );
                controls_open = overlay_state.controls_open.load(Ordering::Relaxed);
                let source = if overlay_state.preview_mode.load(Ordering::Relaxed) {
                    "preview"
                } else {
                    "auto"
                };
                show_game_overlay_attached_to_rect(
                    &app_handle,
                    overlay_state.inner(),
                    controls_open,
                    target_pid,
                    rect,
                    source,
                );
                maybe_emit_game_overlay_open_hint(
                    &app_handle,
                    overlay_state.inner(),
                    target_pid,
                    controls_open,
                );
                continue;
            }

            if let Ok(mut focus_started) = overlay_state.open_hint_focus_started.lock() {
                *focus_started = None;
            }

            if controls_open && foreground_is_game_overlay_window(&app_handle) {
                continue;
            }
            if controls_open && overlay_state.file_dialog_active.load(Ordering::Relaxed) {
                continue;
            }
            if controls_open {
                suspend_game_overlay_controls_after_focus_loss(&app_handle, overlay_state.inner());
            }

            if overlay_state.obs_capture_enabled.load(Ordering::Relaxed)
                && overlay_state.preview_mode.load(Ordering::Relaxed)
            {
                continue;
            }

            deactivate_game_overlay_frontend_after_focus_loss(
                &app_handle,
                overlay_state.inner(),
                true,
            );
            continue;
        }
        let target_window = overlay_target_window(&active_pids);
        let Some((foreground_pid, rect)) = target_window else {
            overlay_state.last_match.store(false, Ordering::Relaxed);
            if let Ok(mut focus_started) = overlay_state.open_hint_focus_started.lock() {
                *focus_started = None;
            }
            if controls_open && foreground_is_game_overlay_window(&app_handle) {
                continue;
            }
            if controls_open && overlay_state.file_dialog_active.load(Ordering::Relaxed) {
                continue;
            }
            if controls_open {
                suspend_game_overlay_controls_after_focus_loss(&app_handle, overlay_state.inner());
            }
            deactivate_game_overlay_frontend_after_focus_loss(
                &app_handle,
                overlay_state.inner(),
                false,
            );
            continue;
        };
        overlay_state
            .last_foreground_pid
            .store(foreground_pid, Ordering::Relaxed);

        restore_game_overlay_controls_after_focus_return(&app_handle, overlay_state.inner());
        controls_open = overlay_state.controls_open.load(Ordering::Relaxed);
        overlay_state.last_match.store(true, Ordering::Relaxed);

        show_game_overlay_attached_to_rect(
            &app_handle,
            overlay_state.inner(),
            controls_open,
            foreground_pid,
            rect,
            "monitor",
        );
        maybe_emit_game_overlay_open_hint(
            &app_handle,
            overlay_state.inner(),
            foreground_pid,
            controls_open,
        );
    });
}

#[cfg(not(target_os = "windows"))]
fn start_game_overlay_monitor(app: &tauri::AppHandle) {
    if !app
        .state::<GameOverlayState>()
        .overlay_enabled
        .load(Ordering::Relaxed)
    {
        request_hide_game_overlay_window(app, true);
        return;
    }
    request_game_overlay_ui_task(app, "show overlay window", |app| {
        let window = ensure_game_overlay_window(app)?;
        window.set_fullscreen(true).map_err(|e| e.to_string())?;
        window.set_always_on_top(true).map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
        app.state::<GameOverlayState>()
            .window_visible
            .store(true, Ordering::Relaxed);
        set_game_overlay_frontend_active(app, true);
        Ok(())
    });
}

fn show_game_overlay(app: &tauri::AppHandle) {
    if !app
        .state::<GameOverlayState>()
        .overlay_enabled
        .load(Ordering::Relaxed)
    {
        request_hide_game_overlay_window(app, true);
        return;
    }
    #[cfg(not(target_os = "windows"))]
    {
        start_game_overlay_monitor(app);
        return;
    }

    #[cfg(target_os = "windows")]
    {
        if let Err(e) = ensure_game_overlay_window(app) {
            log::warn!("{e}");
            return;
        }
        start_game_overlay_monitor(app);
    }
}

fn should_emit_game_overlay_input(app: &tauri::AppHandle) -> bool {
    let state = app.state::<GameOverlayState>();
    if state.controls_open.load(Ordering::Relaxed) || state.preview_mode.load(Ordering::Relaxed) {
        return true;
    }
    if !state.overlay_enabled.load(Ordering::Relaxed) {
        return false;
    }

    #[cfg(target_os = "windows")]
    {
        let active_pids: HashSet<u32> = app
            .state::<GameState>()
            .active
            .lock()
            .map(|active_games| {
                active_games
                    .iter()
                    .map(|active| active.child.id())
                    .collect()
            })
            .unwrap_or_default();
        return overlay_target_window(&active_pids).is_some()
            || foreground_lethal_company_window().is_some();
    }

    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[cfg(target_os = "windows")]
fn clear_game_overlay_input_down_state(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    if let Ok(mut down) = state.overlay_shortcut_down.lock() {
        down.clear();
    }
    if let Ok(mut down) = state.overlay_input_down_shortcuts.lock() {
        down.clear();
    };
}

#[cfg(target_os = "windows")]
fn update_game_overlay_shortcut_state(
    down: &Mutex<HashSet<String>>,
    shortcut: &str,
    pressed: bool,
) -> Option<ShortcutState> {
    let Ok(mut down) = down.lock() else {
        return None;
    };
    if pressed {
        down.insert(shortcut.to_string())
            .then_some(ShortcutState::Pressed)
    } else {
        down.remove(shortcut).then_some(ShortcutState::Released)
    }
}

#[cfg(target_os = "windows")]
fn poll_game_overlay_input_shortcuts(app: &tauri::AppHandle) {
    if !should_emit_game_overlay_input(app) {
        clear_game_overlay_input_down_state(app);
        return;
    }

    let state = app.state::<GameOverlayState>();
    let modifiers = current_overlay_shortcut_modifier_state();
    let overlay_shortcut = state
        .registered_overlay_shortcut
        .lock()
        .ok()
        .and_then(|shortcut| shortcut.clone());
    let watched: Vec<String> = state
        .registered_overlay_input_shortcuts
        .lock()
        .map(|shortcuts| shortcuts.iter().cloned().collect())
        .unwrap_or_default();

    if let Some(shortcut) = overlay_shortcut {
        let pressed = overlay_shortcut_is_pressed(&shortcut, modifiers);
        if let Some(shortcut_state) =
            update_game_overlay_shortcut_state(&state.overlay_shortcut_down, &shortcut, pressed)
        {
            emit_game_overlay_input_shortcut(app, &shortcut, shortcut_state, "overlay-key");
            if shortcut_state == ShortcutState::Pressed {
                handle_game_overlay_shortcut(app, &shortcut);
            }
        }
    }

    if watched.is_empty() {
        return;
    }

    for shortcut in watched {
        let pressed = overlay_shortcut_is_pressed(&shortcut, modifiers);
        if let Some(shortcut_state) = update_game_overlay_shortcut_state(
            &state.overlay_input_down_shortcuts,
            &shortcut,
            pressed,
        ) {
            emit_game_overlay_input_shortcut(app, &shortcut, shortcut_state, "module-key");
        }
    }
}

#[cfg(target_os = "windows")]
fn game_overlay_input_monitor_needed(app: &tauri::AppHandle) -> bool {
    let overlay_state = app.state::<GameOverlayState>();
    if !overlay_state.overlay_enabled.load(Ordering::Relaxed)
        && !overlay_state.preview_mode.load(Ordering::Relaxed)
        && !overlay_state.controls_open.load(Ordering::Relaxed)
    {
        return false;
    }
    let foreground_hwnd = unsafe { GetForegroundWindow() };
    if foreground_hwnd.is_null() {
        return false;
    }

    if app
        .get_webview_window(GAME_OVERLAY_WINDOW_LABEL)
        .and_then(|window| window.hwnd().ok())
        .map(|hwnd| hwnd.0 as HWND == foreground_hwnd)
        .unwrap_or(false)
    {
        return true;
    }

    let mut foreground_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(foreground_hwnd, &mut foreground_pid);
    }
    if foreground_pid == 0 {
        return false;
    }

    let active_game = app
        .state::<GameState>()
        .active
        .lock()
        .map(|active_games| {
            active_games
                .iter()
                .any(|active| active.child.id() == foreground_pid)
        })
        .unwrap_or(false);

    active_game || is_lethal_company_window_title(&windows_window_title(foreground_hwnd))
}

#[cfg(target_os = "windows")]
fn start_game_overlay_input_monitor(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    if state.input_monitor_running.swap(true, Ordering::Relaxed) {
        return;
    }

    let app_handle = app.clone();
    std::thread::spawn(move || {
        let mut was_active = false;
        loop {
            let active = game_overlay_input_monitor_needed(&app_handle);
            if active {
                was_active = true;
                poll_game_overlay_input_shortcuts(&app_handle);
                std::thread::sleep(std::time::Duration::from_millis(
                    GAME_OVERLAY_INPUT_POLL_INTERVAL_MS,
                ));
                continue;
            }

            if was_active {
                clear_game_overlay_input_down_state(&app_handle);
                was_active = false;
            }
            std::thread::sleep(std::time::Duration::from_millis(
                GAME_OVERLAY_INPUT_IDLE_INTERVAL_MS,
            ));
        }
    });
    set_game_overlay_debug(app, "non-blocking overlay input monitor started");
}

fn emit_game_overlay_input_shortcut(
    app: &tauri::AppHandle,
    shortcut_label: &str,
    state: ShortcutState,
    source: &str,
) {
    if !should_emit_game_overlay_input(app) {
        return;
    }
    let event_state = match state {
        ShortcutState::Pressed => "Pressed",
        ShortcutState::Released => "Released",
    };
    let payload = GameOverlayInputShortcutPayload {
        id: app
            .state::<GameOverlayState>()
            .input_count
            .fetch_add(1, Ordering::Relaxed),
        shortcut: shortcut_label.to_string(),
        state: event_state.to_string(),
        source: source.to_string(),
    };
    let _ = app.emit("overlay://input-shortcut", payload);
}

fn handle_game_overlay_shortcut(app: &tauri::AppHandle, shortcut_label: &str) {
    if !app
        .state::<GameOverlayState>()
        .overlay_enabled
        .load(Ordering::Relaxed)
    {
        set_game_overlay_debug(
            app,
            "overlay shortcut ignored because HQLC overlay is disabled",
        );
        return;
    }
    let active_pids: HashSet<u32> = app
        .state::<GameState>()
        .active
        .lock()
        .map(|active_games| {
            active_games
                .iter()
                .map(|active| active.child.id())
                .collect()
        })
        .unwrap_or_default();
    if active_pids.is_empty() {
        let state = app.state::<GameOverlayState>();
        #[cfg(target_os = "windows")]
        {
            if !state.controls_open.load(Ordering::Relaxed)
                && foreground_lethal_company_window().is_none()
            {
                set_game_overlay_debug(
                    app,
                    "overlay shortcut ignored because Lethal Company is not focused",
                );
                return;
            }
        }
        let source = if state.preview_mode.load(Ordering::Relaxed) {
            "preview"
        } else {
            "auto"
        };
        set_game_overlay_debug(
            app,
            format!("{shortcut_label} accepted for {source} Lethal Company window"),
        );
        let next_open = !state.controls_open.load(Ordering::Relaxed);
        if let Err(e) = set_game_overlay_controls_open_inner(app, state.inner(), next_open) {
            log::warn!("Failed to toggle game overlay controls: {e}");
        }
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let state = app.state::<GameOverlayState>();
        if state.controls_open.load(Ordering::Relaxed) {
            let next_open = !state.controls_open.load(Ordering::Relaxed);
            if let Err(e) = set_game_overlay_controls_open_inner(app, state.inner(), next_open) {
                log::warn!("Failed to toggle game overlay controls: {e}");
            }
            return;
        }
        let Some((target_pid, _)) = overlay_target_window(&active_pids) else {
            let foreground = foreground_window_pid_and_rect()
                .map(|(pid, _)| {
                    let image = windows_process_image_path(pid)
                        .map(|path| path.to_string_lossy().to_string())
                        .unwrap_or_else(|| "unknown".to_string());
                    format!("foreground pid={pid}, image={image}")
                })
                .unwrap_or_else(|| "no foreground window".to_string());
            set_game_overlay_error(
                app,
                format!(
                    "{shortcut_label} pressed but no Lethal Company window was found ({foreground})"
                ),
            );
            return;
        };
        set_game_overlay_debug(
            app,
            format!("{shortcut_label} accepted for Lethal Company pid={target_pid}"),
        );
    }
    let state = app.state::<GameOverlayState>();
    let next_open = !state.controls_open.load(Ordering::Relaxed);
    if let Err(e) = set_game_overlay_controls_open_inner(app, state.inner(), next_open) {
        log::warn!("Failed to toggle game overlay controls: {e}");
    }
}

fn register_game_overlay_shortcut(app: &tauri::AppHandle) {
    let shortcut_label = read_game_overlay_config(app)
        .map(|cfg| cfg.general.overlay_key)
        .unwrap_or_else(|_| "Insert".to_string());
    let state = app.state::<GameOverlayState>();
    let mut registered = state.registered_overlay_shortcut.lock().unwrap();

    if registered
        .as_ref()
        .map(|current| current.eq_ignore_ascii_case(&shortcut_label))
        .unwrap_or(false)
    {
        #[cfg(target_os = "windows")]
        start_game_overlay_input_monitor(app);
        return;
    }

    if let Some(previous_label) = registered.take() {
        #[cfg(target_os = "windows")]
        {
            state
                .overlay_shortcut_down
                .lock()
                .unwrap()
                .remove(&previous_label);
        }

        #[cfg(not(target_os = "windows"))]
        {
            let previous_shortcuts = overlay_shortcuts_for_key(&previous_label);
            if !previous_shortcuts.is_empty() {
                if let Err(e) = app
                    .global_shortcut()
                    .unregister_multiple(previous_shortcuts)
                {
                    log::warn!(
                        "Failed to unregister previous overlay shortcut {previous_label}: {e}"
                    );
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if overlay_shortcut_specs_for_key(&shortcut_label).is_empty() {
            set_game_overlay_error(
                app,
                format!("Unsupported overlay shortcut: {shortcut_label}"),
            );
            return;
        }

        *registered = Some(shortcut_label.clone());
        start_game_overlay_input_monitor(app);
        set_game_overlay_debug(
            app,
            format!("registered overlay shortcut monitor {shortcut_label}"),
        );
        return;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let shortcuts = overlay_shortcuts_for_key(&shortcut_label);
        if shortcuts.is_empty() {
            set_game_overlay_error(
                app,
                format!("Unsupported overlay shortcut: {shortcut_label}"),
            );
            return;
        }

        let shortcut_label_for_handler = shortcut_label.clone();
        match app
            .global_shortcut()
            .on_shortcuts(shortcuts, move |app, _shortcut, event| {
                emit_game_overlay_input_shortcut(
                    app,
                    &shortcut_label_for_handler,
                    event.state,
                    "overlay-key",
                );
                if event.state != ShortcutState::Pressed {
                    return;
                }
                handle_game_overlay_shortcut(app, &shortcut_label_for_handler);
            }) {
            Ok(()) => {
                set_game_overlay_debug(
                    app,
                    format!("registered overlay shortcut {shortcut_label}"),
                );
                *registered = Some(shortcut_label);
            }
            Err(e) => {
                set_game_overlay_error(
                    app,
                    format!("Failed to register overlay shortcut {shortcut_label}: {e}"),
                );
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn suspend_game_overlay_shortcut_for_native(app: &tauri::AppHandle) {
    let state = app.state::<GameOverlayState>();
    let shortcut_label = state
        .registered_overlay_shortcut
        .lock()
        .ok()
        .and_then(|mut registered| registered.take());
    let Some(shortcut_label) = shortcut_label else {
        return;
    };

    let shortcuts = overlay_shortcuts_for_key(&shortcut_label);
    if !shortcuts.is_empty() {
        if let Err(error) = app.global_shortcut().unregister_multiple(shortcuts) {
            log::warn!(
                "Failed to release overlay shortcut {shortcut_label} for native Wine overlay: {error}"
            );
            // Keep the bookkeeping aligned with the actual registration so a
            // later retry can unregister it before attempting to re-register.
            if let Ok(mut registered) = state.registered_overlay_shortcut.lock() {
                *registered = Some(shortcut_label);
            }
            return;
        }
    }
    set_game_overlay_debug(
        app,
        format!(
            "released launcher shortcut {shortcut_label} for native Wine overlay input"
        ),
    );
}

fn normalize_mod_id(dev: &str, name: &str) -> DisabledMod {
    DisabledMod {
        dev: dev.trim().to_lowercase(),
        name: name.trim().to_lowercase(),
    }
}

fn normalize_mod_key(dev: &str, name: &str) -> String {
    let id = normalize_mod_id(dev, name);
    format!("{}::{}", id.dev, id.name)
}

fn mod_keys_from_pairs(mods: &[(String, String)]) -> HashSet<String> {
    mods.iter()
        .map(|(dev, name)| normalize_mod_key(dev, name))
        .collect()
}

fn disabled_mod_keys(disabled_mods: &[DisabledMod]) -> HashSet<String> {
    disabled_mods
        .iter()
        .map(|m| normalize_mod_key(&m.dev, &m.name))
        .collect()
}

fn add_disabled_mod(list: &mut DisableModFile, dev: &str, name: &str) -> bool {
    let id = normalize_mod_id(dev, name);
    if list.mods.iter().any(|m| m == &id) {
        return false;
    }
    list.mods.push(id);
    list.mods
        .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    list.mods.dedup();
    true
}

fn replay_enabled_in_roots(roots: &[&Path], disabled_keys: &HashSet<String>) -> bool {
    !disabled_keys.contains("asta::replay")
        && roots.iter().any(|root| mod_dir_for(root, "asta", "Replay").is_some())
}

fn disable_cullfactory_for_replay(
    list: &mut DisableModFile,
    roots: &[&Path],
) -> Result<bool, String> {
    for root in roots {
        if let Some(dir) = mod_dir_for(root, "fumiko", "CullFactory") {
            set_mod_files_old_suffix(&dir, false)?;
        }
    }
    Ok(add_disabled_mod(list, "fumiko", "CullFactory"))
}

fn manifest_disabled_base_mods_for_version(
    mods_cfg: &ModsConfig,
    version: u32,
) -> Vec<(String, String)> {
    mods_cfg
        .mods
        .iter()
        .filter(|m| !m.enabled && m.tags.is_empty() && m.is_install_compatible(version))
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect()
}

pub(crate) fn ensure_manifest_disabled_mods_disabled_for_version(
    app: &tauri::AppHandle,
    version: u32,
    mods_cfg: &ModsConfig,
) -> Result<(), String> {
    let disabled_mods = manifest_disabled_base_mods_for_version(mods_cfg, version);
    if !disabled_mods.is_empty() {
        let mut list = read_disablemod(app)?;
        let mut changed = false;
        for (dev, name) in &disabled_mods {
            let id = normalize_mod_id(dev, name);
            if list.mods.iter().any(|m| m == &id) {
                continue;
            }
            list.mods.push(id);
            changed = true;
        }
        if changed {
            list.mods
                .sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
            list.mods.dedup();
            write_disablemod(app, &list)?;
        }
    }

    apply_effective_mod_states_for_version(app, version, &[], &[])
}


#[cfg(test)]
mod replay_compatibility_tests {
    use super::*;
    use std::path::PathBuf;

    struct TestDir(PathBuf);
    impl TestDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "hq-replay-{}-{}-{}", std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn add_mod(&self, folder: &str) {
            std::fs::create_dir(self.0.join(folder)).unwrap();
            std::fs::write(self.0.join(folder).join("plugin.dll"), b"test").unwrap();
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn enabled_replay_disables_cullfactory_even_when_forced_on() {
        let root = TestDir::new();
        for folder in ["AsTa-RePlAy", "fumiko-CullFactory", "other-Mod"] {
            root.add_mod(folder);
        }
        sync_mod_dirs_with_effective_state(
            &root.0, &HashSet::new(), &HashSet::new(),
            &HashSet::from(["fumiko::cullfactory".to_string()]),
        ).unwrap();
        assert!(root.0.join("fumiko-CullFactory/plugin.dll.old").exists());
        assert!(root.0.join("AsTa-RePlAy/plugin.dll").exists());
        assert!(root.0.join("other-Mod/plugin.dll").exists());
    }

    #[test]
    fn disabled_or_absent_replay_allows_cullfactory() {
        for installed in [false, true] {
            let root = TestDir::new();
            root.add_mod("fumiko-CullFactory");
            if installed { root.add_mod("asta-Replay"); }
            sync_mod_dirs_with_effective_state(
                &root.0, &HashSet::from(["asta::replay".to_string()]),
                &HashSet::new(), &HashSet::new(),
            ).unwrap();
            assert!(root.0.join("fumiko-CullFactory/plugin.dll").exists());
        }
    }

    #[test]
    fn forced_enabled_replay_overrides_forced_disabled_replay() {
        let root = TestDir::new();
        root.add_mod("asta-Replay");
        root.add_mod("fumiko-CullFactory");
        sync_mod_dirs_with_effective_state(
            &root.0, &HashSet::new(),
            &HashSet::from(["asta::replay".to_string()]),
            &HashSet::from(["asta::replay".to_string(), "fumiko::cullfactory".to_string()]),
        ).unwrap();
        assert!(root.0.join("asta-Replay/plugin.dll").exists());
        assert!(root.0.join("fumiko-CullFactory/plugin.dll.old").exists());
    }

    #[test]
    fn replay_reconciliation_updates_files_and_preferences_across_roots() {
        let plugins = TestDir::new();
        let patchers = TestDir::new();
        plugins.add_mod("asta-Replay");
        patchers.add_mod("fumiko-CullFactory");
        let roots = [plugins.0.as_path(), patchers.0.as_path()];
        let mut list = DisableModFile { version: 7, mods: vec![] };
        assert!(replay_enabled_in_roots(&roots, &disabled_mod_keys(&list.mods)));
        assert!(disable_cullfactory_for_replay(&mut list, &roots).unwrap());
        assert!(patchers.0.join("fumiko-CullFactory/plugin.dll.old").exists());
        assert_eq!(list.mods, vec![normalize_mod_id("fumiko", "CullFactory")]);
        assert!(!disable_cullfactory_for_replay(&mut list, &roots).unwrap());
        add_disabled_mod(&mut list, "asta", "Replay");
        assert!(!replay_enabled_in_roots(&roots, &disabled_mod_keys(&list.mods)));
    }
}

fn sync_mod_dirs_with_effective_state(
    root: &std::path::Path,
    disabled_keys: &HashSet<String>,
    forced_disabled_keys: &HashSet<String>,
    forced_enabled_keys: &HashSet<String>,
) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }

    let replay_enabled = forced_enabled_keys.contains("asta::replay")
        || (!forced_disabled_keys.contains("asta::replay")
            && replay_enabled_in_roots(&[root], disabled_keys));

    let rd = std::fs::read_dir(root).map_err(|e| e.to_string())?;
    for e in rd {
        let e = e.map_err(|e| e.to_string())?;
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let folder = e.file_name().to_string_lossy().to_string();
        let Some((dev, name)) = folder.split_once('-') else {
            continue;
        };
        let key = normalize_mod_key(dev, name);
        let enabled = if replay_enabled && key == "fumiko::cullfactory" {
            false
        } else if forced_enabled_keys.contains(&key) {
            true
        } else if forced_disabled_keys.contains(&key) {
            false
        } else {
            !disabled_keys.contains(&key)
        };
        set_mod_files_old_suffix(&path, enabled)?;
    }

    Ok(())
}

fn apply_effective_mod_states_for_version(
    app: &tauri::AppHandle,
    version: u32,
    forced_disabled_mods: &[(String, String)],
    forced_enabled_mods: &[(String, String)],
) -> Result<(), String> {
    let mut list = read_disablemod(app)?;
    let forced_disabled_keys = mod_keys_from_pairs(forced_disabled_mods);
    let mut forced_enabled_keys = mod_keys_from_pairs(forced_enabled_mods);

    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    let roots = [plugins.as_path(), patchers.as_path()];
    if forced_enabled_keys.contains("asta::replay")
        || (!forced_disabled_keys.contains("asta::replay")
            && replay_enabled_in_roots(&roots, &disabled_mod_keys(&list.mods)))
    {
        if disable_cullfactory_for_replay(&mut list, &roots)? {
            write_disablemod(app, &list)?;
        }
        // Replay and CullFactory cannot be loaded together, even in event presets.
        forced_enabled_keys.remove("fumiko::cullfactory");
    }
    let disabled_keys = disabled_mod_keys(&list.mods);
    sync_mod_dirs_with_effective_state(
        &plugins,
        &disabled_keys,
        &forced_disabled_keys,
        &forced_enabled_keys,
    )?;
    sync_mod_dirs_with_effective_state(
        &patchers,
        &disabled_keys,
        &forced_disabled_keys,
        &forced_enabled_keys,
    )?;
    sync_fontpatcher_with_assets_for_version(app, version, forced_disabled_keys.contains("lekakid::fontpatcher"), forced_enabled_keys.contains("lekakid::fontpatcher"))?;
    Ok(())
}

fn wait_for_mod_file_renames_to_settle() {
    // Renames are synchronous, but a short pause helps avoid launch races on some systems
    // where the game starts while plugin DLL name changes are still propagating.
    std::thread::sleep(std::time::Duration::from_millis(350));
}

fn emit_basic_mod_files_progress(
    app: &tauri::AppHandle,
    version: u32,
    working: bool,
    detail: &str,
) {
    let (step_progress, overall_percent, extracted_files) = if working {
        (0.0, 0.0, 0)
    } else {
        (1.0, 100.0, 1)
    };

    progress::emit_progress(
        app,
        TaskProgressPayload {
            version,
            steps_total: 1,
            step: 1,
            step_name: "Mod Files".to_string(),
            step_progress,
            overall_percent,
            detail: Some(detail.to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: Some(extracted_files),
            total_files: Some(1),
        },
    );
}

fn describe_mode_file_changes(practice: bool, tags: &[String]) -> String {
    let mut parts: Vec<String> = vec![];
    if practice {
        parts.push("practice mods".to_string());
        parts.push("VLog".to_string());
    } else {
        parts.push("run-mode mods".to_string());
        parts.push("VLog".to_string());
    }
    if !tags.is_empty() {
        parts.push(format!("preset mods ({})", tags.join(", ")));
    }
    format!("Applying mod file changes for {}...", parts.join(", "))
}

// (intentionally no "is_disabled"/"is_mod_enabled" helpers; frontend uses disablemod list as source of truth)

fn apply_disabled_mods_for_version(app: &tauri::AppHandle, version: u32) -> Result<(), String> {
    apply_effective_mod_states_for_version(app, version, &[], &[])
}

fn hqol_mod_dir(plugins_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    mod_dir_for(plugins_dir, "HQHQTeam", "HQoL")
        .or_else(|| mod_dir_for(plugins_dir, "HQHQTeam", "HQOL"))
}

fn sync_hqol_with_disablemod_for_version(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(), String> {
    let list = read_disablemod(app)?;
    let id1 = normalize_mod_id("HQHQTeam", "HQoL");
    let id2 = normalize_mod_id("HQHQTeam", "HQOL");
    let disabled = list.mods.iter().any(|m| m == &id1 || m == &id2);

    let plugins = plugins_dir(app, version)?;
    if let Some(dir) = hqol_mod_dir(&plugins) {
        let _ = set_mod_files_old_suffix(&dir, !disabled);
    }
    Ok(())
}

fn sync_named_mod_with_disablemod_for_version(
    app: &tauri::AppHandle,
    version: u32,
    dev: &str,
    name: &str,
) -> Result<(), String> {
    let disabled = read_disablemod(app)?
        .mods
        .contains(&normalize_mod_id(dev, name));

    let plugins = plugins_dir(app, version)?;
    if let Some(dir) = mod_dir_for(&plugins, dev, name) {
        let _ = set_mod_files_old_suffix(&dir, !disabled);
    }

    let patchers = patchers_dir(app, version)?;
    if let Some(dir) = mod_dir_for(&patchers, dev, name) {
        let _ = set_mod_files_old_suffix(&dir, !disabled);
    }

    Ok(())
}

fn sync_vlog_with_disablemod_for_version(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(), String> {
    sync_named_mod_with_disablemod_for_version(app, version, "HQHQTeam", "VLog")
}

async fn mod_switch_alternatives(
    version: u32,
    dev: &str,
    name: &str,
) -> Result<Vec<(String, String)>, String> {
    let client = reqwest::Client::new();
    let (_manifest_version, cfg, _chains, _manifests, _preset_constraints) =
        ModsConfig::fetch_manifest(&client).await?;
    let source_key = normalize_mod_key(dev, name);
    let Some(group) = cfg
        .mods
        .iter()
        .find(|spec| normalize_mod_key(&spec.dev, &spec.name) == source_key)
        .and_then(|spec| spec.switch_group.as_deref())
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .map(str::to_string)
    else {
        return Ok(vec![]);
    };

    Ok(cfg
        .mods
        .into_iter()
        .filter(|spec| normalize_mod_key(&spec.dev, &spec.name) != source_key)
        .filter(|spec| spec.is_install_compatible(version))
        .filter(|spec| {
            spec.switch_group
                .as_deref()
                .is_some_and(|candidate| candidate.trim().eq_ignore_ascii_case(&group))
        })
        .map(|spec| (spec.dev, spec.name))
        .collect())
}

fn exclude_disabled_mod_switches_from_updates(
    app: &tauri::AppHandle,
    mut cfg: ModsConfig,
) -> Result<ModsConfig, String> {
    let disabled_keys = disabled_mod_keys(&read_disablemod(app)?.mods);
    cfg.mods.retain(|spec| {
        spec.switch_group
            .as_deref()
            .is_none_or(|group| group.trim().is_empty())
            || !disabled_keys.contains(&normalize_mod_key(&spec.dev, &spec.name))
    });
    Ok(cfg)
}

pub(crate) fn select_mod_switches_for_install(
    app: &tauri::AppHandle,
    mut cfg: ModsConfig,
) -> Result<ModsConfig, String> {
    let mut disabled = read_disablemod(app)?;
    let disabled_keys = disabled_mod_keys(&disabled.mods);
    let mut groups: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();

    for spec in &cfg.mods {
        let Some(group) = spec
            .switch_group
            .as_deref()
            .map(str::trim)
            .filter(|group| !group.is_empty())
        else {
            continue;
        };
        groups
            .entry(group.to_lowercase())
            .or_default()
            .push((spec.dev.clone(), spec.name.clone()));
    }

    let mut selected_keys = HashSet::new();
    let mut changed = false;
    for members in groups.values() {
        let selected = members
            .iter()
            .find(|(dev, name)| !disabled_keys.contains(&normalize_mod_key(dev, name)));
        let Some((selected_dev, selected_name)) = selected else {
            // The user explicitly turned the whole group off.
            continue;
        };
        selected_keys.insert(normalize_mod_key(selected_dev, selected_name));
        for (dev, name) in members {
            if dev.eq_ignore_ascii_case(selected_dev) && name.eq_ignore_ascii_case(selected_name) {
                continue;
            }
            changed |= add_disabled_mod(&mut disabled, dev, name);
        }
    }

    if changed {
        write_disablemod(app, &disabled)?;
    }

    cfg.mods.retain(|spec| {
        spec.switch_group
            .as_deref()
            .map(str::trim)
            .filter(|group| !group.is_empty())
            .is_none()
            || selected_keys.contains(&normalize_mod_key(&spec.dev, &spec.name))
    });
    Ok(cfg)
}

fn reconcile_mod_switch_groups(disabled: &mut DisableModFile, cfg: &ModsConfig) -> bool {
    let mut groups: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
    for spec in &cfg.mods {
        if !spec.enabled {
            continue;
        }
        let Some(group) = spec
            .switch_group
            .as_deref()
            .map(str::trim)
            .filter(|group| !group.is_empty())
        else {
            continue;
        };
        groups
            .entry(group.to_lowercase())
            .or_default()
            .push((&spec.dev, &spec.name));
    }

    let mut disabled_keys = disabled_mod_keys(&disabled.mods);
    let mut changed = false;
    for members in groups.values().filter(|members| members.len() > 1) {
        let enabled_members = members
            .iter()
            .filter(|(dev, name)| !disabled_keys.contains(&normalize_mod_key(dev, name)))
            .copied()
            .collect::<Vec<_>>();
        if enabled_members.len() <= 1 {
            continue;
        }

        // Manifest order defines the default when the group has never been configured.
        let selected_key = normalize_mod_key(enabled_members[0].0, enabled_members[0].1);
        for (dev, name) in members {
            let key = normalize_mod_key(dev, name);
            if key == selected_key || disabled_keys.contains(&key) {
                continue;
            }
            if add_disabled_mod(disabled, dev, name) {
                disabled_keys.insert(key);
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod mod_switch_group_tests {
    use super::*;

    fn switch_config() -> ModsConfig {
        serde_json::from_value(serde_json::json!({
            "mods": [
                { "dev": "Pooble", "name": "LCBetterSaves", "switch_group": "save-ui" },
                { "dev": "timewaste", "name": "OverworkedUI", "switch_group": "save-ui" },
                { "dev": "HQHQTeam", "name": "HQoL", "switch_group": "scrap-selling" },
                { "dev": "Zehs", "name": "SellMyScrap", "switch_group": "scrap-selling" }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn unconfigured_switch_groups_keep_manifest_first_and_disable_the_rest() {
        let mut disabled = DisableModFile {
            version: DISABLEMOD_FILE_VERSION,
            mods: vec![],
        };

        assert!(reconcile_mod_switch_groups(&mut disabled, &switch_config()));
        let keys = disabled_mod_keys(&disabled.mods);
        assert!(!keys.contains(&normalize_mod_key("Pooble", "LCBetterSaves")));
        assert!(keys.contains(&normalize_mod_key("timewaste", "OverworkedUI")));
        assert!(!keys.contains(&normalize_mod_key("HQHQTeam", "HQoL")));
        assert!(keys.contains(&normalize_mod_key("Zehs", "SellMyScrap")));
    }

    #[test]
    fn configured_non_default_switch_choice_is_preserved() {
        let mut disabled = DisableModFile {
            version: DISABLEMOD_FILE_VERSION,
            mods: vec![normalize_mod_id("Pooble", "LCBetterSaves")],
        };

        assert!(reconcile_mod_switch_groups(&mut disabled, &switch_config()));
        let keys = disabled_mod_keys(&disabled.mods);
        assert!(keys.contains(&normalize_mod_key("Pooble", "LCBetterSaves")));
        assert!(!keys.contains(&normalize_mod_key("timewaste", "OverworkedUI")));
        assert!(!keys.contains(&normalize_mod_key("HQHQTeam", "HQoL")));
        assert!(keys.contains(&normalize_mod_key("Zehs", "SellMyScrap")));
    }
}

fn event_vlog_mod_entry() -> mod_config::ModEntry {
    mod_config::ModEntry {
        dev: "asta".to_string(),
        name: "EVlog".to_string(),
        tags: vec![],
        enabled: true,
        switch_group: None,
        low_cap: None,
        high_cap: None,
        tag_constraints: BTreeMap::new(),
        version_config: BTreeMap::new(),
    }
}

fn event_vlog_mod_id() -> (String, String) {
    ("asta".to_string(), "EVlog".to_string())
}

fn base_vlog_mod_id() -> (String, String) {
    ("HQHQTeam".to_string(), "VLog".to_string())
}

fn with_default_event_mods(mut event_mods: Vec<mod_config::ModEntry>) -> Vec<mod_config::ModEntry> {
    let base_vlog_key = normalize_mod_key("HQHQTeam", "VLog");
    event_mods.retain(|m| normalize_mod_key(&m.dev, &m.name) != base_vlog_key);

    let event_vlog = event_vlog_mod_entry();
    let event_vlog_key = normalize_mod_key(&event_vlog.dev, &event_vlog.name);
    if !event_mods
        .iter()
        .any(|m| normalize_mod_key(&m.dev, &m.name) == event_vlog_key)
    {
        event_mods.push(event_vlog);
    }
    event_mods
}

fn ensure_event_vlog_cfg(
    app: &tauri::AppHandle,
    version: u32,
    event_id: &str,
) -> Result<(), String> {
    let cfg_dir = version_config_dir(app, version)?;
    std::fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;
    let cfg_path = cfg_dir.join("asta.evlog.cfg");
    let event_id = event_id.trim();
    let content = format!(
        "[HQ Launcher]\n\n#*# hq-launcher events.json에서 mods[].id를 허용 목록에 추가할 이벤트 id입니다.\n# *Setting type: String*\n# *Default value:* \nEventId = {event_id}\n"
    );
    std::fs::write(&cfg_path, content).map_err(|e| e.to_string())
}

/// Practice mods from the manifest's `practice_mods` list.
async fn practice_mod_list(
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Vec<mod_config::ModEntry>, String> {
    let client = reqwest::Client::new();
    ModsConfig::fetch_practice_mods(&client, cancel).await
}

/// Mode-only mods (practice from the manifest + hardcoded LCF) that are forced off outside
/// their own run. The LCF run force-enables its own mods, and forced-enabled wins.
async fn practice_mode_mod_ids(
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    Ok(practice_mod_list(cancel)
        .await?
        .into_iter()
        .chain(variable::get_lcf_mod_list())
        .map(|m| (m.dev, m.name))
        .collect())
}

/// Installs any missing LCF-run mods for `version` and returns the ids to force-enable.
async fn prepare_lcf_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    let game_root = version_dir(app, version)?;
    if !game_root.exists() {
        return Err(format!(
            "version folder not found: {}",
            game_root.to_string_lossy()
        ));
    }

    let lcf_mods: Vec<mod_config::ModEntry> = variable::get_lcf_mod_list()
        .into_iter()
        .filter(|m| m.is_compatible(version))
        .collect();
    let lcf_ids: Vec<(String, String)> = lcf_mods
        .iter()
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect();

    let missing = filter_missing_mods_for_version(app, version, &lcf_mods)?;
    if missing.is_empty() {
        return Ok(lcf_ids);
    }

    const STEPS_TOTAL: u32 = 1;
    let total = missing.len() as u64;
    progress::emit_progress(
        app,
        TaskProgressPayload {
            version,
            steps_total: STEPS_TOTAL,
            step: 1,
            step_name: "LCF Mods".to_string(),
            step_progress: 0.0,
            overall_percent: 0.0,
            detail: Some("Installing LCF mods...".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: Some(0),
            total_files: Some(total),
        },
    );

    let cfg = ModsConfig { mods: missing };
    let install_res = mods::install_mods_with_progress(
        app,
        &game_root,
        version,
        &cfg,
        &[],
        cancel,
        |done, total, progress_info| {
            let step_progress = if total == 0 {
                1.0
            } else {
                (done as f64 / total as f64).clamp(0.0, 1.0)
            };
            progress::emit_progress(
                app,
                TaskProgressPayload {
                    version,
                    steps_total: STEPS_TOTAL,
                    step: 1,
                    step_name: "LCF Mods".to_string(),
                    step_progress,
                    overall_percent: overall_from_step(1, step_progress, STEPS_TOTAL),
                    detail: progress_info.detail,
                    downloaded_bytes: progress_info.downloaded_bytes,
                    total_bytes: progress_info.total_bytes,
                    extracted_files: progress_info.extracted_files.or(Some(done)),
                    total_files: progress_info.total_files.or(Some(total)),
                },
            );
        },
    )
    .await;

    if let Err(e) = &install_res {
        progress::emit_error(
            app,
            TaskErrorPayload {
                version,
                run_mode: None,
                message: e.clone(),
            },
        );
        return Err(e.clone());
    }

    Ok(lcf_ids)
}

async fn practice_mode_forced_disabled_ids(
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    let mut mods = practice_mode_mod_ids(cancel).await?;
    mods.push(base_vlog_mod_id());
    mods.push(event_vlog_mod_id());
    Ok(mods)
}

fn practice_mode_forced_enabled_ids() -> Vec<(String, String)> {
    vec![]
}

fn sync_practice_locked_mods_for_version(
    version_plugins_dir: &std::path::Path,
) -> Result<(), String> {
    for (dev, name) in [base_vlog_mod_id(), event_vlog_mod_id()] {
        if let Some(dir) = mod_dir_for(version_plugins_dir, &dev, &name) {
            let _ = set_mod_files_old_suffix(&dir, false);
        }
    }
    Ok(())
}

fn filter_missing_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    mods: &[mod_config::ModEntry],
) -> Result<Vec<mod_config::ModEntry>, String> {
    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;

    Ok(mods
        .iter()
        .filter(|m| {
            mod_dir_for(&plugins, &m.dev, &m.name).is_none()
                && mod_dir_for(&patchers, &m.dev, &m.name).is_none()
        })
        .cloned()
        .collect())
}

async fn ensure_practice_mods_disabled_for_version(
    app: &tauri::AppHandle,
    version: u32,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<(), String> {
    let practice = practice_mod_list(cancel).await?;
    // Apply non-practice runtime state for this version immediately, without
    // overwriting the user's persisted practice toggle preferences.
    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    for m in practice {
        if let Some(dir) = mod_dir_for(&plugins, &m.dev, &m.name) {
            let _ = set_mod_files_old_suffix(&dir, false);
        }
        if let Some(dir) = mod_dir_for(&patchers, &m.dev, &m.name) {
            let _ = set_mod_files_old_suffix(&dir, false);
        }
    }

    Ok(())
}

async fn prepare_practice_mods_for_version(
    app: &tauri::AppHandle,
    version: u32,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<Vec<(String, String)>, String> {
    let game_root = version_dir(app, version)?;
    if !game_root.exists() {
        return Err(format!(
            "version folder not found: {}",
            game_root.to_string_lossy()
        ));
    }

    let practice_all = practice_mod_list(cancel.as_ref()).await?;
    let disabled_list = read_disablemod(app)?;
    let practice_enabled: Vec<mod_config::ModEntry> = practice_all
        .iter()
        .cloned()
        .filter(|m| {
            m.is_compatible(version)
                && (is_ui_hidden_mod(m)
                    || !disabled_list
                        .mods
                        .contains(&normalize_mod_id(&m.dev, &m.name)))
        })
        .collect();
    let practice_ids: Vec<(String, String)> = practice_enabled
        .iter()
        .map(|m| (m.dev.clone(), m.name.clone()))
        .collect();

    let missing_practice_mods = filter_missing_mods_for_version(app, version, &practice_enabled)?;
    if !missing_practice_mods.is_empty() {
        const STEPS_TOTAL: u32 = 1;
        progress::emit_progress(
            app,
            TaskProgressPayload {
                version,
                steps_total: STEPS_TOTAL,
                step: 1,
                step_name: "Practice Mods".to_string(),
                step_progress: 0.0,
                overall_percent: 0.0,
                detail: Some("Installing missing practice mods...".to_string()),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(0),
                total_files: Some(missing_practice_mods.len() as u64),
            },
        );

        let cfg = ModsConfig {
            mods: missing_practice_mods,
        };

        let install_res: Result<(), String> = mods::install_mods_with_progress(
            app,
            &game_root,
            version,
            &cfg,
            &[],
            cancel,
            |done, total, progress_info| {
                let step_progress = if total == 0 {
                    1.0
                } else {
                    (done as f64 / total as f64).clamp(0.0, 1.0)
                };
                progress::emit_progress(
                    app,
                    TaskProgressPayload {
                        version,
                        steps_total: STEPS_TOTAL,
                        step: 1,
                        step_name: "Practice Mods".to_string(),
                        step_progress,
                        overall_percent: overall_from_step(1, step_progress, STEPS_TOTAL),
                        detail: progress_info.detail,
                        downloaded_bytes: progress_info.downloaded_bytes,
                        total_bytes: progress_info.total_bytes,
                        extracted_files: progress_info.extracted_files.or(Some(done)),
                        total_files: progress_info.total_files.or(Some(total)),
                    },
                );
            },
        )
        .await;

        if let Err(e) = &install_res {
            progress::emit_error(
                app,
                TaskErrorPayload {
                    version,
                    run_mode: None,
                    message: e.clone(),
                },
            );
            return Err(e.clone());
        }
    }

    let plugins = plugins_dir(app, version)?;
    let patchers = patchers_dir(app, version)?;
    let mut rename_ops: Vec<(std::path::PathBuf, bool, String)> = vec![];
    for m in &practice_all {
        if let Some(dir) = mod_dir_for(&plugins, &m.dev, &m.name) {
            rename_ops.push((dir, false, format!("{}-{}", m.dev, m.name)));
        }
        if let Some(dir) = mod_dir_for(&patchers, &m.dev, &m.name) {
            rename_ops.push((dir, false, format!("{}-{}", m.dev, m.name)));
        }
    }
    for m in &practice_enabled {
        if let Some(dir) = mod_dir_for(&plugins, &m.dev, &m.name) {
            rename_ops.push((dir, true, format!("{}-{}", m.dev, m.name)));
        }
        if let Some(dir) = mod_dir_for(&patchers, &m.dev, &m.name) {
            rename_ops.push((dir, true, format!("{}-{}", m.dev, m.name)));
        }
    }
    for (dev, name) in [("HQHQTeam", "VLog")] {
        if let Some(dir) = mod_dir_for(&plugins, dev, name) {
            rename_ops.push((dir, false, format!("{dev}-{name}")));
        }
    }
    for (dir, enabled, _label) in rename_ops {
        let _ = set_mod_files_old_suffix(&dir, enabled);
    }

    Ok(practice_ids)
}

#[derive(Default)]
struct GameState {
    active: Mutex<Vec<ActiveGame>>,
    next_id: AtomicU64,
    launch_lock: Mutex<()>,
}

struct ActiveGame {
    id: u64,
    child: std::process::Child,
    version: u32,
    lcstats_enabled: bool,
    mode_label: String,
    launch_options: Vec<String>,
    launch_command_template: Option<String>,
    // Vanilla Run hides both proxy DLLs (BepInEx winhttp.dll and the HQ overlay
    // version.dll) so neither loads in the unmodded game. Both restore on drop.
    _vanilla_proxy_dll_guards: Option<Vec<VanillaProxyDllGuard>>,
    // Legacy/Off launches hide only the native HQ overlay proxy. Keep the
    // guard alive until the game exits so version.dll cannot be loaded by a
    // child process started later in the same run.
    _non_native_overlay_proxy_guard: Option<VanillaProxyDllGuard>,
}

#[derive(Default)]
struct DownloadState {
    active: Mutex<Option<ActiveDownload>>,
}

struct ActiveDownload {
    version: u32,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct PrepareState {
    next_id: std::sync::atomic::AtomicU64,
    active: Mutex<Option<ActivePrepare>>,
}

fn wait_for_prepare_to_finish(
    state: &PrepareState,
    version: u32,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    loop {
        let is_active_for_version = {
            let guard = state
                .active
                .lock()
                .map_err(|_| "prepare state lock poisoned".to_string())?;
            guard.as_ref().is_some_and(|a| a.version == version)
        };

        if !is_active_for_version {
            return Ok(());
        }

        if start.elapsed() >= timeout {
            return Err(
                "mod file changes are still in progress; please wait a moment and try again"
                    .to_string(),
            );
        }

        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

struct ActivePrepare {
    id: u64,
    version: u32,
    cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
struct GameStatus {
    running: bool,
    pid: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
struct RunningGameDto {
    id: u64,
    order: usize,
    pid: Option<u32>,
    version: u32,
    mode_label: String,
    launch_options: Vec<String>,
    launch_command_template: Option<String>,
}

#[tauri::command]
async fn download(
    app: tauri::AppHandle,
    version: u32,
    state: State<'_, DownloadState>,
) -> Result<bool, String> {
    // Only allow one active download at a time (simplifies cancel + UI state).
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "download state lock poisoned".to_string())?;
        if let Some(active) = guard.as_ref() {
            if !active.cancel.load(Ordering::Relaxed) {
                return Err(format!(
                    "download already in progress (v{}). Please cancel it first.",
                    active.version
                ));
            }
        }
        *guard = Some(ActiveDownload {
            version,
            cancel: cancel.clone(),
        });
    }

    let res = installer::download_and_setup(app.clone(), version, cancel.clone()).await;

    // Clear active download state (best-effort).
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "download state lock poisoned".to_string())?;
        if guard.as_ref().is_some_and(|a| a.version == version) {
            *guard = None;
        }
    }
    res
}

#[tauri::command]
fn cancel_download(
    app: tauri::AppHandle,
    version: u32,
    state: State<'_, DownloadState>,
) -> Result<bool, String> {
    let mut did_signal = false;
    {
        let guard = state
            .active
            .lock()
            .map_err(|_| "download state lock poisoned".to_string())?;
        if let Some(active) = guard.as_ref() {
            if active.version == version {
                active.cancel.store(true, Ordering::Relaxed);
                did_signal = true;
            }
        }
    }

    // Best-effort cleanup: delete the partial version folder.
    // If files are still in use, the installer will retry cleanup on exit.
    if did_signal {
        if let Ok(dir) = version_dir(&app, version) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    Ok(did_signal)
}

#[tauri::command]
async fn sync_latest_install_from_manifest(
    app: tauri::AppHandle,
    version: Option<u32>,
) -> Result<bool, String> {
    if let Some(version) = version {
        let game_root = version_dir(&app, version)?;
        installer::sync_install_from_manifest_for_version(&app, version, game_root).await?;
    } else {
        installer::sync_latest_install_from_manifest(app).await?;
    }
    Ok(true)
}

#[tauri::command]
async fn check_latest_install_manifest_update(
    app: tauri::AppHandle,
    version: Option<u32>,
) -> Result<installer::ManifestUpdateCheck, String> {
    if let Some(version) = version {
        installer::check_manifest_update_for_version(&app, version).await
    } else {
        installer::check_latest_install_manifest_update(&app).await
    }
}

#[tauri::command]
async fn open_version_folder(app: tauri::AppHandle) -> Result<bool, String> {
    let dir = storage::versions_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create versions dir: {e}"))?;
    open_folder_path(&dir)?;
    Ok(true)
}

#[tauri::command]
fn get_game_storage_settings(
    app: tauri::AppHandle,
) -> Result<storage::GameStorageSettings, String> {
    storage::game_storage_settings(&app)
}

#[tauri::command]
fn get_selected_run_mode(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let selected = storage::selected_run_mode(&app)?;
    if selected.as_deref() == Some("diomedes") {
        return storage::set_selected_run_mode(&app, "hq".into()).map(Some);
    }
    Ok(selected)
}

#[tauri::command]
fn set_selected_run_mode(app: tauri::AppHandle, run_mode: String) -> Result<String, String> {
    let normalized = run_mode.trim().to_lowercase();
    if !matches!(
        normalized.as_str(),
        "hq" | "smhq"
            | "c_moons"
            | "c_moons_smhq"
            | "c_moons_eclipsed"
            | "c_moons_practice"
            | "practice"
            | "eclipsed_hq"
            | "brutal"
            | "brutal_smhq"
            | "brutal_eclipsed"
            | "brutal_practice"
            | "wesley"
            | "wesley_smhq"
            | "wesley_eclipsed"
            | "wesley_practice"
            | "lcf"
    ) {
        return Err(format!("invalid run mode: {run_mode}"));
    }
    storage::set_selected_run_mode(&app, normalized)
}

#[tauri::command]
fn get_selected_version(app: tauri::AppHandle) -> Result<Option<u32>, String> {
    storage::selected_version(&app)
}

#[tauri::command]
fn set_selected_version(app: tauri::AppHandle, version: u32) -> Result<u32, String> {
    if version == 0 {
        return Err("invalid selected version: 0".to_string());
    }
    storage::set_selected_version(&app, version)
}

#[tauri::command]
fn get_events_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    storage::events_enabled(&app)
}

#[tauri::command]
fn set_events_enabled(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    storage::set_events_enabled(&app, enabled)
}

fn same_storage_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        return a == b;
    }
    a == b
}

fn ensure_storage_can_move(
    app: &tauri::AppHandle,
    game_state: &State<'_, GameState>,
    download_state: &State<'_, DownloadState>,
    prepare_state: &State<'_, PrepareState>,
) -> Result<(), String> {
    {
        let mut guard = game_state
            .active
            .lock()
            .map_err(|_| "game state lock poisoned".to_string())?;
        for active in guard.iter_mut() {
            if active
                .child
                .try_wait()
                .map_err(|e| e.to_string())?
                .is_none()
                || compatibility_game_pid(app, active.version).is_some()
            {
                return Err("Cannot change game storage while the game is running.".to_string());
            }
        }
        guard.clear();
    }

    {
        let guard = download_state
            .active
            .lock()
            .map_err(|_| "download state lock poisoned".to_string())?;
        if guard
            .as_ref()
            .is_some_and(|active| !active.cancel.load(Ordering::Relaxed))
        {
            return Err("Cannot change game storage while a download is running.".to_string());
        }
    }

    {
        let guard = prepare_state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if guard
            .as_ref()
            .is_some_and(|active| !active.cancel.load(Ordering::Relaxed))
        {
            return Err("Cannot change game storage while a preset is being prepared.".to_string());
        }
    }

    Ok(())
}

#[tauri::command]
fn pick_game_storage_dir(initial_path: Option<String>) -> Result<Option<String>, String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(path) = initial_path
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        let candidate = std::path::PathBuf::from(&path);
        if candidate.exists() {
            dialog = dialog.set_directory(candidate);
        }
    }

    Ok(dialog
        .pick_folder()
        .map(|path| path.to_string_lossy().to_string()))
}

#[tauri::command]
fn set_game_storage_dir(
    app: tauri::AppHandle,
    custom_dir: Option<String>,
    game_state: State<'_, GameState>,
    download_state: State<'_, DownloadState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<storage::GameStorageSettings, String> {
    ensure_storage_can_move(&app, &game_state, &download_state, &prepare_state)?;

    let normalized_custom = custom_dir
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from);
    let linked_versions: Vec<u32> = list_installed_versions(app.clone())?
        .into_iter()
        .filter(|version| {
            installer::get_config_link_state_for_version(&app, *version)
                .map(|state| state.is_linked)
                .unwrap_or(false)
        })
        .collect();
    let old_versions_dir = storage::versions_dir(&app)?;
    let new_versions_dir = storage::versions_dir_for_custom(&app, normalized_custom.clone())?;

    if !same_storage_path(&old_versions_dir, &new_versions_dir) {
        storage::move_versions_dir(
            &old_versions_dir,
            &new_versions_dir,
            |done, total, detail| {
                let total = total.max(1);
                let step_progress = (done as f64 / total as f64).clamp(0.0, 1.0);
                progress::emit_progress(
                    &app,
                    TaskProgressPayload {
                        version: 0,
                        steps_total: 1,
                        step: 1,
                        step_name: "Move Storage".to_string(),
                        step_progress,
                        overall_percent: step_progress * 100.0,
                        detail,
                        downloaded_bytes: None,
                        total_bytes: None,
                        extracted_files: Some(done),
                        total_files: Some(total),
                    },
                );
            },
        )?;
    } else {
        std::fs::create_dir_all(&new_versions_dir).map_err(|e| e.to_string())?;
        progress::emit_progress(
            &app,
            TaskProgressPayload {
                version: 0,
                steps_total: 1,
                step: 1,
                step_name: "Move Storage".to_string(),
                step_progress: 1.0,
                overall_percent: 100.0,
                detail: Some("Storage folder is ready".to_string()),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(1),
                total_files: Some(1),
            },
        );
    }

    let settings = storage::set_game_storage_dir(&app, normalized_custom)?;
    for version in linked_versions {
        installer::link_config_for_version(&app, version)?;
    }
    let _ = app.emit("game-storage://changed", &settings);
    Ok(settings)
}

#[tauri::command]
async fn open_custom_layout_docs() -> Result<bool, String> {
    opener::open("https://github.com/P-Asta/hq-launcher/blob/main/docs/CUSTOM_LAYOUT.md")
        .map_err(|e| format!("failed to open Custom Layout docs: {e}"))?;
    Ok(true)
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<bool, String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("only http(s) URLs can be opened".to_string());
    }
    opener::open(trimmed).map_err(|e| format!("failed to open URL: {e}"))?;
    Ok(true)
}

fn open_folder_path(path: &Path) -> Result<(), String> {
    open_path_with_fallbacks(path, true)
}

fn open_file_path(path: &Path) -> Result<(), String> {
    open_path_with_fallbacks(path, false)
}

#[cfg(target_os = "linux")]
fn host_open_command(program: &str) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    for key in [
        "APPDIR",
        "APPIMAGE",
        "ARGV0",
        "GIO_MODULE_DIR",
        "GTK_PATH",
        "LD_PRELOAD",
        "PYTHONHOME",
        "PYTHONPATH",
        "PYTHONPLATLIBDIR",
        "PYTHONSAFEPATH",
        "QT_PLUGIN_PATH",
        "QT_QPA_PLATFORM_PLUGIN_PATH",
    ] {
        command.env_remove(key);
    }
    if let Some(original_ld_library_path) = std::env::var_os("APPIMAGE_ORIGINAL_LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", original_ld_library_path);
    } else {
        command.env_remove("LD_LIBRARY_PATH");
    }
    command
}

#[cfg(target_os = "linux")]
fn command_status_ok(program: &str, args: &[&std::ffi::OsStr]) -> bool {
    let mut command = host_open_command(program);
    for arg in args {
        command.arg(arg);
    }
    command.status().is_ok_and(|status| status.success())
}

#[cfg(target_os = "linux")]
fn spawn_open_command(program: &str, path: &Path) -> bool {
    host_open_command(program).arg(path).spawn().is_ok()
}

#[cfg(target_os = "linux")]
fn spawn_url_command(program: &str, url: &str) -> bool {
    host_open_command(program).arg(url).spawn().is_ok()
}

#[cfg(target_os = "linux")]
fn url_command_status_ok(program: &str, args: &[&std::ffi::OsStr]) -> bool {
    let mut command = host_open_command(program);
    command.args(args);
    match command.status() {
        Ok(status) if status.success() => {
            log::info!("Opened browser URL with {program}");
            true
        }
        Ok(status) => {
            log::warn!("Browser opener {program} exited with {status}");
            false
        }
        Err(error) => {
            log::warn!("Browser opener {program} could not start: {error}");
            false
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn open_url_with_fallbacks(url: &str) -> Result<(), String> {
    let url_arg = std::ffi::OsStr::new(url);
    if url_command_status_ok("xdg-open", &[url_arg])
        || url_command_status_ok("gio", &[std::ffi::OsStr::new("open"), url_arg])
        || url_command_status_ok("kioclient6", &[std::ffi::OsStr::new("exec"), url_arg])
        || url_command_status_ok("kioclient5", &[std::ffi::OsStr::new("exec"), url_arg])
    {
        return Ok(());
    }

    if let Some(browser) = std::env::var_os("BROWSER").and_then(|value| {
        value
            .to_string_lossy()
            .split(':')
            .find_map(|command| shlex::split(command).and_then(|parts| parts.into_iter().next()))
    }) {
        if spawn_url_command(&browser, url) {
            log::info!("Opened browser URL with BROWSER={browser}");
            return Ok(());
        }
        log::warn!("Browser from BROWSER could not start: {browser}");
    }

    for browser in [
        "firefox",
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "brave",
        "brave-browser",
        "vivaldi",
        "vivaldi-stable",
    ] {
        if spawn_url_command(browser, url) {
            log::info!("Opened browser URL with {browser}");
            return Ok(());
        }
    }

    Err("no working system browser opener was found".to_string())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn open_url_with_fallbacks(url: &str) -> Result<(), String> {
    opener::open(url).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn open_path_with_fallbacks(path: &Path, is_folder: bool) -> Result<(), String> {
    if command_status_ok("xdg-open", &[path.as_os_str()])
        || command_status_ok("gio", &[std::ffi::OsStr::new("open"), path.as_os_str()])
        || (is_folder
            && (command_status_ok(
                "kioclient6",
                &[std::ffi::OsStr::new("exec"), path.as_os_str()],
            ) || command_status_ok(
                "kioclient5",
                &[std::ffi::OsStr::new("exec"), path.as_os_str()],
            )))
    {
        return Ok(());
    }

    if !is_folder {
        if let Some(editor) = std::env::var_os("VISUAL")
            .or_else(|| std::env::var_os("EDITOR"))
            .and_then(|value| {
                let value = value.to_string_lossy();
                shlex::split(&value).and_then(|parts| parts.into_iter().next())
            })
        {
            if host_open_command(&editor).arg(path).spawn().is_ok() {
                return Ok(());
            }
        }

        for program in [
            "kate", "kwrite", "gedit", "mousepad", "xed", "code", "codium",
        ] {
            if spawn_open_command(program, path) {
                return Ok(());
            }
        }

        if let Some(parent) = path.parent() {
            if open_folder_path(parent).is_ok() {
                return Ok(());
            }
        }
    }

    if is_folder {
        for program in [
            "dolphin",
            "nautilus",
            "thunar",
            "nemo",
            "pcmanfm",
            "pcmanfm-qt",
            "caja",
        ] {
            if spawn_open_command(program, path) {
                return Ok(());
            }
        }
    }

    opener::open(path).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
fn open_path_with_fallbacks(path: &Path, _is_folder: bool) -> Result<(), String> {
    opener::open(path).map_err(|e| e.to_string())
}

fn collect_delete_targets(
    path: &std::path::Path,
    out: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    let rd = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    for entry in rd {
        let entry = entry.map_err(|e| e.to_string())?;
        let child = entry.path();
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        if ty.is_dir() && !ty.is_symlink() {
            collect_delete_targets(&child, out)?;
            out.push(child);
        } else {
            out.push(child);
        }
    }
    Ok(())
}

fn remove_delete_target(path: &std::path::Path) -> Result<(), String> {
    let ty = std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .file_type();

    if ty.is_dir() && !ty.is_symlink() {
        std::fs::remove_dir(path).map_err(|e| e.to_string())?;
        return Ok(());
    }

    if let Err(file_err) = std::fs::remove_file(path) {
        std::fs::remove_dir(path).map_err(|dir_err| format!("{file_err}; {dir_err}"))?;
    }
    Ok(())
}

#[tauri::command]
fn delete_installed_version(
    app: tauri::AppHandle,
    version: u32,
    game_state: State<'_, GameState>,
    download_state: State<'_, DownloadState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<bool, String> {
    {
        let mut guard = game_state
            .active
            .lock()
            .map_err(|_| "game state lock poisoned".to_string())?;
        for active in guard.iter_mut() {
            if active.version == version
                && active
                    .child
                    .try_wait()
                    .map_err(|e| e.to_string())?
                    .is_none()
            {
                return Err("Cannot delete a version while the game is running.".to_string());
            }
            if active.version == version && compatibility_game_pid(&app, version).is_some() {
                return Err("Cannot delete a version while the game is running.".to_string());
            }
        }
        guard.retain(|active| active.version != version);
    }

    {
        let guard = download_state
            .active
            .lock()
            .map_err(|_| "download state lock poisoned".to_string())?;
        if let Some(active) = guard.as_ref() {
            if active.version == version && !active.cancel.load(Ordering::Relaxed) {
                return Err("Cannot delete a version while it is downloading.".to_string());
            }
        }
    }

    {
        let guard = prepare_state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if let Some(active) = guard.as_ref() {
            if active.version == version && !active.cancel.load(Ordering::Relaxed) {
                return Err("Cannot delete a version while it is being prepared.".to_string());
            }
        }
    }

    let dir = version_dir(&app, version)?;
    if !dir.exists() {
        return Ok(false);
    }

    let mut targets = Vec::new();
    collect_delete_targets(&dir, &mut targets)?;
    targets.push(dir.clone());

    let total = targets.len() as u64;
    progress::emit_progress(
        &app,
        TaskProgressPayload {
            version,
            steps_total: 1,
            step: 1,
            step_name: "Delete Version".to_string(),
            step_progress: 0.0,
            overall_percent: 0.0,
            detail: Some(format!("Preparing to delete v{version}...")),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: Some(0),
            total_files: Some(total),
        },
    );

    for (idx, target) in targets.iter().enumerate() {
        remove_delete_target(target)?;
        let done = idx as u64 + 1;
        let step_progress = if total == 0 {
            1.0
        } else {
            done as f64 / total as f64
        };
        let detail = target
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| format!("Deleting {name}"))
            .unwrap_or_else(|| "Deleting files...".to_string());
        progress::emit_progress(
            &app,
            TaskProgressPayload {
                version,
                steps_total: 1,
                step: 1,
                step_name: "Delete Version".to_string(),
                step_progress,
                overall_percent: step_progress * 100.0,
                detail: Some(detail),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(done),
                total_files: Some(total),
            },
        );
    }

    Ok(true)
}

#[tauri::command]
async fn open_downloader_folder(app: tauri::AppHandle) -> Result<bool, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("failed to resolve app data dir: {e}"))?
        .join("downloader");
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create downloader dir: {e}"))?;
    open_folder_path(&dir)?;
    Ok(true)
}

#[tauri::command]
async fn open_mod_folder(
    app: tauri::AppHandle,
    version: u32,
    dev: String,
    name: String,
) -> Result<bool, String> {
    let plugins = plugins_dir(&app, version)?;
    let patchers = patchers_dir(&app, version)?;

    let Some(dir) =
        mod_dir_for(&plugins, &dev, &name).or_else(|| mod_dir_for(&patchers, &dev, &name))
    else {
        return Err(format!(
            "mod folder not found for {dev}-{name} on v{version}"
        ));
    };

    open_folder_path(&dir)?;
    Ok(true)
}

#[tauri::command]
async fn check_mod_updates(
    app: tauri::AppHandle,
    version: u32,
    run_mode: Option<String>,
) -> Result<bool, String> {
    let client = reqwest::Client::new();
    let run_mode_name = run_mode.as_deref().unwrap_or("hq");

    let extract_dir = version_dir(&app, version)?;
    let mods_cfg = exclude_disabled_mod_switches_from_updates(
        &app,
        effective_mods_config_for_run_mode(&app, &client, version, run_mode_name, false, true).await?,
    )?;
    let (preset, _practice) = preset_and_practice_for_run_mode(run_mode_name);
    let active_tags = preset_tags_for_name(&preset);

    let mut updatable_mods: Vec<String> = vec![];

    let res = mods::updatable_mods_with_progress(
        &app,
        &extract_dir,
        version,
        &mods_cfg,
        &active_tags,
        |checked, total, detail, mod_name| {
            if let Some(mod_name) = mod_name {
                if !updatable_mods.contains(&mod_name) {
                    updatable_mods.push(mod_name.clone());
                }
            }

            progress::emit_updatable_progress(
                &app,
                TaskUpdatableProgressPayload {
                    version,
                    run_mode: Some(run_mode_name.to_string()),
                    total,
                    checked,
                    updatable_mods: updatable_mods.clone(),
                    detail,
                },
            );
        },
    )
    .await;

    if let Err(e) = res {
        progress::emit_updatable_error(
            &app,
            TaskErrorPayload {
                version,
                run_mode: Some(run_mode_name.to_string()),
                message: e.clone(),
            },
        );
        return Err(e);
    }

    match purge_capped_incompatible_installed_mods(&app, version, Some(run_mode_name)).await {
        Ok(purged) => {
            if purged > 0 {
                log::info!(
                    "Purged {purged} incompatible capped mods after checking updates for v{version}"
                );
            }
        }
        Err(e) => {
            log::warn!(
                "Failed to purge incompatible capped mods after checking updates for v{version}: {e}"
            );
        }
    }

    progress::emit_updatable_finished(
        &app,
        TaskFinishedPayload {
            version,
            run_mode: Some(run_mode_name.to_string()),
            path: extract_dir.to_string_lossy().to_string(),
        },
    );
    Ok(true)
}

/// Check for and apply a pending native overlay update as the final step of the
/// unified update flow, then propagate the refreshed `version.dll` into every
/// installed version directory.
///
/// On non-Windows hosts (or when no update is available) this is a fast no-op
/// that emits the completion progress for the overlay step and returns. Errors
/// are logged and never propagated: an overlay update failure must not turn a
/// successful mod update into a failure.
///
/// `version_dir` scopes the post-install proxy staging to the version being
/// updated: mod updates are per-version, so the refreshed overlay is only
/// re-staged into that version's directory rather than propagated everywhere.
async fn apply_native_overlay_update_step(
    app: &tauri::AppHandle,
    steps_total: u32,
    version_dir: &std::path::Path,
) {
    const STEP: u32 = 3;
    const STEP_NAME: &str = "HQ Overlay";

    // Emit an initial progress tick so the UI shows the overlay step started.
    progress::emit_progress(
        app,
        TaskProgressPayload {
            version: 0,
            steps_total,
            step: STEP,
            step_name: STEP_NAME.to_string(),
            step_progress: 0.0,
            overall_percent: overall_from_step(STEP, 0.0, steps_total),
            detail: Some("Checking HQ Overlay...".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: None,
            total_files: None,
        },
    );

    #[cfg(target_os = "windows")]
    {
        let app_handle = app.clone();
        let installed = tauri::async_runtime::spawn_blocking(move || {
            let client = native_overlay_http_client()?;
            let release = fetch_native_overlay_release(&client)?;
            let info = native_overlay_update_info_for_release(&app_handle, &release)?;
            if info.available {
                install_native_overlay_update_blocking(&app_handle).map(|_| true)
            } else {
                // The app-data DLL may already be current while this game
                // version's `version.dll` proxy has a stale or missing
                // `.hq-overlay-version` stamp. The proxy still needs to be
                // staged in that case, just like a mod update is applied to
                // the selected version directory.
                Ok(false)
            }
        })
        .await;

        match installed {
            Ok(Ok(_)) => {
                // Always run the stamp/size check for the version being
                // updated. This also repairs a stale proxy when the central
                // overlay DLL itself is already up to date.
                if let Err(error) = stage_native_overlay_as_proxy(app, version_dir) {
                    log::warn!("failed to stage overlay proxy during update: {error}");
                }
            }
            Ok(Err(error)) => {
                log::warn!("HQ Overlay update failed during unified update step: {error}");
            }
            Err(error) => {
                log::warn!("HQ Overlay update worker failed: {error}");
            }
        }
    }

    // Emit the completion tick regardless of outcome.
    progress::emit_progress(
        app,
        TaskProgressPayload {
            version: 0,
            steps_total,
            step: STEP,
            step_name: STEP_NAME.to_string(),
            step_progress: 1.0,
            overall_percent: overall_from_step(STEP, 1.0, steps_total),
            detail: Some("HQ Overlay up to date".to_string()),
            downloaded_bytes: None,
            total_bytes: None,
            extracted_files: None,
            total_files: None,
        },
    );
}

#[tauri::command]
async fn apply_mod_updates(
    app: tauri::AppHandle,
    version: u32,
    run_mode: Option<String>,
) -> Result<bool, String> {
    let run_mode_name = run_mode.as_deref().unwrap_or("hq").to_string();
    let res: Result<(), String> = async {
        let client = reqwest::Client::new();

        let game_root = version_dir(&app, version)?;
        if !game_root.exists() {
            return Err(format!(
                "version folder not found: {}",
                game_root.to_string_lossy()
            ));
        }

        if run_mode_name.eq_ignore_ascii_case("diomedes") {
            return Err("The Diomedes preset is no longer available. Select HQ instead.".into());
        }

        let mods_cfg = exclude_disabled_mod_switches_from_updates(
            &app,
            effective_mods_config_for_run_mode(
                &app,
                &client,
                version,
                &run_mode_name,
                false,
                true,
            )
            .await?,
        )?;
        let (preset, _practice) = preset_and_practice_for_run_mode(&run_mode_name);
        let active_tags = preset_tags_for_name(&preset);

        const STEPS_TOTAL: u32 = 3;
        progress::emit_progress(
            &app,
            TaskProgressPayload {
                version,
                steps_total: STEPS_TOTAL,
                step: 1,
                step_name: "Check Updates".to_string(),
                step_progress: 0.0,
                overall_percent: overall_from_step(1, 0.0, STEPS_TOTAL),
                detail: Some("Checking updatable mods...".to_string()),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: None,
                total_files: None,
            },
        );

        let mut updatable: Vec<String> = vec![];
        mods::updatable_mods_with_progress(
            &app,
            &game_root,
            version,
            &mods_cfg,
            &active_tags,
            |checked, total, detail, mod_name| {
                if let Some(m) = mod_name {
                    if !updatable.contains(&m) {
                        updatable.push(m);
                    }
                }
                let step_progress = if total == 0 {
                    1.0
                } else {
                    (checked as f64 / total as f64).clamp(0.0, 1.0)
                };
                progress::emit_progress(
                    &app,
                    TaskProgressPayload {
                        version,
                        steps_total: STEPS_TOTAL,
                        step: 1,
                        step_name: "Check Updates".to_string(),
                        step_progress,
                        overall_percent: overall_from_step(1, step_progress, STEPS_TOTAL),
                        detail,
                        downloaded_bytes: None,
                        total_bytes: None,
                        extracted_files: Some(checked),
                        total_files: Some(total),
                    },
                );
            },
        )
        .await?;

        match purge_capped_incompatible_installed_mods(&app, version, Some(&run_mode_name)).await {
            Ok(purged) => {
                if purged > 0 {
                    log::info!(
                        "Purged {purged} incompatible capped mods during update check for v{version}"
                    );
                }
            }
            Err(e) => {
                log::warn!(
                    "Failed to purge incompatible capped mods during update check for v{version}: {e}"
                );
            }
        }

        if updatable.is_empty() {
            progress::emit_progress(
                &app,
                TaskProgressPayload {
                    version,
                    steps_total: STEPS_TOTAL,
                    step: 2,
                    step_name: "Update Mods".to_string(),
                    step_progress: 1.0,
                    overall_percent: overall_from_step(2, 1.0, STEPS_TOTAL),
                    detail: Some("No updates available".to_string()),
                    downloaded_bytes: None,
                    total_bytes: None,
                    extracted_files: None,
                    total_files: None,
                },
            );
            // Even with no mod updates, a pending overlay update is still applied.
            apply_native_overlay_update_step(&app, STEPS_TOTAL, &game_root).await;
            return Ok(());
        }

        progress::emit_progress(
            &app,
            TaskProgressPayload {
                version,
                steps_total: STEPS_TOTAL,
                step: 2,
                step_name: "Update Mods".to_string(),
                step_progress: 0.0,
                overall_percent: overall_from_step(2, 0.0, STEPS_TOTAL),
                detail: Some(format!("Updating {} mods...", updatable.len())),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(0),
                total_files: Some(updatable.len() as u64),
            },
        );

        mods::update_mods_with_progress(
            &app,
            &game_root,
            version,
            &mods_cfg,
            updatable.clone(),
            |done, total, progress_info| {
                let step_progress = if total == 0 {
                    1.0
                } else {
                    (done as f64 / total as f64).clamp(0.0, 1.0)
                };
                progress::emit_progress(
                    &app,
                    TaskProgressPayload {
                        version,
                        steps_total: STEPS_TOTAL,
                        step: 2,
                        step_name: "Update Mods".to_string(),
                        step_progress,
                        overall_percent: overall_from_step(2, step_progress, STEPS_TOTAL),
                        detail: progress_info.detail,
                        downloaded_bytes: progress_info.downloaded_bytes,
                        total_bytes: progress_info.total_bytes,
                        extracted_files: progress_info.extracted_files.or(Some(done)),
                        total_files: progress_info.total_files.or(Some(total)),
                    },
                );
            },
        )
        .await?;

        let _ = ensure_reverb_trigger_fix_cfg(&app, version);

        // Step 3: apply a pending native overlay update (if any) so the single
        // "Update" action refreshes mods and the overlay together, staging the
        // fresh DLL into this version's directory only.
        apply_native_overlay_update_step(&app, STEPS_TOTAL, &game_root).await;

        Ok(())
    }
    .await;

    match res {
        Ok(()) => {
            progress::emit_finished(
                &app,
                TaskFinishedPayload {
                    version,
                    run_mode: Some(run_mode_name.clone()),
                    path: version_dir(&app, version)?.to_string_lossy().to_string(),
                },
            );
            Ok(true)
        }
        Err(e) => {
            progress::emit_error(
                &app,
                TaskErrorPayload {
                    version,
                    run_mode: Some(run_mode_name.clone()),
                    message: e.clone(),
                },
            );
            Err(e)
        }
    }
}

#[cfg(target_os = "linux")]
fn get_steam_client_path(
    launcher_root: &std::path::Path,
    configured_path: Option<&str>,
) -> std::path::PathBuf {
    if let Some(configured) = configured_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let candidate = std::path::PathBuf::from(configured);
        if candidate.exists() {
            return candidate;
        }
    }

    if let Some(home_dir) = dirs::home_dir() {
        let steam_paths = [
            home_dir.join(".steam/steam"),
            home_dir.join(".local/share/Steam"),
            home_dir.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ];
        for path in steam_paths.iter() {
            if path.exists() && path.join("steamapps").exists() {
                println!("Found real Steam installation at: {:?}", path);
                return path.clone();
            }
        }
    }

    println!("Steam not found. Mocking client path.");
    launcher_root.to_path_buf()
}

#[cfg(target_os = "linux")]
fn linux_overlay_preload_value(steam_path: &std::path::Path) -> Option<String> {
    let mut libs: Vec<String> = vec![];
    for rel in [
        std::path::Path::new("ubuntu12_32").join("gameoverlayrenderer.so"),
        std::path::Path::new("ubuntu12_64").join("gameoverlayrenderer.so"),
    ] {
        let candidate = steam_path.join(rel);
        if candidate.exists() {
            libs.push(candidate.to_string_lossy().to_string());
        }
    }

    if libs.is_empty() {
        None
    } else {
        Some(libs.join(":"))
    }
}

#[cfg(target_os = "linux")]
fn sanitize_linux_host_process_env(command: &mut std::process::Command) {
    for key in [
        "APPDIR",
        "APPIMAGE",
        "ARGV0",
        "GIO_MODULE_DIR",
        "GTK_PATH",
        "PYTHONHOME",
        "PYTHONPATH",
        "PYTHONPLATLIBDIR",
        "PYTHONSAFEPATH",
        "QT_PLUGIN_PATH",
        "QT_QPA_PLATFORM_PLUGIN_PATH",
    ] {
        command.env_remove(key);
    }
    if let Some(original_ld_library_path) = std::env::var_os("APPIMAGE_ORIGINAL_LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", original_ld_library_path);
    } else {
        command.env_remove("LD_LIBRARY_PATH");
    }
}

fn resolve_game_launch_paths(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf), String> {
    let dir = version_dir(app, version)?;
    if !dir.exists() {
        return Err(format!(
            "version folder not found: {}",
            dir.to_string_lossy()
        ));
    }

    let exe_name = "Lethal Company.exe";
    let exe_path = dir.join(exe_name);
    let exe_path = if exe_path.exists() {
        exe_path
    } else {
        find_file_named(&dir, exe_name, 3)
            .ok_or_else(|| format!("{exe_name} not found under {}", dir.to_string_lossy()))?
    };

    let exe_dir = exe_path
        .parent()
        .ok_or_else(|| "invalid exe path".to_string())?
        .to_path_buf();

    Ok((dir, exe_path, exe_dir))
}

fn ensure_game_not_running(
    app: &tauri::AppHandle,
    state: &State<'_, GameState>,
) -> Result<(), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    let mut has_running = false;
    for active in guard.iter_mut() {
        if active
            .child
            .try_wait()
            .map_err(|e| e.to_string())?
            .is_none()
        {
            has_running = true;
        } else if compatibility_game_pid(app, active.version).is_some() {
            has_running = true;
        }
    }
    if has_running {
        return Err("game is already running".to_string());
    }
    guard.clear();
    Ok(())
}

fn ensure_launch_compatible_with_active_games(
    app: &tauri::AppHandle,
    state: &State<'_, GameState>,
    version: u32,
    mutates_proxy_dlls: bool,
) -> Result<(), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    cleanup_active_games(app, &mut guard)?;
    let conflict = guard.iter().any(|active| {
        active.version == version
            && (mutates_proxy_dlls
                || active._vanilla_proxy_dll_guards.is_some()
                || active._non_native_overlay_proxy_guard.is_some())
    });
    if conflict {
        return Err(
            "Runs that change proxy DLL availability cannot use the same game version at the same time"
                .to_string(),
        );
    }
    Ok(())
}

fn cleanup_active_games(
    app: &tauri::AppHandle,
    active_games: &mut Vec<ActiveGame>,
) -> Result<bool, String> {
    let mut any_finished = false;
    let mut kept = Vec::with_capacity(active_games.len());
    for mut active in active_games.drain(..) {
        match active.child.try_wait().map_err(|e| e.to_string())? {
            None => kept.push(active),
            Some(_) => {
                if compatibility_game_pid(app, active.version).is_some() {
                    kept.push(active);
                } else {
                    let finished_pid = active.child.id();
                    clear_native_overlay_runtime_for_pid(app, finished_pid)?;
                    any_finished = true;
                }
            }
        }
    }
    *active_games = kept;
    Ok(any_finished)
}

fn clear_native_overlay_runtime_for_pid(
    app: &tauri::AppHandle,
    finished_pid: u32,
) -> Result<(), String> {
    let overlay_state = app.state::<GameOverlayState>();
    if overlay_state.native_pid.load(Ordering::Relaxed) != finished_pid {
        return Ok(());
    }
    let _transition_guard = overlay_state
        .native_transition_lock
        .lock()
        .map_err(|_| "native overlay transition lock poisoned".to_string())?;
    if overlay_state.native_pid.load(Ordering::Relaxed) != finished_pid {
        return Ok(());
    }
    overlay_state
        .native_transition_epoch
        .fetch_add(1, Ordering::AcqRel);
    overlay_state.native_pid.store(0, Ordering::Relaxed);
    overlay_state.native_ready.store(false, Ordering::Relaxed);
    if let Ok(cfg) = read_game_overlay_config(app) {
        sync_game_overlay_runtime_state(app, &cfg);
    }
    #[cfg(not(target_os = "windows"))]
    register_game_overlay_shortcut(app);
    Ok(())
}

fn active_game_dto(order: usize, active: &ActiveGame) -> RunningGameDto {
    RunningGameDto {
        id: active.id,
        order,
        pid: Some(active.child.id()),
        version: active.version,
        mode_label: active.mode_label.clone(),
        launch_options: active.launch_options.clone(),
        launch_command_template: active.launch_command_template.clone(),
    }
}

#[cfg(target_os = "windows")]
fn non_verbatim_windows_path(path: &std::path::Path) -> std::path::PathBuf {
    let text = path.to_string_lossy();
    if let Some(stripped) = text.strip_prefix(r"\\?\UNC\") {
        return std::path::PathBuf::from(format!(r"\\{stripped}"));
    }
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        return std::path::PathBuf::from(stripped);
    }
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
fn inject_launch_dlls(
    pid: u32,
    version_dir: &std::path::Path,
    steam_path_override: Option<&str>,
    load_bepinex: bool,
) -> Result<(), String> {
    let Some(steam_path) = get_windows_steam_install_path(steam_path_override) else {
        log::warn!("Steam install path not found; skipping Steam overlay DLL injection");
        return Ok(());
    };

    for dll in steam_overlay_dlls(&steam_path) {
        if !dll.exists() {
            log::warn!(
                "Steam overlay DLL not found, skipping injection for {}",
                dll.to_string_lossy()
            );
            continue;
        }
        inject_dll_into_process(pid, &dll).map_err(|error| {
            format!(
                "failed to inject optional Steam overlay DLL {}: {error}",
                dll.display()
            )
        })?;
    }

    if !load_bepinex {
        return Ok(());
    }

    let dll_path = version_dir.join("winhttp.dll");
    if !dll_path.exists() {
        log::warn!("winhttp.dll not found: {}", dll_path.to_string_lossy());
        return Ok(());
    }
    inject_dll_into_process(pid, &dll_path).map_err(|error| {
        format!(
            "failed to inject BepInEx bootstrap DLL {}: {error}",
            dll_path.display()
        )
    })?;
    Ok(())
}

fn parse_launch_env_assignment(entry: &str) -> Option<(&str, &str)> {
    let trimmed = entry.trim();
    let (name, value) = trimmed.split_once('=')?;
    if name.is_empty() {
        return None;
    }

    let mut chars = name.chars();
    let first = chars.next()?;
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return None;
    }
    if !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric()) {
        return None;
    }

    Some((name, value))
}

fn apply_custom_launch_options(command: &mut std::process::Command, launch_options: &[String]) {
    for raw_entry in launch_options {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }

        if let Some((name, value)) = parse_launch_env_assignment(entry) {
            command.env(name, value);
        } else {
            command.arg(entry);
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn put_command_in_new_process_group(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;

    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn put_command_in_new_process_group(_command: &mut std::process::Command) {}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn terminate_child_process_tree(child: &mut std::process::Child) {
    let pgid = child.id() as libc::pid_t;
    unsafe {
        let _ = libc::kill(-pgid, libc::SIGTERM);
    }

    for _ in 0..15 {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    unsafe {
        let _ = libc::kill(-pgid, libc::SIGKILL);
    }
    let _ = child.kill();
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn terminate_child_process_tree(child: &mut std::process::Child) {
    let _ = child.kill();
}

#[cfg(target_os = "linux")]
fn read_proc_bytes(pid: libc::pid_t, name: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("/proc/{pid}/{name}")).ok()
}

#[cfg(target_os = "linux")]
fn bytes_contain(haystack: &[u8], needle: &std::path::Path) -> bool {
    let needle = needle.to_string_lossy();
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[cfg(target_os = "linux")]
fn collect_linux_game_processes(app: &tauri::AppHandle, version: u32) -> Vec<libc::pid_t> {
    let self_pid = std::process::id() as libc::pid_t;
    let Ok(game_root) = version_dir(app, version) else {
        return vec![];
    };
    let compat_prefix = installer::proton_env_dir(app)
        .ok()
        .map(|path| path.join("wine_prefix"));
    let compat_env = compat_prefix
        .as_ref()
        .map(|path| format!("STEAM_COMPAT_DATA_PATH={}", path.to_string_lossy()));

    let Ok(entries) = std::fs::read_dir("/proc") else {
        return vec![];
    };

    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<libc::pid_t>().ok())
        else {
            continue;
        };
        if pid <= 1 || pid == self_pid {
            continue;
        }

        let cmdline = read_proc_bytes(pid, "cmdline").unwrap_or_default();
        let environ = read_proc_bytes(pid, "environ").unwrap_or_default();

        let matches_version =
            bytes_contain(&cmdline, &game_root) || bytes_contain(&environ, &game_root);
        let matches_prefix = compat_prefix.as_ref().is_some_and(|prefix| {
            bytes_contain(&cmdline, prefix) || bytes_contain(&environ, prefix)
        }) || compat_env.as_ref().is_some_and(|env| {
            environ
                .windows(env.len())
                .any(|window| window == env.as_bytes())
        });

        if matches_version || matches_prefix {
            pids.push(pid);
        }
    }

    pids.sort_unstable();
    pids.dedup();
    pids
}

#[cfg(target_os = "linux")]
fn pid_is_alive(pid: libc::pid_t) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

#[cfg(target_os = "linux")]
fn terminate_compatibility_game_processes_for_version(app: &tauri::AppHandle, version: u32) {
    let pids = collect_linux_game_processes(app, version);
    if pids.is_empty() {
        return;
    }

    log::info!(
        "Stopping {} lingering Linux game processes for v{}: {:?}",
        pids.len(),
        version,
        pids
    );

    for pid in &pids {
        unsafe {
            let _ = libc::kill(*pid, libc::SIGTERM);
        }
    }

    for _ in 0..15 {
        if pids.iter().all(|pid| !pid_is_alive(*pid)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    for pid in pids {
        if pid_is_alive(pid) {
            unsafe {
                let _ = libc::kill(pid, libc::SIGKILL);
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn compatibility_game_pid(app: &tauri::AppHandle, version: u32) -> Option<u32> {
    collect_linux_game_processes(app, version)
        .into_iter()
        .next()
        .map(|pid| pid as u32)
}

#[cfg(target_os = "macos")]
fn compatibility_game_pid(app: &tauri::AppHandle, version: u32) -> Option<u32> {
    macos_runtime::game_pids(&version_dir(app, version).ok()?)
        .into_iter()
        .next()
}

#[cfg(target_os = "macos")]
fn terminate_compatibility_game_processes_for_version(app: &tauri::AppHandle, version: u32) {
    let Ok(dir) = version_dir(app, version) else {
        return;
    };
    // Only this version's game processes, never its shared wineserver or Windows Steam.
    let pids = macos_runtime::game_pids(&dir);
    for pid in &pids {
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGTERM);
        }
    }
    for _ in 0..15 {
        if pids
            .iter()
            .all(|pid| unsafe { libc::kill(*pid as libc::pid_t, 0) != 0 })
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for pid in pids {
        // Recheck ownership before escalation, in case a PID was reused.
        if macos_runtime::game_pids(&dir).contains(&pid) {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn compatibility_game_pid(_app: &tauri::AppHandle, _version: u32) -> Option<u32> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn terminate_compatibility_game_processes_for_version(_app: &tauri::AppHandle, _version: u32) {}

fn build_wrapped_launch_command(
    template: Option<&str>,
    default_program: &std::ffi::OsStr,
    default_args: &[OsString],
) -> Result<(OsString, Vec<OsString>), String> {
    let default_tokens: Vec<OsString> = std::iter::once(default_program.to_os_string())
        .chain(default_args.iter().cloned())
        .collect();

    let Some(template) = template.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok((default_program.to_os_string(), default_args.to_vec()));
    };

    let parsed = shlex::split(template)
        .ok_or_else(|| "failed to parse launch command template".to_string())?;
    if parsed.is_empty() {
        return Ok((default_program.to_os_string(), default_args.to_vec()));
    }

    let mut wrapped_tokens = Vec::new();
    let mut inserted_command = false;
    for token in parsed {
        if token == "%command%" {
            wrapped_tokens.extend(default_tokens.iter().cloned());
            inserted_command = true;
        } else {
            wrapped_tokens.push(OsString::from(token));
        }
    }

    if !inserted_command {
        wrapped_tokens.extend(default_tokens);
    }

    let mut parts = wrapped_tokens.into_iter();
    let program = parts
        .next()
        .ok_or_else(|| "launch command template produced an empty command".to_string())?;
    Ok((program, parts.collect()))
}

fn spawn_game_process(
    _app: &tauri::AppHandle,
    _version_dir: &std::path::Path,
    exe_path: &std::path::Path,
    exe_dir: &std::path::Path,
    launch_options: &[String],
    launch_command_template: Option<&str>,
    load_bepinex: bool,
) -> Result<std::process::Child, String> {
    if load_bepinex {
        VanillaProxyDllGuard::restore_stale(_version_dir, VanillaProxyDllGuard::WINHTTP)?;
    }

    #[cfg(target_os = "windows")]
    let overlay_config = read_steam_overlay_config(_app)?;
    #[cfg(target_os = "linux")]
    let overlay_config = read_steam_overlay_config(_app)?;

    let game_overlay_config = read_game_overlay_config(_app)?;
    let requested_backend = game_overlay_config.general.backend;
    let native_requested =
        game_overlay_config.general.enabled && requested_backend.requests_native();
    #[cfg(target_os = "windows")]
    let native_process_monitor_mode =
        native_requested && game_overlay_config.general.inject_all_processes;

    // Native HQ overlay injection is attempted on every platform. On Windows
    // it is performed directly below; on Linux it is delegated to a Wine helper
    // exe after the Proton process appears (see the non-Windows tail). When the
    // injection is unavailable the overlay degrades to legacy/off instead of
    // blocking the game launch.

    #[cfg(target_os = "windows")]
    let (mut command, native_dll_path, native_preflight_error, needs_suspended_launch) = {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;

        let launch_exe_path = non_verbatim_windows_path(exe_path);
        let default_program = launch_exe_path.as_os_str().to_os_string();
        let default_args = Vec::new();
        let (program, args) =
            build_wrapped_launch_command(launch_command_template, &default_program, &default_args)?;
        let launches_game_directly = windows_program_matches_game(&program, exe_path, exe_dir);
        // The native overlay is now loaded by the OS PE loader as a
        // `version.dll` proxy dropped into the game directory, replacing the
        // former `CreateRemoteThread` injection. Staging must happen before
        // the process is spawned so the loader resolves the local
        // `version.dll` at process start. A wrapper launch template can start
        // the game from a different working directory, so the proxy is only
        // effective when the launcher launches the game exe directly.
        let (native_dll_path, native_preflight_error) = if !native_requested {
            (None, None)
        } else if !launches_game_directly && !native_process_monitor_mode {
            let error = "Native HQ overlay requires a direct Lethal Company launch; the configured launch command template starts a wrapper process instead".to_string();
            if requested_backend == GameOverlayBackend::Native {
                return Err(error);
            }
            (None, Some(error))
        } else {
            match stage_native_overlay_as_proxy(_app, _version_dir) {
                Ok(path) => (Some(path), None),
                Err(error) if requested_backend == GameOverlayBackend::Native => return Err(error),
                Err(error) => (None, Some(error)),
            }
        };

        // All launch commands enter here while holding GameState::launch_lock.
        // The native runtime state is currently process-wide, so allowing a
        // second injected game would lose ownership of the first PID and make
        // Disable/Shutdown targeting unsafe. Pure legacy fallback remains
        // multi-instance compatible.
        let has_active_game = {
            let game_state = _app.state::<GameState>();
            let mut active_games = game_state
                .active
                .lock()
                .map_err(|_| "game state lock poisoned".to_string())?;
            cleanup_active_games(_app, &mut active_games)?;
            !active_games.is_empty()
        };
        let overlay_state = _app.state::<GameOverlayState>();
        let native_pending = overlay_state
            .effective_backend
            .lock()
            .map(|backend| backend.as_str() == "pending")
            .unwrap_or(false);
        let active_native_or_pending = !native_process_monitor_mode
            && overlay_state.native_pid.load(Ordering::Relaxed) != 0
            && (overlay_state.native_ready.load(Ordering::Relaxed) || native_pending);
        if should_block_concurrent_native_overlay_launch(
            has_active_game,
            active_native_or_pending,
            native_dll_path.is_some() && !native_process_monitor_mode,
        ) {
            return Err(
                "Native HQ overlay currently supports one running game at a time. Close the existing game, or select Legacy/Off before launching another instance."
                    .to_string(),
            );
        }

        let needs_suspended_launch = overlay_config.enabled
            || (native_requested && launches_game_directly && !native_process_monitor_mode);

        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        if needs_suspended_launch {
            cmd.creation_flags(CREATE_SUSPENDED);
        }
        if overlay_config.enabled {
            cmd.env("SteamGameId", LETHAL_COMPANY_STEAM_APP_ID);
            cmd.env("SteamAppId", LETHAL_COMPANY_STEAM_APP_ID);
        }
        (
            cmd,
            native_dll_path,
            native_preflight_error,
            needs_suspended_launch,
        )
    };

    #[cfg(target_os = "macos")]
    let mut command =
        macos_runtime::game_command(_app, exe_path, launch_command_template, load_bepinex)?;

    #[cfg(target_os = "linux")]
    let mut command = {
        let app_path = _app
            .path()
            .app_data_dir()
            .map_err(|e| format!("app path not found: {e}"))?;
        let proton_env_path = installer::proton_env_dir(_app)
            .map_err(|e| format!("proton_env path not found: {e}"))?;
        let proton_bin_path = installer::get_current_proton_dir_impl(_app)
            .map_err(|e| format!("proton path not found: {e}"))?
            .ok_or("found proton path but is None")?;
        let compat_pre_path = proton_env_path.join("wine_prefix");
        if !compat_pre_path.exists() {
            std::fs::create_dir(&compat_pre_path)
                .map_err(|e| format!("could not make prefix: {e}"))?;
        }
        let steam_path = get_steam_client_path(&app_path, overlay_config.steam_path.as_deref());
        let default_program = proton_bin_path.join("proton").into_os_string();
        let default_args = vec![OsString::from("run"), exe_path.as_os_str().to_os_string()];
        let (program, args) =
            build_wrapped_launch_command(launch_command_template, &default_program, &default_args)?;
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        sanitize_linux_host_process_env(&mut cmd);
        cmd.env("STEAM_COMPAT_DATA_PATH", &compat_pre_path);
        cmd.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &steam_path);
        // Let the Wine loader pick up the local proxy `winhttp.dll` (BepInEx)
        // and `version.dll` (native HQ overlay) ahead of the built-in system
        // copies, mirroring the native Windows DLL search order.
        cmd.env("WINEDLLOVERRIDES", "winhttp=n,b;version=n,b");
        if overlay_config.enabled {
            cmd.env("SteamGameId", LETHAL_COMPANY_STEAM_APP_ID);
            cmd.env("SteamAppId", LETHAL_COMPANY_STEAM_APP_ID);
            if let Some(overlay_preload) = linux_overlay_preload_value(&steam_path) {
                let preload = std::env::var("LD_PRELOAD")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .map(|existing| format!("{overlay_preload}:{existing}"))
                    .unwrap_or(overlay_preload);
                cmd.env("LD_PRELOAD", preload);
            } else {
                log::warn!(
                    "Steam overlay enabled, but no Linux overlay renderer found under {}",
                    steam_path.to_string_lossy()
                );
            }
        }
        cmd
    };

    apply_custom_launch_options(&mut command, launch_options);
    put_command_in_new_process_group(&mut command);

    // On Linux/Proton the proxy `version.dll` must be staged next to the game
    // exe before the Wine process starts, so Wine's PE loader resolves it at
    // load time just like the native Windows loader. Windows already staged it
    // inside the command-build block above.
    #[cfg(target_os = "linux")]
    let native_dll_path: Option<std::path::PathBuf> =
        if native_requested && game_overlay_config.general.enabled {
            match stage_native_overlay_as_proxy(_app, _version_dir) {
                Ok(path) => Some(path),
                Err(error) => {
                    log::warn!("failed to stage native overlay proxy on Linux: {error}");
                    None
                }
            }
        } else {
            None
        };
    #[cfg(target_os = "macos")]
    let native_dll_path: Option<std::path::PathBuf> = None;
    #[cfg(target_os = "windows")]
    let _ = native_requested;

    #[allow(unused_mut)]
    #[cfg(target_os = "windows")]
    let launch_current_dir = non_verbatim_windows_path(exe_dir);
    #[cfg(not(target_os = "windows"))]
    let launch_current_dir = exe_dir.to_path_buf();

    #[allow(unused_mut)]
    let mut child = command
        .current_dir(&launch_current_dir)
        .spawn()
        .map_err(|e| format!("failed to launch: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        let pid = child.id();
        let mut native_events: Option<NativeOverlayEvents> = None;
        let mut native_injected = false;
        let mut native_error = native_preflight_error;

        if overlay_config.enabled {
            if let Err(e) = inject_launch_dlls(
                pid,
                _version_dir,
                overlay_config.steam_path.as_deref(),
                load_bepinex,
            ) {
                // Remote-thread injection is an optional compatibility path for
                // the Steam overlay. Windows security policy, endpoint security,
                // or a higher-integrity target can legitimately reject it with
                // ERROR_ACCESS_DENIED. The local winhttp/version proxy DLLs are
                // still discovered by the PE loader, so do not turn an overlay
                // failure into a game-launch failure (or leave the child
                // suspended). Keep the detailed DLL path in the warning so the
                // disabled optional component remains diagnosable.
                log::warn!(
                    "optional launch DLL injection unavailable for pid {}: {}; continuing game launch",
                    pid,
                    e
                );
            }
        }

        // The proxy `version.dll` is loaded by the OS loader at process
        // start, so there is no injection step here: we only open the named
        // handshake events and wait for the DLL's bootstrap to signal ready.
        if !native_process_monitor_mode {
            if let Some(dll_path) = native_dll_path.as_deref() {
                match NativeOverlayEvents::create(pid) {
                    Ok(events) => {
                        native_injected = true;
                        native_events = Some(events);
                    }
                    Err(error) => {
                        native_error = Some(format!(
                            "Failed to open native overlay handshake for {}: {error}",
                            dll_path.display()
                        ));
                    }
                }
            }
        }

        // Settings writes use the same lock, so the injection result is
        // interpreted against one current, persisted backend decision. If a
        // settings write won the race, we observe it here; otherwise it waits
        // and applies cleanly after this launch transition is published.
        let transition_state = _app.state::<GameOverlayState>();
        let transition_guard = transition_state
            .native_transition_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let launch_cfg =
            read_game_overlay_config(_app).unwrap_or_else(|_| game_overlay_config.clone());
        let launch_backend = launch_cfg.general.backend;
        let keep_native = launch_cfg.general.enabled && launch_backend.requests_native();
        let strict_native = keep_native
            && launch_backend == GameOverlayBackend::Native
            && !native_process_monitor_mode;

        // The native overlay DLL could not be injected (missing, corrupt,
        // network failure during auto-install, etc.). Blocking the game launch
        // here is worse than running without the overlay: degrade to the legacy
        // WebView backend when the configured backend allows a fallback
        // (Auto/Legacy), otherwise turn the overlay off entirely and let the
        // game proceed. `native_injected` stays false so the shared tail below
        // takes the no-native branch and owns the transition_lock release.
        let strict_native_failed = strict_native && !native_injected;
        if strict_native_failed {
            set_game_overlay_debug(
                _app,
                format!(
                    "Native HQ overlay unavailable ({}); continuing without native overlay",
                    native_error.as_deref().unwrap_or(
                        "injection did not start for an unknown reason"
                    )
                ),
            );
        }

        if needs_suspended_launch {
            if let Err(e) = resume_main_thread(pid) {
                log::error!("failed to resume suspended game process {}: {}", pid, e);
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }

        if native_injected {
            let events = native_events
                .take()
                .expect("native events exist after successful injection");
            let app_handle = _app.clone();
            let dll_path = native_dll_path.clone();
            if !keep_native {
                let _ = events.disable();
                retain_native_overlay_events_until_process_exit(events, pid);
                let effective_backend =
                    if launch_cfg.general.enabled && launch_backend.allows_legacy_fallback() {
                        "legacy"
                    } else {
                        "off"
                    };
                let message =
                    "Native overlay disabled because its backend changed during launch".to_string();
                set_game_overlay_backend_runtime(
                    _app,
                    launch_backend,
                    effective_backend,
                    pid,
                    false,
                    dll_path.as_deref(),
                    Some(message.clone()),
                );
                set_game_overlay_debug(_app, message);
                drop(transition_guard);
                if effective_backend == "legacy" {
                    show_game_overlay(_app);
                }
            } else {
                let transition_epoch = transition_state
                    .native_transition_epoch
                    .load(Ordering::Acquire);
                set_game_overlay_backend_runtime(
                    _app,
                    launch_backend,
                    "pending",
                    pid,
                    false,
                    dll_path.as_deref(),
                    None,
                );
                drop(transition_guard);
                set_game_overlay_debug(
                    _app,
                    format!(
                        "waiting for native overlay readiness pid={pid} timeout={}s",
                        NATIVE_OVERLAY_READY_TIMEOUT_MS / 1_000
                    ),
                );
                std::thread::spawn(move || {
                    let readiness = events.wait_ready(NATIVE_OVERLAY_READY_TIMEOUT_MS);
                    let pid_matches = app_handle
                        .state::<GameOverlayState>()
                        .native_pid
                        .load(Ordering::Relaxed)
                        == pid;
                    if !pid_matches {
                        let _ = events.disable();
                        retain_native_overlay_events_until_process_exit(events, pid);
                        return;
                    }

                    if matches!(readiness, Ok(true)) {
                        let overlay_state = app_handle.state::<GameOverlayState>();
                        let transition_guard = overlay_state.native_transition_lock.lock();
                        if let Ok(_transition_guard) = transition_guard {
                            let promotion_cfg = read_game_overlay_config(&app_handle).ok();
                            let promotion_backend = promotion_cfg
                                .as_ref()
                                .map(|cfg| cfg.general.backend)
                                .unwrap_or(launch_backend);
                            let keep_native = promotion_cfg
                                .as_ref()
                                .map(|cfg| {
                                    cfg.general.enabled && cfg.general.backend.requests_native()
                                })
                                .unwrap_or(true);
                            let current_epoch = overlay_state
                                .native_transition_epoch
                                .load(Ordering::Acquire);
                            let pid_still_matches =
                                overlay_state.native_pid.load(Ordering::Relaxed) == pid;
                            if should_promote_native_overlay(
                                true,
                                keep_native,
                                pid_still_matches,
                                transition_epoch,
                                current_epoch,
                            ) {
                                set_game_overlay_backend_runtime(
                                    &app_handle,
                                    promotion_backend,
                                    "native",
                                    pid,
                                    true,
                                    dll_path.as_deref(),
                                    None,
                                );
                                set_game_overlay_debug(
                                    &app_handle,
                                    format!(
                                        "native overlay ready pid={pid} dll={}",
                                        dll_path
                                            .as_deref()
                                            .map(|path| path.display().to_string())
                                            .unwrap_or_else(|| "unknown".to_string())
                                    ),
                                );
                                return;
                            }
                        }
                    }

                    let mut error = match readiness {
                        Ok(true) => "Native overlay became ready after its launch transition or backend was changed; it was disabled".to_string(),
                        Ok(false) => format!(
                            "Native HQ overlay did not signal Local\\HQOverlayReady_{pid} within {} seconds",
                            NATIVE_OVERLAY_READY_TIMEOUT_MS / 1_000
                        ),
                        Err(error) => error,
                    };
                    if let Err(disable_error) = events.disable() {
                        error = format!("{error}; {disable_error}");
                    }
                    retain_native_overlay_events_until_process_exit(events, pid);
                    // Serialize fallback with settings persistence, then refresh
                    // config so an epoch mismatch cannot restore a stale backend.
                    let fallback_state = app_handle.state::<GameOverlayState>();
                    let fallback_guard = fallback_state
                        .native_transition_lock
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let fallback_cfg = read_game_overlay_config(&app_handle).ok();
                    let fallback_backend = fallback_cfg
                        .as_ref()
                        .map(|cfg| cfg.general.backend)
                        .unwrap_or(launch_backend);
                    let fallback_allowed = fallback_cfg
                        .as_ref()
                        .map(|cfg| {
                            cfg.general.enabled && cfg.general.backend.allows_legacy_fallback()
                        })
                        .unwrap_or(fallback_backend == GameOverlayBackend::Auto);
                    let effective_backend = if fallback_allowed { "legacy" } else { "off" };
                    set_game_overlay_backend_runtime(
                        &app_handle,
                        fallback_backend,
                        effective_backend,
                        pid,
                        false,
                        dll_path.as_deref(),
                        Some(error.clone()),
                    );
                    if fallback_backend == GameOverlayBackend::Native {
                        set_game_overlay_error(&app_handle, error);
                    } else {
                        log::warn!("Native HQ overlay fallback for pid {pid}: {error}");
                        set_game_overlay_debug(
                            &app_handle,
                            format!(
                                "native overlay unavailable; effective backend={effective_backend}"
                            ),
                        );
                        drop(fallback_guard);
                        if effective_backend == "legacy" {
                            show_game_overlay(&app_handle);
                        }
                        return;
                    }
                    drop(fallback_guard);
                });
            }
        } else if native_process_monitor_mode && keep_native {
            set_game_overlay_backend_runtime(
                _app,
                launch_backend,
                "native",
                0,
                false,
                native_dll_path.as_deref(),
                None,
            );
            set_game_overlay_debug(
                _app,
                "native process monitor will inject every Lethal Company process",
            );
            drop(transition_guard);
        } else {
            let effective_backend =
                if !launch_cfg.general.enabled || launch_backend == GameOverlayBackend::Off {
                    "off"
                } else if launch_backend.allows_legacy_fallback() {
                    "legacy"
                } else {
                    "off"
                };
            let reported_native_error = if keep_native {
                native_error.clone()
            } else {
                None
            };
            set_game_overlay_backend_runtime(
                _app,
                launch_backend,
                effective_backend,
                0,
                false,
                native_dll_path.as_deref(),
                reported_native_error.clone(),
            );
            drop(transition_guard);
            if let Some(error) = reported_native_error {
                log::warn!("Native HQ overlay fallback for pid {pid}: {error}");
                set_game_overlay_debug(
                    _app,
                    format!("native overlay unavailable; effective backend={effective_backend}"),
                );
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let pid = child.id();
        let mut native_injected = false;
        let mut native_error: Option<String> = None;

        if native_requested && game_overlay_config.general.enabled {
            // The proxy `version.dll` was staged before spawn; Wine's PE loader
            // loads it at process start. There is nothing to inject here, so
            // the staging result drives the pending/readiness handshake below.
            match &native_dll_path {
                Some(dll_path) => {
                    native_injected = true;
                    set_game_overlay_debug(
                        _app,
                        format!(
                            "native HQ overlay proxy staged as version.dll for pid {pid} ({})",
                            dll_path.display()
                        ),
                    );
                }
                None => {
                    native_error = Some(
                        "Native HQ overlay proxy could not be staged as version.dll".to_string(),
                    );
                }
            }
        }

        let overlay_state = _app.state::<GameOverlayState>();
        let transition_guard = overlay_state
            .native_transition_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if native_injected {
            // The Wine PE loader loads version.dll at process start. Windows
            // named-event handles cannot be opened by this native Linux
            // launcher, so there is no cross-process Ready handshake to move a
            // staged overlay out of `pending`. Treat successful pre-spawn
            // staging as the activation boundary: the proxy is loaded before
            // the game creates its first swapchain and the in-process overlay
            // owns its own initialization/recovery from that point on.
            set_game_overlay_backend_runtime(
                _app,
                requested_backend,
                "native",
                pid,
                true,
                native_dll_path.as_deref(),
                None,
            );
            set_game_overlay_debug(
                _app,
                format!("native HQ overlay activated through Wine proxy for pid {pid}"),
            );
            suspend_game_overlay_shortcut_for_native(_app);
            drop(transition_guard);
        } else {
            let effective_backend =
                if !game_overlay_config.general.enabled || requested_backend == GameOverlayBackend::Off
                {
                    "off"
                } else if requested_backend.allows_legacy_fallback() {
                    "legacy"
                } else {
                    "off"
                };
            set_game_overlay_backend_runtime(
                _app,
                requested_backend,
                effective_backend,
                0,
                false,
                None,
                native_error.clone().or_else(|| {
                    if native_requested {
                        Some(
                            "Native HQ overlay injection is not available on this platform; using fallback backend"
                                .to_string(),
                        )
                    } else {
                        None
                    }
                }),
            );
            drop(transition_guard);
            if let Some(error) = native_error {
                log::warn!("Native HQ overlay Wine injection failed for pid {pid}: {error}");
                set_game_overlay_debug(
                    _app,
                    format!(
                        "native overlay unavailable ({error}); effective backend={effective_backend}"
                    ),
                );
            }
            if effective_backend == "legacy" {
                show_game_overlay(_app);
            }
        }
    }

    Ok(child)
}

/// Temporarily renames a proxy DLL (e.g. `winhttp.dll`, `version.dll`) out of
/// the game directory so a Vanilla Run starts without the associated mod or
/// overlay. The file is restored on drop.
struct VanillaProxyDllGuard {
    dll_name: &'static str,
    original: std::path::PathBuf,
    hidden: std::path::PathBuf,
    renamed: bool,
}

impl VanillaProxyDllGuard {
    const WINHTTP: &'static str = "winhttp.dll";
    const VERSION: &'static str = "version.dll";

    fn disabled_suffix() -> &'static str {
        ".old"
    }

    fn restore_stale(version_dir: &std::path::Path, dll_name: &str) -> Result<(), String> {
        let original = version_dir.join(dll_name);
        let hidden = version_dir.join(format!("{dll_name}{}", Self::disabled_suffix()));
        if !original.exists() && hidden.exists() {
            std::fs::rename(&hidden, &original).map_err(|e| {
                format!(
                    "failed to restore stale disabled {dll_name} backup {}: {e}",
                    hidden.to_string_lossy()
                )
            })?;
        }
        Ok(())
    }

    fn hide(version_dir: &std::path::Path, dll_name: &'static str) -> Result<Self, String> {
        let original = version_dir.join(dll_name);
        let hidden = version_dir.join(format!("{dll_name}{}", Self::disabled_suffix()));

        // Recover a backup left behind if the launcher was terminated during a
        // previous vanilla launch.
        Self::restore_stale(version_dir, dll_name)?;

        if original.exists() && hidden.exists() {
            return Err(format!(
                "cannot change proxy DLL availability because both {} and {} exist",
                original.to_string_lossy(),
                hidden.to_string_lossy()
            ));
        }

        let renamed = original.exists();
        if renamed {
            std::fs::rename(&original, &hidden).map_err(|e| {
                format!(
                    "failed to disable {dll_name} by renaming {}: {e}",
                    original.to_string_lossy()
                )
            })?;
        }

        Ok(Self {
            dll_name,
            original,
            hidden,
            renamed,
        })
    }

    fn restore(&mut self) -> Result<(), String> {
        if !self.renamed {
            return Ok(());
        }
        std::fs::rename(&self.hidden, &self.original).map_err(|e| {
            format!(
                "the game started, but {} could not be restored from {}: {e}",
                self.dll_name,
                self.hidden.to_string_lossy()
            )
        })?;
        self.renamed = false;
        Ok(())
    }
}

impl Drop for VanillaProxyDllGuard {
    fn drop(&mut self) {
        if let Err(e) = self.restore() {
            log::error!("Failed to restore {} after game exit: {e}", self.dll_name);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn native_overlay_proxy_enabled_for_launch(app: &tauri::AppHandle) -> Result<bool, String> {
    let config = read_game_overlay_config(app)?;
    Ok(config.general.enabled && config.general.backend.requests_native())
}

#[cfg(target_os = "macos")]
fn native_overlay_proxy_enabled_for_launch(_app: &tauri::AppHandle) -> Result<bool, String> {
    Ok(false)
}

fn prepare_native_overlay_proxy_for_launch(
    version_dir: &std::path::Path,
    enabled: bool,
) -> Result<Option<VanillaProxyDllGuard>, String> {
    if enabled {
        VanillaProxyDllGuard::restore_stale(version_dir, VanillaProxyDllGuard::VERSION)?;
        Ok(None)
    } else {
        VanillaProxyDllGuard::hide(version_dir, VanillaProxyDllGuard::VERSION).map(Some)
    }
}

fn restore_stale_vanilla_winhttp_backups(app: &tauri::AppHandle) -> Result<(), String> {
    let versions = storage::versions_dir(app)?;
    let Ok(entries) = std::fs::read_dir(versions) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            VanillaProxyDllGuard::restore_stale(&path, VanillaProxyDllGuard::WINHTTP)?;
            VanillaProxyDllGuard::restore_stale(&path, VanillaProxyDllGuard::VERSION)?;
        }
    }
    Ok(())
}

#[tauri::command]
fn get_steam_overlay_config(app: tauri::AppHandle) -> Result<SteamOverlayConfigDto, String> {
    Ok(read_steam_overlay_config(&app)?.into_dto())
}

#[tauri::command]
fn set_steam_overlay_config(
    app: tauri::AppHandle,
    enabled: bool,
    steam_path: Option<String>,
) -> Result<SteamOverlayConfigDto, String> {
    let normalized_path = steam_path
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(path) = normalized_path.as_deref() {
        let candidate = std::path::Path::new(path);
        if !candidate.exists() {
            return Err(format!(
                "Steam path does not exist: {}",
                candidate.to_string_lossy()
            ));
        }
    }

    let cfg = SteamOverlayConfig {
        enabled,
        steam_path: normalized_path,
    };
    write_steam_overlay_config(&app, &cfg)?;
    Ok(cfg.into_dto())
}

#[tauri::command]
fn pick_steam_overlay_path(initial_path: Option<String>) -> Result<Option<String>, String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(path) = initial_path
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        let candidate = std::path::PathBuf::from(&path);
        if candidate.exists() {
            dialog = dialog.set_directory(candidate);
        }
    }

    Ok(dialog
        .pick_folder()
        .map(|path| path.to_string_lossy().to_string()))
}

#[tauri::command]
fn get_game_overlay_config(app: tauri::AppHandle) -> Result<GameOverlayConfig, String> {
    let cfg = read_game_overlay_config(&app)?;
    sync_game_overlay_runtime_state(&app, &cfg);
    Ok(cfg)
}

#[tauri::command]
fn get_game_overlay_modules(app: tauri::AppHandle) -> Result<Vec<GameOverlayModuleDto>, String> {
    read_game_overlay_modules(&app)
}

#[tauri::command]
fn get_game_overlay_debug_status(
    state: State<'_, GameOverlayState>,
) -> Result<GameOverlayDebugStatus, String> {
    Ok(game_overlay_debug_status(&state))
}

#[tauri::command]
fn get_stream_overlays_data(
    app: tauri::AppHandle,
) -> Result<Option<discord_presence::StreamOverlaysEnvelope>, String> {
    if !read_game_overlay_config(&app)?
        .general
        .use_stream_overlays_api
    {
        return Ok(None);
    }
    Ok(discord_presence::receive_stream_overlays_data())
}

#[tauri::command]
fn get_stream_overlays_ws_url(app: tauri::AppHandle) -> Result<Option<String>, String> {
    if !read_game_overlay_config(&app)?
        .general
        .use_stream_overlays_api
    {
        return Ok(None);
    }
    Ok(Some(discord_presence::stream_overlays_ws_url()))
}

#[tauri::command]
fn report_game_overlay_frontend_ready(app: tauri::AppHandle) -> Result<(), String> {
    set_game_overlay_debug(&app, "frontend ready");
    Ok(())
}

#[tauri::command]
fn report_game_overlay_frontend_info(app: tauri::AppHandle, message: String) -> Result<(), String> {
    set_game_overlay_debug(&app, format!("frontend info: {message}"));
    Ok(())
}

#[tauri::command]
fn report_game_overlay_frontend_error(
    app: tauri::AppHandle,
    message: String,
) -> Result<(), String> {
    set_game_overlay_error(&app, format!("frontend error: {message}"));
    Ok(())
}

#[tauri::command]
fn set_game_overlay_config(
    app: tauri::AppHandle,
    mut config: GameOverlayConfig,
) -> Result<GameOverlayConfig, String> {
    #[cfg(target_os = "windows")]
    let native_transition_state = app.state::<GameOverlayState>();
    #[cfg(target_os = "windows")]
    let native_transition_guard = native_transition_state
        .native_transition_lock
        .lock()
        .map_err(|_| "native overlay transition lock poisoned".to_string())?;

    // Serialize the full read/write/sync transaction with launch readiness and
    // injection-result decisions. This makes the persisted config the single
    // source of truth even when settings are changed while a game is launching.
    let current_cfg = read_game_overlay_config(&app)?;
    if current_cfg.general.obs_capture_armed {
        config.general.obs_capture_armed = true;
    }
    let cfg = sanitize_game_overlay_config(config);

    #[cfg(target_os = "windows")]
    {
        let state = &native_transition_state;
        let pid = state.native_pid.load(Ordering::Relaxed);
        let native_ready = state.native_ready.load(Ordering::Relaxed);
        let native_pending = state
            .effective_backend
            .lock()
            .map(|backend| backend.as_str() == "pending")
            .unwrap_or(false);
        let keep_native = cfg.general.enabled && cfg.general.backend.requests_native();
        let transitioning_away = current_cfg.general.enabled
            && current_cfg.general.backend.requests_native()
            && !keep_native;
        let active_native_transition = pid != 0 && (native_ready || native_pending);
        if !keep_native && (transitioning_away || active_native_transition) {
            // Invalidate an in-flight Ready decision before signalling the
            // DLL. The waiter must never promote a native renderer after this
            // settings transition has started.
            state.native_transition_epoch.fetch_add(1, Ordering::AcqRel);
            if active_native_transition {
                signal_native_overlay_event("Disable", pid).map_err(|error| {
                    format!(
                        "Could not switch away from the active native overlay without risking a double overlay: {error}"
                    )
                })?;
                state.native_ready.store(false, Ordering::Relaxed);
                if let Ok(mut effective) = state.effective_backend.lock() {
                    *effective =
                        if cfg.general.enabled && cfg.general.backend.allows_legacy_fallback() {
                            "legacy".to_string()
                        } else {
                            "off".to_string()
                        };
                }
                if let Ok(mut error) = state.native_error.lock() {
                    *error = Some(
                        "Native overlay disabled by settings; relaunch to enable it again"
                            .to_string(),
                    );
                }
            }
        }
    }

    write_game_overlay_config(&app, &cfg)?;
    sync_game_overlay_runtime_state(&app, &cfg);
    #[cfg(target_os = "windows")]
    drop(native_transition_guard);
    #[cfg(target_os = "windows")]
    start_native_overlay_process_monitor(&app);
    if !cfg.general.enabled {
        app.state::<GameOverlayState>()
            .preview_mode
            .store(false, Ordering::Relaxed);
        request_hide_game_overlay_window(&app, true);
    } else {
        start_game_overlay_monitor(&app);
        if cfg.general.use_stream_overlays_api {
            start_stream_overlays_monitor(&app);
        }
    }
    register_game_overlay_shortcut(&app);
    let _ = app.emit("overlay://config-changed", cfg.clone());
    Ok(cfg)
}

#[tauri::command]
fn open_obs_overlay_window(
    app: tauri::AppHandle,
    state: State<'_, GameOverlayState>,
) -> Result<GameOverlayConfig, String> {
    let current_cfg = read_game_overlay_config(&app)?;
    if !current_cfg.general.enabled {
        request_hide_game_overlay_window(&app, true);
        set_game_overlay_debug(
            &app,
            "OBS selector ignored because HQLC overlay is disabled",
        );
        return Ok(current_cfg);
    }
    let owned_preview = !state.preview_mode.load(Ordering::Relaxed)
        && !state.window_visible.load(Ordering::Relaxed);
    let cfg = set_game_overlay_obs_capture_armed(&app, true)?;
    state
        .obs_capture_owned_preview
        .store(owned_preview, Ordering::Relaxed);
    state.preview_mode.store(true, Ordering::Relaxed);
    // OBS preview is an explicit legacy-only action and is allowed even while
    // the in-game effective backend is native.
    state.overlay_enabled.store(true, Ordering::Relaxed);
    state.controls_open.store(false, Ordering::Relaxed);
    let _ = app.emit_to(
        GAME_OVERLAY_WINDOW_LABEL,
        "overlay://controls-open-changed",
        false,
    );
    start_game_overlay_monitor(&app);
    let app_handle = app.clone();
    #[cfg(not(target_os = "windows"))]
    request_game_overlay_ui_task(&app_handle, "open OBS overlay window", move |app| {
        open_obs_overlay_window_inner(app)
    });

    #[cfg(target_os = "windows")]
    tauri::async_runtime::spawn(async move {
        if let Err(e) = open_obs_overlay_window_inner(&app_handle) {
            set_game_overlay_error(
                &app_handle,
                format!("OBS overlay capture window failed: {e}"),
            );
        }
    });
    set_game_overlay_debug(
        &app,
        "OBS overlay capture window requested after overlay only preview",
    );
    Ok(cfg)
}

#[tauri::command]
fn close_obs_overlay_window_if_owned(app: tauri::AppHandle) -> Result<bool, String> {
    let state = app.state::<GameOverlayState>();
    if !state
        .obs_capture_owned_preview
        .swap(false, Ordering::Relaxed)
    {
        set_game_overlay_debug(
            &app,
            "settings OBS selector close skipped; overlay was already active",
        );
        return Ok(false);
    }
    state.preview_mode.store(false, Ordering::Relaxed);
    let restore_legacy = state
        .effective_backend
        .lock()
        .map(|backend| backend.as_str() == "legacy")
        .unwrap_or(false);
    state
        .overlay_enabled
        .store(restore_legacy, Ordering::Relaxed);
    state.controls_open.store(false, Ordering::Relaxed);
    state.window_visible.store(false, Ordering::Relaxed);
    if let Ok(mut last_rect) = state.last_window_rect.lock() {
        *last_rect = None;
    }
    request_hide_game_overlay_window(&app, true);
    let _ = app.emit_to(
        GAME_OVERLAY_WINDOW_LABEL,
        "overlay://controls-open-changed",
        false,
    );
    set_game_overlay_debug(&app, "settings-owned OBS selector overlay closed");
    Ok(true)
}

fn open_obs_overlay_window_inner(app: &tauri::AppHandle) -> Result<(), String> {
    let window = ensure_game_overlay_window(app)?;
    apply_game_overlay_selector_window_style(&window)?;

    #[cfg(target_os = "windows")]
    if let Some((_pid, rect)) = foreground_lethal_company_window() {
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        let _ = window.set_fullscreen(false);
        let _ = window.set_size(tauri::PhysicalSize::new(width, height));
        let _ = window.set_position(tauri::PhysicalPosition::new(rect.left, rect.top));
    } else {
        let _ = window.set_fullscreen(false);
        let _ = window.set_size(tauri::PhysicalSize::new(1280, 720));
        let _ = window.set_position(tauri::PhysicalPosition::new(96, 96));
    }

    let _ = window.set_title(GAME_OVERLAY_WINDOW_TITLE);
    let _ = window.set_always_on_top(false);
    apply_game_overlay_interaction(&window, false)?;
    window.show().map_err(|e| e.to_string())?;
    set_game_overlay_debug(app, "game overlay selector window opened for OBS capture");
    Ok(())
}

#[tauri::command]
fn close_obs_overlay_window(app: tauri::AppHandle) -> Result<bool, String> {
    let state = app.state::<GameOverlayState>();
    state
        .obs_capture_owned_preview
        .store(false, Ordering::Relaxed);
    state.preview_mode.store(false, Ordering::Relaxed);
    let restore_legacy = state
        .effective_backend
        .lock()
        .map(|backend| backend.as_str() == "legacy")
        .unwrap_or(false);
    state
        .overlay_enabled
        .store(restore_legacy, Ordering::Relaxed);
    state.controls_open.store(false, Ordering::Relaxed);
    state.window_visible.store(false, Ordering::Relaxed);
    if let Ok(mut last_rect) = state.last_window_rect.lock() {
        *last_rect = None;
    }
    request_hide_game_overlay_window(&app, true);
    let _ = app.emit_to(
        GAME_OVERLAY_WINDOW_LABEL,
        "overlay://controls-open-changed",
        false,
    );
    set_game_overlay_debug(
        &app,
        "game overlay selector hidden; OBS capture remains armed",
    );
    Ok(true)
}

#[tauri::command]
fn open_game_overlay_modules_folder(app: tauri::AppHandle) -> Result<bool, String> {
    ensure_default_game_overlay_modules(&app)?;
    let dir = game_overlay_module_dir(&app)?;
    open_folder_path(&dir)?;
    Ok(true)
}

#[tauri::command]
fn set_game_overlay_controls_open(
    app: tauri::AppHandle,
    state: State<'_, GameOverlayState>,
    open: bool,
) -> Result<bool, String> {
    set_game_overlay_controls_open_inner(&app, &state, open)
}

#[tauri::command]
fn suspend_game_overlay_controls_for_focus_loss(
    app: tauri::AppHandle,
    state: State<'_, GameOverlayState>,
) -> Result<bool, String> {
    suspend_game_overlay_controls_for_focus_loss_inner(&app, &state)
}

#[tauri::command]
fn set_game_overlay_file_dialog_active(
    state: State<'_, GameOverlayState>,
    active: bool,
) -> Result<bool, String> {
    state.file_dialog_active.store(active, Ordering::Relaxed);
    Ok(active)
}

#[tauri::command]
fn set_game_overlay_input_shortcuts(
    app: tauri::AppHandle,
    state: State<'_, GameOverlayState>,
    shortcuts: Vec<String>,
) -> Result<bool, String> {
    let overlay_key = read_game_overlay_config(&app)
        .map(|cfg| cfg.general.overlay_key)
        .unwrap_or_else(|_| "Insert".to_string());
    let next: HashSet<String> = shortcuts
        .into_iter()
        .map(|shortcut| sanitize_overlay_key(&shortcut))
        .filter(|shortcut| !shortcut.is_empty())
        .filter(|shortcut| !shortcut.eq_ignore_ascii_case(&overlay_key))
        .collect();

    #[cfg(target_os = "windows")]
    {
        let mut registered = state.registered_overlay_input_shortcuts.lock().unwrap();
        *registered = next.clone();
        state
            .overlay_input_down_shortcuts
            .lock()
            .unwrap()
            .retain(|shortcut| next.contains(shortcut));
        start_game_overlay_input_monitor(&app);
        return Ok(true);
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut registered = state.registered_overlay_input_shortcuts.lock().unwrap();
        let previous = registered.clone();

        for shortcut in previous.difference(&next) {
            let parsed = overlay_shortcuts_for_key(shortcut);
            if !parsed.is_empty() {
                if let Err(e) = app.global_shortcut().unregister_multiple(parsed) {
                    log::warn!("Failed to unregister overlay input shortcut {shortcut}: {e}");
                }
            }
        }

        for shortcut in next.difference(&previous) {
            let parsed = overlay_shortcuts_for_key(shortcut);
            if parsed.is_empty() {
                log::warn!("Unsupported overlay input shortcut: {shortcut}");
                continue;
            }
            let shortcut_for_handler = shortcut.clone();
            if let Err(e) =
                app.global_shortcut()
                    .on_shortcuts(parsed, move |app, _shortcut, event| {
                        emit_game_overlay_input_shortcut(
                            app,
                            &shortcut_for_handler,
                            event.state,
                            "module-key",
                        );
                    })
            {
                log::warn!("Failed to register overlay input shortcut {shortcut}: {e}");
            }
        }

        *registered = next;
        Ok(true)
    }
}

#[tauri::command]
fn show_game_overlay_end_summary(
    app: tauri::AppHandle,
    mut payload: GameOverlayEndSummaryPayload,
) -> Result<bool, String> {
    if !app
        .state::<GameOverlayState>()
        .overlay_enabled
        .load(Ordering::Relaxed)
    {
        return Ok(false);
    }
    if payload.duration_ms.is_none() {
        payload.duration_ms = Some(
            read_game_overlay_config(&app)?
                .general
                .end_summary_duration_ms,
        );
    }
    #[cfg(not(target_os = "windows"))]
    {
        request_game_overlay_ui_task(&app, "show overlay end summary", move |app| {
            let window = ensure_game_overlay_window(app)?;
            window.show().map_err(|e| e.to_string())?;
            window.set_always_on_top(true).map_err(|e| e.to_string())?;
            force_game_overlay_topmost(&window)?;
            apply_game_overlay_interaction(&window, false)?;
            app.state::<GameOverlayState>()
                .window_visible
                .store(true, Ordering::Relaxed);
            set_game_overlay_frontend_active(app, true);
            app.emit("overlay://show-end-summary", payload)
                .map_err(|e| e.to_string())?;
            Ok(())
        });
        return Ok(true);
    }

    #[cfg(target_os = "windows")]
    {
        let window = ensure_game_overlay_window(&app)?;
        window.show().map_err(|e| e.to_string())?;
        window.set_always_on_top(true).map_err(|e| e.to_string())?;
        force_game_overlay_topmost(&window)?;
        apply_game_overlay_interaction(&window, false)?;
        app.emit("overlay://show-end-summary", payload)
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[tauri::command]
async fn launch_game(
    app: tauri::AppHandle,
    version: u32,
    event_id: Option<String>,
    launch_options: Option<Vec<String>>,
    launch_command_template: Option<String>,
    allow_multiple: Option<bool>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
    state: State<'_, GameState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<u32, String> {
    wait_for_prepare_to_finish(&prepare_state, version, std::time::Duration::from_secs(30))?;
    restore_hq_shared_pins(&app, version, "hq", None).await?;
    #[cfg(target_os = "macos")]
    macos_runtime::prepare_launch(&app).await?;
    let has_event = event_id.as_deref().is_some_and(|id| !id.trim().is_empty());
    let event_id_for_cfg = event_id.as_deref().unwrap_or_default().trim().to_string();
    let event_forced_ids = event_forced_enabled_mods_for_launch(&app, version, event_id).await?;
    let (dir, exe_path, exe_dir) = resolve_game_launch_paths(&app, version)?;
    if has_event {
        ensure_event_vlog_cfg(&app, version, &event_id_for_cfg)?;
    }

    let mut forced_disabled_ids = practice_mode_mod_ids(None).await?;
    forced_disabled_ids.extend(run_mode_tagged_mod_ids(&app, version, None).await?);
    forced_disabled_ids.push(if has_event {
        base_vlog_mod_id()
    } else {
        event_vlog_mod_id()
    });

    // Non-practice launch: mode-required disabled mods win over the saved disabled list.
    let _ = apply_effective_mod_states_for_version(
        &app,
        version,
        &forced_disabled_ids,
        &event_forced_ids,
    );
    // For HQoL specifically, also ensure `.old` matches disablemod.json on normal runs.
    let _ = sync_hqol_with_disablemod_for_version(&app, version);
    let _ = sync_vlog_with_disablemod_for_version(&app, version);
    let _ = restore_hqol_wesley_dont_store_backup_if_present(&app);
    let _ = ensure_reverb_trigger_fix_cfg(&app, version);
    wait_for_mod_file_renames_to_settle();

    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    let use_native_overlay_proxy = native_overlay_proxy_enabled_for_launch(&app)?;
    ensure_launch_compatible_with_active_games(&app, &state, version, !use_native_overlay_proxy)?;
    if !allow_multiple.unwrap_or(false) {
        ensure_game_not_running(&app, &state)?;
    }

    let launch_options = launch_options.unwrap_or_default();
    let launch_command_template_for_state = launch_command_template.clone();
    let non_native_overlay_proxy_guard =
        prepare_native_overlay_proxy_for_launch(&dir, use_native_overlay_proxy)?;
    let lcstats_enabled = is_lcstats_enabled(&app)?;
    let child = spawn_game_process(
        &app,
        &dir,
        &exe_path,
        &exe_dir,
        &launch_options,
        launch_command_template.as_deref(),
        true,
    )?;
    let pid = child.id();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    guard.push(ActiveGame {
        id,
        child,
        version,
        lcstats_enabled,
        mode_label: "HQ".to_string(),
        launch_options,
        launch_command_template: launch_command_template_for_state,
        _vanilla_proxy_dll_guards: None,
        _non_native_overlay_proxy_guard: non_native_overlay_proxy_guard,
    });
    lcstats_autosheet::start_for_launch(app.clone(), lcstats_enabled, &lcstats_state);
    show_game_overlay(&app);
    Ok(pid)
}

#[tauri::command]
async fn launch_game_vanilla(
    app: tauri::AppHandle,
    version: u32,
    launch_options: Option<Vec<String>>,
    launch_command_template: Option<String>,
    allow_multiple: Option<bool>,
    state: State<'_, GameState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<u32, String> {
    wait_for_prepare_to_finish(&prepare_state, version, std::time::Duration::from_secs(30))?;
    #[cfg(target_os = "macos")]
    macos_runtime::prepare_launch(&app).await?;
    let (dir, exe_path, exe_dir) = resolve_game_launch_paths(&app, version)?;

    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    ensure_launch_compatible_with_active_games(&app, &state, version, true)?;
    if !allow_multiple.unwrap_or(false) {
        ensure_game_not_running(&app, &state)?;
    }

    let launch_options = launch_options.unwrap_or_default();
    let launch_command_template_for_state = launch_command_template.clone();
    // Vanilla Run must hide both BepInEx (winhttp.dll) and the HQ overlay
    // (version.dll) proxy DLLs so neither loads in the unmodded game.
    let winhttp_guard = VanillaProxyDllGuard::hide(&dir, VanillaProxyDllGuard::WINHTTP)?;
    let version_guard = VanillaProxyDllGuard::hide(&dir, VanillaProxyDllGuard::VERSION)?;
    let child = spawn_game_process(
        &app,
        &dir,
        &exe_path,
        &exe_dir,
        &launch_options,
        launch_command_template.as_deref(),
        false,
    )?;
    let pid = child.id();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    guard.push(ActiveGame {
        id,
        child,
        version,
        lcstats_enabled: false,
        mode_label: "Vanilla".to_string(),
        launch_options,
        launch_command_template: launch_command_template_for_state,
        // The guards restore winhttp.dll and version.dll when this active game
        // is removed (dropped).
        _vanilla_proxy_dll_guards: Some(vec![winhttp_guard, version_guard]),
        _non_native_overlay_proxy_guard: None,
    });
    show_game_overlay(&app);
    Ok(pid)
}

#[tauri::command]
async fn launch_game_practice(
    app: tauri::AppHandle,
    version: u32,
    launch_options: Option<Vec<String>>,
    launch_command_template: Option<String>,
    allow_multiple: Option<bool>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
    state: State<'_, GameState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<u32, String> {
    wait_for_prepare_to_finish(&prepare_state, version, std::time::Duration::from_secs(30))?;
    restore_hq_shared_pins(&app, version, "practice", None).await?;
    #[cfg(target_os = "macos")]
    macos_runtime::prepare_launch(&app).await?;
    clear_event_mods_for_version(&app, version)?;
    let (dir, exe_path, exe_dir) = resolve_game_launch_paths(&app, version)?;

    // Practice run: install + enable practice mods (compatible with this game version).
    let practice_ids = prepare_practice_mods_for_version(&app, version, None).await?;
    let mut forced_disabled_ids = practice_mode_forced_disabled_ids(None).await?;
    forced_disabled_ids.extend(run_mode_tagged_mod_ids(&app, version, None).await?);
    let mut forced_enabled_ids = practice_ids.clone();
    forced_enabled_ids.extend(practice_mode_forced_enabled_ids());

    // Practice mode state wins over the saved disabled list on launch.
    let _ = apply_effective_mod_states_for_version(
        &app,
        version,
        &forced_disabled_ids,
        &forced_enabled_ids,
    );
    if let Ok(plugins) = plugins_dir(&app, version) {
        let _ = sync_practice_locked_mods_for_version(&plugins);
    }
    let _ = restore_hqol_wesley_dont_store_backup_if_present(&app);
    wait_for_mod_file_renames_to_settle();

    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    let use_native_overlay_proxy = native_overlay_proxy_enabled_for_launch(&app)?;
    ensure_launch_compatible_with_active_games(&app, &state, version, !use_native_overlay_proxy)?;
    if !allow_multiple.unwrap_or(false) {
        ensure_game_not_running(&app, &state)?;
    }

    let launch_options = launch_options.unwrap_or_default();
    let launch_command_template_for_state = launch_command_template.clone();
    let non_native_overlay_proxy_guard =
        prepare_native_overlay_proxy_for_launch(&dir, use_native_overlay_proxy)?;
    let lcstats_enabled = is_lcstats_enabled(&app)?;
    let child = spawn_game_process(
        &app,
        &dir,
        &exe_path,
        &exe_dir,
        &launch_options,
        launch_command_template.as_deref(),
        true,
    )?;
    let pid = child.id();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    guard.push(ActiveGame {
        id,
        child,
        version,
        lcstats_enabled,
        mode_label: "Practice".to_string(),
        launch_options,
        launch_command_template: launch_command_template_for_state,
        _vanilla_proxy_dll_guards: None,
        _non_native_overlay_proxy_guard: non_native_overlay_proxy_guard,
    });
    lcstats_autosheet::start_for_launch(app.clone(), lcstats_enabled, &lcstats_state);
    show_game_overlay(&app);
    Ok(pid)
}

#[tauri::command]
async fn launch_game_preset(
    app: tauri::AppHandle,
    version: u32,
    preset: String,
    practice: bool,
    event_id: Option<String>,
    launch_options: Option<Vec<String>>,
    launch_command_template: Option<String>,
    allow_multiple: Option<bool>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
    state: State<'_, GameState>,
    prepare_state: State<'_, PrepareState>,
) -> Result<u32, String> {
    wait_for_prepare_to_finish(&prepare_state, version, std::time::Duration::from_secs(30))?;
    #[cfg(target_os = "macos")]
    macos_runtime::prepare_launch(&app).await?;
    let has_event = event_id.as_deref().is_some_and(|id| !id.trim().is_empty());
    let event_id_for_cfg = event_id.as_deref().unwrap_or_default().trim().to_string();
    let event_forced_ids = event_forced_enabled_mods_for_launch(&app, version, event_id).await?;
    // Normalize preset and map to manifest tags.
    let tags = preset_tags_for_name(&preset);

    let (dir, exe_path, exe_dir) = resolve_game_launch_paths(&app, version)?;
    if preset.eq_ignore_ascii_case("diomedes") {
        return Err("The Diomedes preset is no longer available. Select HQ instead.".into());
    } else {
        let restore_mode = if practice { format!("{preset}_practice") } else { preset.clone() };
        restore_hq_shared_pins(&app, version, &restore_mode, None).await?;
        let practice_ids = if practice {
            // Practice run: install + enable practice mods (compatible with this game version).
            prepare_practice_mods_for_version(&app, version, None).await?
        } else {
            vec![]
        };

        // Install preset-tagged mods additively (no overwrite).
        // For practice runs, install these AFTER practice mods so preset-specific pins can win.
        // (Practice list has its own pinning, e.g. for LethalNetworkAPI.)
        let preset_ids =
            prepare_tagged_mods_for_version(&app, version, &tags, "Preset Mods", None).await?;
        let lcf_run = is_lcf_preset(&preset);
        let lcf_ids = if lcf_run {
            prepare_lcf_mods_for_version(&app, version, None).await?
        } else {
            vec![]
        };
        // Ensure preset mods are enabled for this run (even if they overlap practice-disable rules).
        // For practice runs we can apply immediately; for non-practice runs we must apply after
        // `ensure_practice_mods_disabled_for_version` which rewrites disablemod.json.
        if practice {
            let _ = force_enable_mods_for_version(&app, version, &preset_ids);
        }

        if has_event {
            ensure_event_vlog_cfg(&app, version, &event_id_for_cfg)?;
        }

        if !practice {
            // Non-practice run: force-disable practice mods.
            ensure_practice_mods_disabled_for_version(&app, version, None).await?;
            // Re-enable preset mods for this run (Wesley includes LethalNetworkAPI which is otherwise forced off).
            let _ = force_enable_mods_for_version(&app, version, &preset_ids);
        }

        let mut tagged_disabled_ids = run_mode_tagged_mod_ids(&app, version, None).await?;
        allow_eclipsed_hq_optional_mods(&preset, &mut tagged_disabled_ids);
        if lcf_run {
            tagged_disabled_ids.extend(lcf_forced_disabled_ids(None).await?);
        }
        let mut forced_enabled_ids = preset_ids.clone();
        forced_enabled_ids.extend(lcf_ids);
        forced_enabled_ids.extend(practice_ids.clone());
        forced_enabled_ids.extend(event_forced_ids);
        if practice {
            forced_enabled_ids.extend(practice_mode_forced_enabled_ids());
        }
        let forced_disabled_ids = if practice {
            let mut ids = practice_mode_forced_disabled_ids(None).await?;
            ids.extend(tagged_disabled_ids);
            ids
        } else {
            let mut ids = practice_mode_mod_ids(None).await?;
            ids.extend(tagged_disabled_ids);
            ids.push(if has_event {
                base_vlog_mod_id()
            } else {
                event_vlog_mod_id()
            });
            ids
        };

        // Mode-required state must win over the saved disabled list at launch time too.
        let _ = apply_effective_mod_states_for_version(
            &app,
            version,
            &forced_disabled_ids,
            &forced_enabled_ids,
        );
        if practice {
            if let Ok(plugins) = plugins_dir(&app, version) {
                let _ = sync_practice_locked_mods_for_version(&plugins);
            }
        } else if !lcf_run {
            // For HQoL specifically, also ensure `.old` matches disablemod.json on normal runs.
            // LCF runs force HQoL/VLog off, so they must not be re-synced from disablemod.json.
            let _ = sync_hqol_with_disablemod_for_version(&app, version);
            let _ = sync_vlog_with_disablemod_for_version(&app, version);
        }
        let _ = ensure_reverb_trigger_fix_cfg(&app, version);
        if is_wesley_base_run(&tags, practice) {
            apply_wesley_hqol_dont_store_override(&app, version)?;
        } else {
            let _ = restore_hqol_wesley_dont_store_backup_if_present(&app);
        }
        if tags.iter().any(|t| t.eq_ignore_ascii_case("wesley")) {
            let lock_moons = !practice && !tags.iter().any(|t| t.eq_ignore_ascii_case("smhq"));
            let _ = ensure_wesley_moonscripts_cfg(&app, version, lock_moons);
        }
    }
    wait_for_mod_file_renames_to_settle();

    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    let use_native_overlay_proxy = native_overlay_proxy_enabled_for_launch(&app)?;
    ensure_launch_compatible_with_active_games(&app, &state, version, !use_native_overlay_proxy)?;
    if !allow_multiple.unwrap_or(false) {
        ensure_game_not_running(&app, &state)?;
    }

    let launch_options = launch_options.unwrap_or_default();
    let launch_command_template_for_state = launch_command_template.clone();
    let non_native_overlay_proxy_guard =
        prepare_native_overlay_proxy_for_launch(&dir, use_native_overlay_proxy)?;
    let lcstats_enabled = is_lcstats_enabled(&app)?;
    let child = spawn_game_process(
        &app,
        &dir,
        &exe_path,
        &exe_dir,
        &launch_options,
        launch_command_template.as_deref(),
        true,
    )?;
    let pid = child.id();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    let mode_label = if practice {
        format!("{preset} Practice")
    } else {
        preset.clone()
    };
    guard.push(ActiveGame {
        id,
        child,
        version,
        lcstats_enabled,
        mode_label,
        launch_options,
        launch_command_template: launch_command_template_for_state,
        _vanilla_proxy_dll_guards: None,
        _non_native_overlay_proxy_guard: non_native_overlay_proxy_guard,
    });
    lcstats_autosheet::start_for_launch(app.clone(), lcstats_enabled, &lcstats_state);
    show_game_overlay(&app);
    Ok(pid)
}

async fn prepare_preset_for_version(
    app: &tauri::AppHandle,
    version: u32,
    preset: &str,
    practice: bool,
    cancel: Arc<AtomicBool>,
) -> Result<bool, String> {
    if preset.eq_ignore_ascii_case("diomedes") {
        return Err("The Diomedes preset is no longer available. Select HQ instead.".into());
    }
    let restore_mode = if practice && preset.eq_ignore_ascii_case("hq") { "practice".into() } else if practice { format!("{preset}_practice") } else { preset.to_string() };
    restore_hq_shared_pins(app, version, &restore_mode, Some(cancel.clone())).await?;
    let tags = preset_tags_for_name(preset);

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    // Wesley and Classic Moons presets: ensure companion configs exist during prepare.
    if tags.iter().any(|t| t.eq_ignore_ascii_case("wesley")) {
        let _ = ensure_weather_registry_cfg(app, version);
        let lock_moons = !practice && !tags.iter().any(|t| t.eq_ignore_ascii_case("smhq"));
        let _ = ensure_wesley_moonscripts_cfg(app, version, lock_moons);
    }
    if tags
        .iter()
        .any(|t| t.eq_ignore_ascii_case("wesley") || t.eq_ignore_ascii_case("c.moons"))
    {
        let _ = ensure_reverb_trigger_fix_cfg(app, version);
    }

    let practice_ids = if practice {
        prepare_practice_mods_for_version(app, version, Some(cancel.clone())).await?
    } else {
        vec![]
    };

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    let preset_ids =
        prepare_tagged_mods_for_version(app, version, &tags, "Preset Mods", Some(cancel.clone()))
            .await?;

    let lcf_run = is_lcf_preset(preset);
    let lcf_ids = if lcf_run {
        prepare_lcf_mods_for_version(app, version, Some(cancel.clone())).await?
    } else {
        vec![]
    };

    let mod_files_detail = describe_mode_file_changes(practice, &tags);
    emit_basic_mod_files_progress(app, version, true, &mod_files_detail);

    if !practice {
        // Selecting a non-practice run should disable practice mods now (not at launch).
        ensure_practice_mods_disabled_for_version(app, version, Some(&cancel)).await?;
    }
    // Ensure preset mods are enabled (can override practice-disable overlap).
    let _ = force_enable_mods_for_version(app, version, &preset_ids);

    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".to_string());
    }

    let mut tagged_disabled_ids = run_mode_tagged_mod_ids(app, version, Some(&cancel)).await?;
    allow_eclipsed_hq_optional_mods(preset, &mut tagged_disabled_ids);
    if lcf_run {
        tagged_disabled_ids.extend(lcf_forced_disabled_ids(Some(&cancel)).await?);
    }
    let mut forced_enabled_ids = preset_ids.clone();
    forced_enabled_ids.extend(lcf_ids);
    forced_enabled_ids.extend(practice_ids.clone());
    if practice {
        forced_enabled_ids.extend(practice_mode_forced_enabled_ids());
    }
    let forced_disabled_ids = if practice {
        let mut ids = practice_mode_forced_disabled_ids(Some(&cancel)).await?;
        ids.extend(tagged_disabled_ids);
        ids
    } else {
        let mut ids = practice_mode_mod_ids(Some(&cancel)).await?;
        ids.extend(tagged_disabled_ids);
        ids.push(event_vlog_mod_id());
        ids
    };

    // Apply the effective state for this mode now. Mode-required changes have priority.
    let _ = apply_effective_mod_states_for_version(
        app,
        version,
        &forced_disabled_ids,
        &forced_enabled_ids,
    );
    if practice {
        if let Ok(plugins) = plugins_dir(app, version) {
            let _ = sync_practice_locked_mods_for_version(&plugins);
        }
    } else if !lcf_run {
        let _ = sync_hqol_with_disablemod_for_version(app, version);
        let _ = sync_vlog_with_disablemod_for_version(app, version);
    }
    let _ = ensure_reverb_trigger_fix_cfg(app, version);
    if !is_wesley_base_run(&tags, practice) {
        let _ = restore_hqol_wesley_dont_store_backup_if_present(app);
    }
    wait_for_mod_file_renames_to_settle();
    emit_basic_mod_files_progress(
        app,
        version,
        false,
        "Finished applying mod file changes, including VLog state updates.",
    );

    Ok(true)
}

#[tauri::command]
async fn prepare_preset(
    app: tauri::AppHandle,
    version: u32,
    preset: String,
    practice: bool,
    state: State<'_, PrepareState>,
) -> Result<bool, String> {
    // Only allow one active prepare at a time; new prepares cancel previous ones.
    let cancel = Arc::new(AtomicBool::new(false));
    let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if let Some(active) = guard.as_ref() {
            active.cancel.store(true, Ordering::Relaxed);
        }
        *guard = Some(ActivePrepare {
            id,
            version,
            cancel: cancel.clone(),
        });
    }

    let res = async {
        clear_event_mods_for_version(&app, version)?;
        prepare_preset_for_version(&app, version, &preset, practice, cancel.clone()).await
    }
    .await;

    // Clear active prepare if it is still ours.
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if guard.as_ref().is_some_and(|a| a.id == id) {
            *guard = None;
        }
    }

    res
}

#[tauri::command]
fn cancel_prepare(version: u32, state: State<'_, PrepareState>) -> Result<bool, String> {
    let mut did = false;
    let guard = state
        .active
        .lock()
        .map_err(|_| "prepare state lock poisoned".to_string())?;
    if let Some(active) = guard.as_ref() {
        if active.version == version {
            active.cancel.store(true, Ordering::Relaxed);
            did = true;
        }
    }
    Ok(did)
}

#[tauri::command]
fn get_game_status(
    app: tauri::AppHandle,
    state: State<'_, GameState>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<GameStatus, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    let any_finished = cleanup_active_games(&app, &mut guard)?;
    let running_pid = guard.first().map(|active| {
        compatibility_game_pid(&app, active.version).unwrap_or_else(|| active.child.id())
    });

    if let Some(pid) = running_pid {
        return Ok(GameStatus {
            running: true,
            pid: Some(pid),
        });
    }

    if any_finished {
        lcstats_autosheet::stop(&lcstats_state);
        hide_game_overlay(&app);
        if let Err(e) = restore_hqol_wesley_dont_store_backup_if_present(&app) {
            log::warn!("Failed to restore HQoL Wesley dont-store backup after exit: {e}");
        }
    }

    Ok(GameStatus {
        running: false,
        pid: None,
    })
}

#[tauri::command]
fn list_running_games(
    app: tauri::AppHandle,
    state: State<'_, GameState>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<Vec<RunningGameDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    let any_finished = cleanup_active_games(&app, &mut guard)?;
    if any_finished {
        if guard.is_empty() {
            lcstats_autosheet::stop(&lcstats_state);
            hide_game_overlay(&app);
        }
        if let Err(e) = restore_hqol_wesley_dont_store_backup_if_present(&app) {
            log::warn!("Failed to restore HQoL Wesley dont-store backup after exit: {e}");
        }
    }

    Ok(guard
        .iter()
        .enumerate()
        .map(|(idx, active)| active_game_dto(idx + 1, active))
        .collect())
}

#[tauri::command]
fn stop_game_instance(
    app: tauri::AppHandle,
    id: u64,
    state: State<'_, GameState>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<bool, String> {
    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    let Some(index) = guard.iter().position(|active| active.id == id) else {
        return Ok(false);
    };

    let mut active = guard.remove(index);
    terminate_child_process_tree(&mut active.child);
    let _ = active.child.wait();
    clear_native_overlay_runtime_for_pid(&app, active.child.id())?;

    #[cfg(target_os = "macos")]
    if !guard.iter().any(|other| other.version == active.version) {
        // Wine can outlive its wrapper even while another game version runs.
        terminate_compatibility_game_processes_for_version(&app, active.version);
    }

    if guard.is_empty() {
        lcstats_autosheet::stop(&lcstats_state);
        hide_game_overlay(&app);
        #[cfg(not(target_os = "macos"))]
        terminate_compatibility_game_processes_for_version(&app, active.version);
        if let Err(e) = restore_hqol_wesley_dont_store_backup_if_present(&app) {
            log::warn!(
                "Failed to restore HQoL Wesley dont-store backup after stopping instance: {e}"
            );
        }
    }

    Ok(true)
}

#[tauri::command]
fn stop_game(
    app: tauri::AppHandle,
    state: State<'_, GameState>,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<bool, String> {
    let _launch_guard = state
        .launch_lock
        .lock()
        .map_err(|_| "game launch lock poisoned".to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "game state lock poisoned".to_string())?;
    if !guard.is_empty() {
        let mut active_games = std::mem::take(&mut *guard);
        let mut versions = Vec::new();
        for active in &mut active_games {
            versions.push(active.version);
            terminate_child_process_tree(&mut active.child);
        }
        for mut active in active_games {
            let _ = active.child.wait();
            clear_native_overlay_runtime_for_pid(&app, active.child.id())?;
        }
        versions.sort_unstable();
        versions.dedup();
        for version in versions {
            terminate_compatibility_game_processes_for_version(&app, version);
        }
        lcstats_autosheet::stop(&lcstats_state);
        hide_game_overlay(&app);
        if let Err(e) = restore_hqol_wesley_dont_store_backup_if_present(&app) {
            log::warn!("Failed to restore HQoL Wesley dont-store backup after stop: {e}");
        }
        Ok(true)
    } else {
        if let Err(e) = restore_hqol_wesley_dont_store_backup_if_present(&app) {
            log::warn!("Failed to restore HQoL Wesley dont-store backup without active child: {e}");
        }
        Ok(false)
    }
}

#[tauri::command]
async fn get_disabled_mods(app: tauri::AppHandle) -> Result<Vec<DisabledMod>, String> {
    ensure_lcstats_disabled_without_google_auth(&app)?;
    let mut disabled = read_disablemod(&app)?;
    let client = reqwest::Client::new();
    match ModsConfig::fetch_manifest(&client).await {
        Ok((_version, cfg, _chains, _manifests, _preset_constraints)) => {
            if reconcile_mod_switch_groups(&mut disabled, &cfg) {
                write_disablemod(&app, &disabled)?;
            }
        }
        Err(error) => {
            log::warn!("Failed to reconcile mod switch defaults: {error}");
        }
    }
    for version in list_installed_versions(app.clone())? {
        let plugins = plugins_dir(&app, version)?;
        let patchers = patchers_dir(&app, version)?;
        let roots = [plugins.as_path(), patchers.as_path()];
        if replay_enabled_in_roots(&roots, &disabled_mod_keys(&disabled.mods))
            && disable_cullfactory_for_replay(&mut disabled, &roots)?
        {
            write_disablemod(&app, &disabled)?;
        }
    }
    Ok(disabled.mods)
}

fn is_lcstats_enabled(app: &tauri::AppHandle) -> Result<bool, String> {
    let disabled_keys = disabled_mod_keys(&read_disablemod(app)?.mods);
    Ok(!disabled_keys.contains(&normalize_mod_key("MikuOreo", "LCStatsTracker")))
}

fn disable_lcstats_in_disablemod(app: &tauri::AppHandle) -> Result<(), String> {
    let mut list = read_disablemod(app)?;
    if add_disabled_mod(&mut list, "MikuOreo", "LCStatsTracker") {
        write_disablemod(app, &list)?;
    }
    Ok(())
}

fn ensure_lcstats_disabled_without_google_auth(app: &tauri::AppHandle) -> Result<(), String> {
    if google_oauth::get_settings(app.clone())?.allow_without_google {
        return Ok(());
    }
    if google_oauth::auth_status(app.clone())?.authenticated {
        return Ok(());
    }
    disable_lcstats_in_disablemod(app)
}

#[tauri::command]
fn google_lcstats_auth_status(
    app: tauri::AppHandle,
) -> Result<google_oauth::GoogleLcStatsAuthState, String> {
    google_oauth::auth_status(app)
}

#[tauri::command]
async fn google_lcstats_start_oauth(
    app: tauri::AppHandle,
) -> Result<google_oauth::GoogleLcStatsAuthState, String> {
    google_oauth::start_oauth(app).await
}

#[tauri::command]
async fn google_lcstats_access_token(app: tauri::AppHandle) -> Result<String, String> {
    google_oauth::access_token(app).await
}

#[tauri::command]
fn google_lcstats_picker_config(
    app: tauri::AppHandle,
) -> Result<google_oauth::GooglePickerConfig, String> {
    google_oauth::picker_config(app)
}

#[tauri::command]
async fn google_lcstats_pick_spreadsheet(
    app: tauri::AppHandle,
    spreadsheet_id: String,
) -> Result<Option<google_oauth::GoogleSpreadsheetFile>, String> {
    google_oauth::pick_spreadsheet(app, spreadsheet_id).await
}

#[tauri::command]
fn google_lcstats_logout(app: tauri::AppHandle) -> Result<bool, String> {
    google_oauth::logout(app.clone())?;
    if !google_oauth::get_settings(app.clone())?.allow_without_google {
        disable_lcstats_in_disablemod(&app)?;
    }
    Ok(true)
}

#[tauri::command]
fn get_lcstats_settings(app: tauri::AppHandle) -> Result<google_oauth::LcStatsSettings, String> {
    google_oauth::get_settings(app)
}

#[tauri::command]
fn get_lcstats_autosheet_tracking(
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<bool, String> {
    Ok(lcstats_autosheet::is_running(&lcstats_state))
}

#[tauri::command]
fn get_lcstats_latest_payload(
    app: tauri::AppHandle,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<Option<lcstats_autosheet::LatestLcStatsPayload>, String> {
    if !google_oauth::get_settings(app)?.use_lcstats_api {
        return Ok(None);
    }
    lcstats_autosheet::latest_payload(&lcstats_state)
}

#[tauri::command]
fn set_lcstats_autosheet_tracking(
    app: tauri::AppHandle,
    enabled: bool,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
) -> Result<bool, String> {
    if enabled {
        if !google_oauth::get_settings(app.clone())?.use_lcstats_api {
            lcstats_autosheet::stop(&lcstats_state);
            return Err("LCStatsTracker API use is disabled in launcher settings.".to_string());
        }
        lcstats_autosheet::start_manual(app, &lcstats_state)
    } else {
        lcstats_autosheet::stop_sheet(&lcstats_state);
        Ok(false)
    }
}

#[tauri::command]
fn set_lcstats_settings(
    app: tauri::AppHandle,
    lcstats_state: State<'_, lcstats_autosheet::LcStatsAutosheetState>,
    game_state: State<'_, GameState>,
    settings: google_oauth::LcStatsSettings,
) -> Result<bool, String> {
    let use_lcstats_api = settings.use_lcstats_api;
    let archive_requested = use_lcstats_api && settings.local_archive_enabled;
    let games = game_state
        .active
        .lock()
        .map_err(|_| "Game state lock poisoned".to_string())?;
    let saved = google_oauth::set_settings(app.clone(), settings)?;
    if !use_lcstats_api {
        lcstats_autosheet::stop(&lcstats_state);
    }
    lcstats_autosheet::set_local_archive_enabled(
        &app,
        &lcstats_state,
        archive_requested && games.iter().any(|game| game.lcstats_enabled),
    );
    Ok(saved)
}

#[tauri::command]
async fn list_lcstats_sheet_names(
    app: tauri::AppHandle,
    spreadsheet_id: String,
) -> Result<Vec<String>, String> {
    google_oauth::list_sheet_names(app, spreadsheet_id).await
}

#[tauri::command]
async fn list_lcstats_sheet_infos(
    app: tauri::AppHandle,
    spreadsheet_id: String,
) -> Result<Vec<google_oauth::GoogleSheetInfo>, String> {
    google_oauth::list_sheet_infos(app, spreadsheet_id).await
}

#[tauri::command]
async fn list_lcstats_spreadsheets(
    app: tauri::AppHandle,
) -> Result<Vec<google_oauth::GoogleSpreadsheetFile>, String> {
    google_oauth::list_spreadsheets(app).await
}

#[tauri::command]
fn apply_disabled_mods(app: tauri::AppHandle, version: u32) -> Result<bool, String> {
    apply_disabled_mods_for_version(&app, version)?;
    Ok(true)
}

#[tauri::command]
async fn set_mod_enabled(
    app: tauri::AppHandle,
    version: u32,
    dev: String,
    name: String,
    enabled: bool,
    allow_without_google: Option<bool>,
) -> Result<bool, String> {
    let is_lcstats =
        dev.eq_ignore_ascii_case("MikuOreo") && name.eq_ignore_ascii_case("LCStatsTracker");
    let settings_allow_without_google = if is_lcstats {
        google_oauth::get_settings(app.clone())?.allow_without_google
    } else {
        false
    };
    let allow_without_google =
        allow_without_google.unwrap_or(false) || settings_allow_without_google;

    if enabled && is_lcstats && !allow_without_google {
        let status = google_oauth::auth_status(app.clone())?;
        if !status.authenticated {
            return Err("Google login is required to enable MikuOreo-LCStatsTracker.".to_string());
        }
    }

    if enabled && is_lcstats && allow_without_google && !settings_allow_without_google {
        let mut settings = google_oauth::get_settings(app.clone())?;
        settings.allow_without_google = true;
        google_oauth::set_settings(app.clone(), settings)?;
    }

    let switch_alternatives = if enabled {
        mod_switch_alternatives(version, &dev, &name).await?
    } else {
        vec![]
    };

    let mut list = read_disablemod(&app)?;

    // Use normalized ids in the file.
    let id = normalize_mod_id(&dev, &name);
    let plugins = plugins_dir(&app, version)?;
    let patchers = patchers_dir(&app, version)?;
    let roots = [plugins.as_path(), patchers.as_path()];
    let diomedes_run = get_selected_run_mode(app.clone())?.as_deref() == Some("diomedes");
    if enabled && diomedes_run && diomedes::excluded_mod_ids(&[]).iter().any(|(dev, name)| normalize_mod_id(dev, name) == id) {
        return Err("This mod is disabled in Diomedes.".to_string());
    }
    if enabled && id.dev == "fumiko" && id.name == "cullfactory"
        && !diomedes_run
        && replay_enabled_in_roots(&roots, &disabled_mod_keys(&list.mods))
    {
        return Err("CullFactory cannot be enabled while Replay is enabled.".to_string());
    }
    list.mods.retain(|m| m != &id);
    if enabled && id.dev == "asta" && id.name == "replay" {
        disable_cullfactory_for_replay(&mut list, &roots)?;
    }
    if !enabled {
        add_disabled_mod(&mut list, &dev, &name);
    } else {
        for (other_dev, other_name) in &switch_alternatives {
            add_disabled_mod(&mut list, other_dev, other_name);
        }
    }
    write_disablemod(&app, &list)?;

    if enabled {
        for (other_dev, other_name) in &switch_alternatives {
            if let Some(dir) = mod_dir_for(&plugins, other_dev, other_name) {
                set_mod_files_old_suffix(&dir, false)?;
            }
            if let Some(dir) = mod_dir_for(&patchers, other_dev, other_name) {
                set_mod_files_old_suffix(&dir, false)?;
            }
        }
    }

    if enabled
        && mod_dir_for(&plugins, &dev, &name).is_none()
        && mod_dir_for(&patchers, &dev, &name).is_none()
    {
        let game_root = version_dir(&app, version)?;
        if !game_root.exists() {
            return Err(format!(
                "version folder not found: {}",
                game_root.to_string_lossy()
            ));
        }

        let Some(spec) = find_mod_entry_for_install(version, &dev, &name).await? else {
            return Err(format!("mod not found in available configs: {dev}-{name}"));
        };

        let cfg = ModsConfig { mods: vec![spec] };
        progress::emit_progress(
            &app,
            TaskProgressPayload {
                version,
                steps_total: 1,
                step: 1,
                step_name: "Enable Mod".to_string(),
                step_progress: 0.0,
                overall_percent: 0.0,
                detail: Some(format!("Installing {dev}-{name}...")),
                downloaded_bytes: None,
                total_bytes: None,
                extracted_files: Some(0),
                total_files: Some(1),
            },
        );
        mods::install_mods_with_progress(
            &app,
            &game_root,
            version,
            &cfg,
            &[],
            None,
            |done, total, progress_info| {
                let step_progress = if total == 0 {
                    1.0
                } else {
                    (done as f64 / total as f64).clamp(0.0, 1.0)
                };
                progress::emit_progress(
                    &app,
                    TaskProgressPayload {
                        version,
                        steps_total: 1,
                        step: 1,
                        step_name: "Enable Mod".to_string(),
                        step_progress,
                        overall_percent: overall_from_step(1, step_progress, 1),
                        detail: progress_info
                            .detail
                            .or_else(|| Some(format!("Installing {dev}-{name}..."))),
                        downloaded_bytes: progress_info.downloaded_bytes,
                        total_bytes: progress_info.total_bytes,
                        extracted_files: progress_info.extracted_files.or(Some(done)),
                        total_files: progress_info.total_files.or(Some(total)),
                    },
                );
            },
        )
        .await?;
    }

    // Apply to current version immediately.
    if let Some(dir) = mod_dir_for(&plugins, &dev, &name) {
        let _ = set_mod_files_old_suffix(&dir, enabled);
    }
    if let Some(dir) = mod_dir_for(&patchers, &dev, &name) {
        let _ = set_mod_files_old_suffix(&dir, enabled);
    }
    Ok(true)
}

#[tauri::command]
async fn list_installed_mod_versions(
    app: tauri::AppHandle,
    version: u32,
) -> Result<Vec<InstalledModVersion>, String> {
    match purge_capped_incompatible_installed_mods(&app, version, None).await {
        Ok(purged) => {
            if purged > 0 {
                log::info!(
                    "Purged {purged} incompatible capped mods before listing installed mods for v{version}"
                );
            }
        }
        Err(e) => {
            log::warn!(
                "Failed to purge incompatible capped mods before listing installed mods for v{version}: {e}"
            );
        }
    }

    let plugins = plugins_dir(&app, version)?;
    if !plugins.exists() {
        return Ok(vec![]);
    }

    let mut out: Vec<InstalledModVersion> = vec![];
    let Ok(rd) = std::fs::read_dir(&plugins) else {
        return Ok(out);
    };

    for e in rd.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }

        // Plugin folder naming is deterministic: "{dev}-{name}"
        let folder = e.file_name().to_string_lossy().to_string();
        let Some((dev, name)) = folder.split_once('-') else {
            continue;
        };

        // When disabled, we suffix every file with `.old`, including manifest.json.
        let manifest_path = path.join("manifest.json");
        let manifest_old_path = path.join("manifest.json.old");

        let manifest = if manifest_path.exists() {
            read_manifest(&manifest_path)
        } else if manifest_old_path.exists() {
            read_manifest(&manifest_old_path)
        } else {
            continue;
        };

        match manifest {
            Ok(m) => {
                out.push(InstalledModVersion {
                    dev: dev.to_string(),
                    name: name.to_string(),
                    version: m.version_number,
                    icon_path: find_mod_icon_src(&path),
                    description: if m.description.trim().is_empty() {
                        None
                    } else {
                        Some(m.description)
                    },
                });
            }
            Err(err) => {
                log::warn!(
                    "Failed to read plugin manifest for {} (v{}): {}",
                    folder,
                    version,
                    err
                );
            }
        }
    }

    out.sort_by(|a, b| a.dev.cmp(&b.dev).then(a.name.cmp(&b.name)));
    Ok(out)
}

#[tauri::command]
async fn get_manifest() -> Result<ManifestDto, String> {
    let client = reqwest::Client::new();
    let (version, mut cfg, chain_config, manifests, preset_tag_constraints) =
        mod_config::ModsConfig::fetch_manifest(&client).await?;
    cfg.mods.retain(|m| !(m.dev.eq_ignore_ascii_case("DiomedesLC") && m.name.eq_ignore_ascii_case("Diomedes")));
    Ok(ManifestDto {
        version,
        chain_config,
        mods: cfg.mods,
        manifests,
        preset_tag_constraints,
    })
}

#[tauri::command]
async fn get_events() -> Result<event_config::EventManifest, String> {
    let client = reqwest::Client::new();
    event_config::fetch_events(&client).await
}

#[tauri::command]
fn clear_selected_event(app: tauri::AppHandle, version: u32) -> Result<bool, String> {
    clear_event_mods_for_version(&app, version)?;
    Ok(true)
}

#[tauri::command]
fn reconcile_selected_event(
    app: tauri::AppHandle,
    version: u32,
    event_id: Option<String>,
) -> Result<bool, String> {
    reconcile_event_mods_for_version(&app, version, event_id)
}

#[tauri::command]
async fn prepare_event(
    app: tauri::AppHandle,
    version: u32,
    event_id: String,
    state: State<'_, PrepareState>,
) -> Result<bool, String> {
    let client = reqwest::Client::new();
    let events = event_config::fetch_events(&client).await?;
    let event = events
        .events
        .into_iter()
        .find(|entry| entry.id.eq_ignore_ascii_case(event_id.trim()))
        .ok_or_else(|| format!("event not found: {event_id}"))?;

    if !event.versions.is_empty() && !event.versions.contains(&version) {
        return Err(format!("{} is not available for v{}", event.name, version));
    }

    if !event_allows_current_tester(&app, &event)? {
        return Err(format!("{} is only available to testers", event.name));
    }

    let game_root = version_dir(&app, version)?;
    if !game_root.exists() {
        return Err(format!(
            "version folder not found: {}",
            game_root.to_string_lossy()
        ));
    }
    ensure_event_vlog_cfg(&app, version, &event.id)?;

    let previous_state = read_event_selection_state(&app, version)?;
    let base_vlog_was_disabled = if previous_state
        .event_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
    {
        previous_state.base_vlog_was_disabled
    } else {
        let disabled_keys = disabled_mod_keys(&read_disablemod(&app)?.mods);
        Some(disabled_keys.contains(&normalize_mod_key("HQHQTeam", "VLog")))
    };

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if let Some(active) = guard.take() {
            active.cancel.store(true, Ordering::Relaxed);
        }
        let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        *guard = Some(ActivePrepare {
            id,
            version,
            cancel: cancel.clone(),
        });
    }

    let res: Result<(), String> = async {
        prepare_preset_for_version(&app, version, &event.preset, false, cancel.clone()).await?;

        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_string());
        }

        let event_mods: Vec<mod_config::ModEntry> =
            with_default_event_mods(event.mods.iter().filter(|m| m.enabled).cloned().collect());
        let selected_pairs = mod_entry_pairs(&event_mods);
        let selected_keys = mod_keys_from_pairs(&selected_pairs);
        let previous_pairs = mod_pairs_from_disabled(&previous_state.mods);
        let previous_installed_pairs = mod_pairs_from_disabled(&previous_state.installed_mods);
        let previous_only: Vec<(String, String)> = previous_pairs
            .into_iter()
            .filter(|(dev, name)| !selected_keys.contains(&normalize_mod_key(dev, name)))
            .collect();
        let previous_installed_kept: Vec<(String, String)> = previous_installed_pairs
            .iter()
            .filter(|(dev, name)| selected_keys.contains(&normalize_mod_key(dev, name)))
            .cloned()
            .collect();
        let previous_installed_only: Vec<(String, String)> = previous_installed_pairs
            .into_iter()
            .filter(|(dev, name)| !selected_keys.contains(&normalize_mod_key(dev, name)))
            .collect();

        force_disable_mods_for_version(&app, version, &previous_only)?;
        remove_event_installed_mods_for_version(&app, version, &previous_installed_only)?;

        let newly_installed_pairs = mod_entry_pairs(&filter_missing_mods_for_version(
            &app,
            version,
            &event_mods,
        )?);

        if !event_mods.is_empty() {
            let cfg = ModsConfig {
                mods: event_mods.clone(),
            };
            mods::install_mods_with_progress(
                &app,
                &game_root,
                version,
                &cfg,
                &[],
                Some(cancel.clone()),
                |done, total, progress_info| {
                    let step_progress = if total == 0 {
                        1.0
                    } else {
                        (done as f64 / total as f64).clamp(0.0, 1.0)
                    };
                    progress::emit_progress(
                        &app,
                        TaskProgressPayload {
                            version,
                            steps_total: 1,
                            step: 1,
                            step_name: "Event Mods".to_string(),
                            step_progress,
                            overall_percent: overall_from_step(1, step_progress, 1),
                            detail: progress_info.detail.or_else(|| {
                                Some(format!("Installing {} event mods...", event.name))
                            }),
                            downloaded_bytes: progress_info.downloaded_bytes,
                            total_bytes: progress_info.total_bytes,
                            extracted_files: progress_info.extracted_files.or(Some(done)),
                            total_files: progress_info.total_files.or(Some(total)),
                        },
                    );
                },
            )
            .await?;
        }

        let mut installed_pairs = previous_installed_kept;
        installed_pairs.extend(newly_installed_pairs);

        force_disable_mods_for_version(&app, version, &[base_vlog_mod_id()])?;
        force_enable_mods_for_version(&app, version, &selected_pairs)?;
        write_event_selection_state(
            &app,
            version,
            &EventSelectionState {
                event_id: Some(event.id.clone()),
                mods: disabled_mods_from_pairs(&selected_pairs),
                installed_mods: disabled_mods_from_pairs(&installed_pairs),
                base_vlog_was_disabled,
            },
        )?;
        wait_for_mod_file_renames_to_settle();
        Ok(())
    }
    .await;

    {
        let mut guard = state
            .active
            .lock()
            .map_err(|_| "prepare state lock poisoned".to_string())?;
        if guard
            .as_ref()
            .is_some_and(|active| active.version == version && Arc::ptr_eq(&active.cancel, &cancel))
        {
            *guard = None;
        }
    }

    res.map(|_| true)
}

#[tauri::command]
async fn get_practice_mod_list() -> Result<Vec<mod_config::ModEntry>, String> {
    practice_mod_list(None).await
}

#[tauri::command]
fn list_installed_versions(app: tauri::AppHandle) -> Result<Vec<u32>, String> {
    let base = storage::versions_dir(&app)?;

    let mut out: Vec<u32> = vec![];
    let Ok(rd) = std::fs::read_dir(&base) else {
        return Ok(out);
    };

    for e in rd {
        let Ok(e) = e else { continue };
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(num) = name.strip_prefix('v') else {
            continue;
        };
        if let Ok(v) = num.parse::<u32>() {
            if !is_complete_version_dir(&app, v, &path) {
                continue;
            }
            out.push(v);
        }
    }
    out.sort_unstable();
    Ok(out)
}

#[tauri::command]
fn list_config_files(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let base = shared_config_dir(&app)?;
    if !base.exists() {
        return Ok(vec![]);
    }

    let mut out: Vec<String> = vec![];
    let base_canon = std::fs::canonicalize(&base).map_err(|e| e.to_string())?;

    let mut stack: Vec<std::path::PathBuf> = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let path = e.path();
            let ty = e.file_type().map_err(|e| e.to_string())?;
            if ty.is_dir() {
                stack.push(path);
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            let canon = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
            if !canon.starts_with(&base_canon) {
                continue;
            }
            let rel = canon
                .strip_prefix(&base_canon)
                .unwrap_or(&canon)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel.trim_start_matches('/').to_string());
        }
    }

    out.sort();
    Ok(out)
}

fn list_config_files_for_version_impl(
    app: &tauri::AppHandle,
    version: u32,
) -> Result<Vec<String>, String> {
    let base = version_config_dir(app, version)?;
    if !base.exists() {
        return Ok(vec![]);
    }

    let mut out: Vec<String> = vec![];
    let base_canon = std::fs::canonicalize(&base).map_err(|e| e.to_string())?;

    let mut stack: Vec<std::path::PathBuf> = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let path = e.path();
            let ty = e.file_type().map_err(|e| e.to_string())?;
            if ty.is_dir() {
                stack.push(path);
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            let canon = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
            if !canon.starts_with(&base_canon) {
                continue;
            }
            let rel = canon
                .strip_prefix(&base_canon)
                .unwrap_or(&canon)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel.trim_start_matches('/').to_string());
        }
    }

    out.sort();
    Ok(out)
}

#[tauri::command]
fn get_config_link_state(app: tauri::AppHandle) -> Result<installer::ConfigLinkState, String> {
    installer::get_config_link_state(&app)
}

#[tauri::command]
fn get_config_link_state_for_version(
    app: tauri::AppHandle,
    version: u32,
) -> Result<installer::VersionConfigLinkState, String> {
    installer::get_config_link_state_for_version(&app, version)
}

#[tauri::command]
fn link_config(app: tauri::AppHandle) -> Result<installer::ConfigLinkState, String> {
    let _ = installer::link_config_for_all_versions(&app)?;
    installer::get_config_link_state(&app)
}

#[tauri::command]
fn link_config_for_version(
    app: tauri::AppHandle,
    version: u32,
) -> Result<installer::VersionConfigLinkState, String> {
    installer::link_config_for_version(&app, version)
}

#[tauri::command]
fn unlink_config(app: tauri::AppHandle) -> Result<installer::ConfigLinkState, String> {
    let _ = installer::unlink_config_for_all_versions(&app)?;
    installer::get_config_link_state(&app)
}

#[tauri::command]
fn unlink_config_for_version(
    app: tauri::AppHandle,
    version: u32,
) -> Result<installer::VersionConfigLinkState, String> {
    installer::unlink_config_for_version(&app, version)
}

fn is_unity_explorer_mod_name(name: &str) -> bool {
    let normalized: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect();
    normalized.contains("unityexplorer")
}

fn config_path_matches_mod(path: &str, dev: &str, name: &str) -> bool {
    let lp = path.to_lowercase();
    let d = dev.to_lowercase();
    let n = name.to_lowercase();
    if (!d.is_empty() && lp.contains(&d)) || (!n.is_empty() && lp.contains(&n)) {
        return true;
    }

    let file_name = lp.rsplit('/').next().unwrap_or(&lp);
    is_unity_explorer_mod_name(name) && file_name == "com.sinai.unityexplorer.cfg"
}

#[tauri::command]
fn list_config_files_for_mod(
    app: tauri::AppHandle,
    dev: String,
    name: String,
) -> Result<Vec<String>, String> {
    let all = list_config_files(app)?;
    Ok(all
        .into_iter()
        .filter(|p| config_path_matches_mod(p, &dev, &name))
        .collect())
}

#[tauri::command]
fn list_config_files_for_mod_for_version(
    app: tauri::AppHandle,
    version: u32,
    dev: String,
    name: String,
) -> Result<Vec<String>, String> {
    let all = list_config_files_for_version_impl(&app, version)?;
    Ok(all
        .into_iter()
        .filter(|p| config_path_matches_mod(p, &dev, &name))
        .collect())
}

#[tauri::command]
fn read_config_file(app: tauri::AppHandle, rel_path: String) -> Result<String, String> {
    let base = shared_config_dir(&app)?;
    let rel = std::path::Path::new(&rel_path);
    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);
    std::fs::read_to_string(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_config_file_for_version(
    app: tauri::AppHandle,
    version: u32,
    rel_path: String,
) -> Result<bool, String> {
    let base = version_config_dir(&app, version)?;
    let rel = std::path::Path::new(&rel_path);
    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);
    if !path.exists() {
        return Err(format!("config file not found: {}", rel_path));
    }
    open_file_path(&path)?;
    Ok(true)
}

#[tauri::command]
fn read_bepinex_cfg(
    app: tauri::AppHandle,
    rel_path: String,
) -> Result<bepinex_cfg::FileData, String> {
    let base = shared_config_dir(&app)?;
    let rel = std::path::Path::new(&rel_path);
    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    bepinex_cfg::parse(&text)
}

#[tauri::command]
fn read_bepinex_cfg_for_version(
    app: tauri::AppHandle,
    version: u32,
    rel_path: String,
) -> Result<bepinex_cfg::FileData, String> {
    let base = version_config_dir(&app, version)?;
    let rel = std::path::Path::new(&rel_path);
    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    bepinex_cfg::parse(&text)
}

#[derive(Debug, Clone, Deserialize)]
struct SetBepInExEntryArgs {
    rel_path: String,
    section: String,
    entry: String,
    value: bepinex_cfg::Value,
}

#[tauri::command]
fn set_bepinex_cfg_entry(app: tauri::AppHandle, args: SetBepInExEntryArgs) -> Result<bool, String> {
    let base = shared_config_dir(&app)?;
    let rel = std::path::Path::new(&args.rel_path);

    log::info!("set_bepinex_cfg_entry: {:?}", args);

    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    // If the cfg doesn't exist yet, start from an empty file and create the
    // requested section/entry.
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let mut file = bepinex_cfg::parse(&text)?;

    let section = match file.sections.iter_mut().find(|s| s.name == args.section) {
        Some(s) => s,
        None => {
            file.sections.push(bepinex_cfg::Section {
                name: args.section.clone(),
                entries: vec![],
            });
            file.sections
                .iter_mut()
                .find(|s| s.name == args.section)
                .ok_or("failed to create section".to_string())?
        }
    };

    match section.entries.iter_mut().find(|e| e.name == args.entry) {
        Some(e) => {
            e.value = args.value;
        }
        None => {
            section.entries.push(bepinex_cfg::Entry {
                name: args.entry,
                description: None,
                default: None,
                value: args.value,
            });
        }
    }

    let new_text = bepinex_cfg::write(&file)?;
    std::fs::write(&path, new_text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
fn set_bepinex_cfg_entry_for_version(
    app: tauri::AppHandle,
    version: u32,
    args: SetBepInExEntryArgs,
) -> Result<bool, String> {
    let base = version_config_dir(&app, version)?;
    let rel = std::path::Path::new(&args.rel_path);

    log::info!("set_bepinex_cfg_entry_for_version(v{version}): {:?}", args);

    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    // If the cfg doesn't exist yet, start from an empty file and create the
    // requested section/entry.
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let mut file = bepinex_cfg::parse(&text)?;

    let section = match file.sections.iter_mut().find(|s| s.name == args.section) {
        Some(s) => s,
        None => {
            file.sections.push(bepinex_cfg::Section {
                name: args.section.clone(),
                entries: vec![],
            });
            file.sections
                .iter_mut()
                .find(|s| s.name == args.section)
                .ok_or("failed to create section".to_string())?
        }
    };

    match section.entries.iter_mut().find(|e| e.name == args.entry) {
        Some(e) => {
            e.value = args.value;
        }
        None => {
            section.entries.push(bepinex_cfg::Entry {
                name: args.entry,
                description: None,
                default: None,
                value: args.value,
            });
        }
    }

    let new_text = bepinex_cfg::write(&file)?;
    std::fs::write(&path, new_text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[derive(Debug, Clone, Deserialize)]
struct WriteConfigArgs {
    rel_path: String,
    contents: String,
}

#[tauri::command]
fn write_config_file(app: tauri::AppHandle, args: WriteConfigArgs) -> Result<bool, String> {
    let base = shared_config_dir(&app)?;
    let rel = std::path::Path::new(&args.rel_path);
    if !is_safe_rel_path(rel) {
        return Err("invalid path".to_string());
    }
    let path = base.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, args.contents).map_err(|e| e.to_string())?;
    Ok(true)
}

// =========================
// ðŸ”¹ AUTO-UPDATE COMMANDS
// =========================

#[derive(Debug, Clone, Serialize)]
struct UpdateInfo {
    available: bool,
    current_version: String,
    version: Option<String>,
    date: Option<String>,
    body: Option<String>,
    channel: release_channel::ReleaseChannel,
}

#[tauri::command]
async fn check_app_update(app: tauri::AppHandle) -> Result<UpdateInfo, String> {
    use tauri_plugin_updater::UpdaterExt;
    let current_version_str = app.package_info().version.to_string();
    let channel = release_channel::current();
    let endpoint = channel
        .updater_url()
        .parse()
        .map_err(|e| format!("Failed to parse updater endpoint: {e}"))?;

    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|e| format!("Failed to configure updater endpoint: {e}"))?
        .version_comparator(move |current_version, remote| {
            remote.version > current_version
                || (channel == release_channel::ReleaseChannel::Stable
                    && remote.version != current_version)
        })
        .build()
        .map_err(|e| format!("Failed to initialize updater: {e}"))?;

    let update = updater
        .check()
        .await
        .map_err(|e| format!("Failed to check for updates: {e}"))?;

    Ok(UpdateInfo {
        available: update.is_some(),
        current_version: current_version_str,
        version: update.as_ref().map(|u| u.version.clone()),
        date: update
            .as_ref()
            .and_then(|u| u.date.map(|date| date.to_string())),
        body: update.and_then(|u| u.body),
        channel,
    })
}

#[tauri::command]
async fn download_app_update(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_updater::UpdaterExt;
    let channel = release_channel::current();
    let endpoint = channel
        .updater_url()
        .parse()
        .map_err(|e| format!("Failed to parse updater endpoint: {e}"))?;

    // Tauri updater ì‚¬ìš© (ì—”ë“œí¬ì¸íŠ¸ëŠ” tauri.conf.jsonì—ì„œ ì„¤ì •, GitHub Releases latest.json)
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|e| format!("Failed to configure updater endpoint: {e}"))?
        .version_comparator(move |current_version, remote| {
            remote.version > current_version
                || (channel == release_channel::ReleaseChannel::Stable
                    && remote.version != current_version)
        })
        .build()
        .map_err(|e| format!("Failed to initialize updater: {e}"))?;

    let update = updater
        .check()
        .await
        .map_err(|e| format!("Failed to check for updates: {e}"))?
        .ok_or("No update available")?;

    // Download the update with progress tracking
    // on_chunk: FnMut(chunk_length: usize, content_length: Option<u64>)
    // on_download_finish: FnOnce()
    let mut downloaded = 0u64;
    update
        .download(
            |chunk_length, content_length| {
                downloaded += chunk_length as u64;
                if let Some(total) = content_length {
                    let percent = (downloaded as f64 / total as f64) * 100.0;
                    log::debug!(
                        "Update download progress: {:.2}% ({}/{} bytes)",
                        percent,
                        downloaded,
                        total
                    );
                } else {
                    log::debug!("Update download progress: {} bytes downloaded", downloaded);
                }
            },
            || {
                log::info!("Update download finished");
            },
        )
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;

    Ok(true)
}

#[tauri::command]
#[cfg(not(target_os = "macos"))]
async fn get_global_shortcut(_app: tauri::AppHandle, shortcut: String) -> Result<String, String> {
    let shortcut = shortcut.replace("CommandOrControl", "Ctrl");
    Ok(shortcut)
}

#[tauri::command]
#[cfg(target_os = "macos")]
async fn get_global_shortcut(_app: tauri::AppHandle, shortcut: String) -> Result<String, String> {
    let shortcut = shortcut.replace("CommandOrControl", "Cmd");
    Ok(shortcut)
}

#[tauri::command]
async fn install_app_update(app: tauri::AppHandle) -> Result<bool, String> {
    use tauri_plugin_updater::UpdaterExt;
    let channel = release_channel::current();
    let endpoint = channel
        .updater_url()
        .parse()
        .map_err(|e| format!("Failed to parse updater endpoint: {e}"))?;

    // Tauri updater ì‚¬ìš© (ì—”ë“œí¬ì¸íŠ¸ëŠ” tauri.conf.jsonì—ì„œ ì„¤ì •, GitHub Releases latest.json)
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|e| format!("Failed to configure updater endpoint: {e}"))?
        .version_comparator(move |current_version, remote| {
            remote.version > current_version
                || (channel == release_channel::ReleaseChannel::Stable
                    && remote.version != current_version)
        })
        .build()
        .map_err(|e| format!("Failed to initialize updater: {e}"))?;

    let update = updater
        .check()
        .await
        .map_err(|e| format!("Failed to check for updates: {e}"))?
        .ok_or("No update available")?;

    // Download and install the update
    // on_chunk: FnMut(chunk_length: usize, content_length: Option<u64>)
    // on_download_finish: FnOnce()
    let mut downloaded = 0u64;
    update
        .download_and_install(
            |chunk_length, content_length| {
                downloaded += chunk_length as u64;
                if let Some(total) = content_length {
                    let percent = (downloaded as f64 / total as f64) * 100.0;
                    log::debug!(
                        "Update download progress: {:.2}% ({}/{} bytes)",
                        percent,
                        downloaded,
                        total
                    );
                } else {
                    log::debug!("Update download progress: {} bytes downloaded", downloaded);
                }
            },
            || {
                log::info!("Update download finished, installing...");
            },
        )
        .await
        .map_err(|e| format!("Failed to download and install update: {e}"))?;

    log::info!("Update installed successfully; restarting launcher");
    app.restart();
}

#[tauri::command]
fn get_app_version(app: tauri::AppHandle) -> Result<String, String> {
    Ok(app.package_info().version.to_string())
}

#[tauri::command]
fn get_release_channel(
    app: tauri::AppHandle,
) -> Result<release_channel::ReleaseChannelDto, String> {
    let channel = release_channel::load(&app)?;
    Ok(channel.into_dto())
}

#[tauri::command]
fn set_release_channel(
    app: tauri::AppHandle,
    channel: release_channel::ReleaseChannel,
) -> Result<release_channel::ReleaseChannelDto, String> {
    release_channel::save(&app, channel)?;
    Ok(channel.into_dto())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(GameState::default())
        .manage(DownloadState::default())
        .manage(PrepareState::default())
        .manage(GameOverlayState::default())
        .manage(discord_presence::DiscordPresenceState::default())
        .manage(lcstats_autosheet::LcStatsAutosheetState::default())
        .manage(downloader::DepotLoginState::default())
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(event, tauri::WindowEvent::CloseRequested { .. })
            {
                close_game_overlay_for_app_exit(window.app_handle());
            }
        })
        .setup(|app| {
            // File logging (AppDataDir/logs/hq-launcher.log)
            logger::init(&app.handle()).map_err(|e| tauri::Error::Setup(e.into()))?;
            if let Ok(versions) = list_installed_versions(app.handle().clone()) {
                for version in versions {
                    if let Ok(root) = version_dir(app.handle(), version) {
                        if let Err(error) = diomedes::remove_retired_mod(&root) {
                            log::warn!("Failed to remove retired Diomedes mod from v{version}: {error}");
                        }
                    }
                }
            }
            if let Ok(app_data) = app.path().app_data_dir() {
                mod_config::init_manifest_cache(&app_data);
            }
            if let Err(e) = restore_stale_vanilla_winhttp_backups(app.handle()) {
                log::warn!("Failed to restore a stale Vanilla Run winhttp.dll backup: {e}");
            }
            // Propagate the installed overlay into every version directory's
            // version.dll so an overlay update is effective without first
            // relaunching each version.
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            if let Err(e) = restage_native_overlay_into_all_versions(app.handle()) {
                log::warn!("Failed to restage native overlay proxy into version dirs: {e}");
            }
            release_channel::load(&app.handle()).map_err(|e| {
                let err: Box<dyn std::error::Error> =
                    Box::new(std::io::Error::new(std::io::ErrorKind::Other, e));
                tauri::Error::Setup(err.into())
            })?;

            if let Ok(cfg) = read_game_overlay_config(app.handle()) {
                sync_game_overlay_runtime_state(app.handle(), &cfg);
                if cfg.general.enabled && cfg.general.use_stream_overlays_api {
                    start_stream_overlays_monitor(app.handle());
                }
                if cfg.general.enabled && cfg.general.obs_capture_armed {
                    match ensure_game_overlay_window(app.handle()) {
                        Ok(window) => {
                            let _ = apply_game_overlay_selector_window_style(&window);
                            set_game_overlay_debug(
                                app.handle(),
                                "OBS capture window restored from saved selector state",
                            );
                        }
                        Err(e) => {
                            log::warn!("Failed to restore OBS capture overlay window: {e}");
                        }
                    }
                }
            }
            register_game_overlay_shortcut(app.handle());
            #[cfg(target_os = "windows")]
            start_game_overlay_input_monitor(app.handle());
            #[cfg(target_os = "windows")]
            start_game_overlay_monitor(app.handle());
            #[cfg(target_os = "windows")]
            start_native_overlay_process_monitor(app.handle());

            // Match Linux's managed Proton setup; startup and first Run share one installer.
            #[cfg(target_os = "macos")]
            {
                let runtime_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = macos_runtime::ensure_runtime(&runtime_app).await {
                        log::warn!("Failed to prepare macOS Wine runtime: {error}");
                    }
                });
            }

            // Startup housekeeping (best-effort, won't block UI):
            // - Disable installed base mods that remote manifest marks as enabled=false
            // - Ensure default config is downloaded if shared config dir is empty
            // - Ensure default overlay modules exist for user editing
            // - Run disablemod/security migrations when needed
            // - Warm the Thunderstore package cache for later update checks
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = ensure_default_game_overlay_modules(&app_handle) {
                    log::warn!("Failed to ensure default overlay modules on startup: {e}");
                }
                if let Err(e) = migrate_disablemod_v4_on_startup(&app_handle).await {
                    log::warn!("Failed to migrate disablemod.json on startup: {e}");
                }
                if let Err(e) =
                    installer::purge_remote_disabled_mods_on_startup(app_handle.clone()).await
                {
                    log::warn!("Failed to disable remote-disabled mods on startup: {e}");
                }
                if let Err(e) = installer::ensure_default_config(app_handle.clone()).await {
                    log::warn!("Failed to ensure default config on startup: {e}");
                }
                if let Err(e) = installer::ensure_pack_specific_configs_on_startup(&app_handle) {
                    log::warn!("Failed to ensure pack-specific configs on startup: {e}");
                }
                match thunderstore_cache_path(&app_handle) {
                    Ok(cache_path) => {
                        let client = reqwest::Client::new();
                        if let Err(e) =
                            thunderstore::fetch_community_packages(&client, &cache_path).await
                        {
                            log::warn!("Failed to warm Thunderstore cache on startup: {e}");
                        }
                    }
                    Err(e) => {
                        log::warn!("Failed to resolve Thunderstore cache path on startup: {e}");
                    }
                }
                #[cfg(target_os = "linux")]
                {
                    if let Err(e) = installer::install_proton_ge_impl(&app_handle).await {
                        log::warn!("Failed to install Proton-GE on startup: {e}");
                    }
                }
            });

            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            download,
            cancel_download,
            prepare_preset,
            cancel_prepare,
            sync_latest_install_from_manifest,
            check_latest_install_manifest_update,
            check_mod_updates,
            apply_mod_updates,
            launch_game,
            launch_game_vanilla,
            launch_game_practice,
            launch_game_preset,
            get_game_status,
            list_running_games,
            stop_game,
            stop_game_instance,
            get_disabled_mods,
            google_lcstats_auth_status,
            google_lcstats_start_oauth,
            google_lcstats_access_token,
            google_lcstats_picker_config,
            google_lcstats_pick_spreadsheet,
            google_lcstats_logout,
            get_lcstats_settings,
            get_lcstats_autosheet_tracking,
            get_lcstats_latest_payload,
            set_lcstats_autosheet_tracking,
            set_lcstats_settings,
            lcstats_autosheet::reset_lcstats_sheet,
            list_lcstats_sheet_names,
            list_lcstats_sheet_infos,
            list_lcstats_spreadsheets,
            apply_disabled_mods,
            set_mod_enabled,
            list_installed_mod_versions,
            get_manifest,
            get_events,
            get_events_enabled,
            set_events_enabled,
            prepare_event,
            clear_selected_event,
            reconcile_selected_event,
            get_practice_mod_list,
            list_installed_versions,
            list_config_files,
            get_config_link_state,
            link_config,
            unlink_config,
            get_config_link_state_for_version,
            link_config_for_version,
            unlink_config_for_version,
            list_config_files_for_mod_for_version,
            list_config_files_for_mod,
            read_config_file,
            open_config_file_for_version,
            read_bepinex_cfg,
            read_bepinex_cfg_for_version,
            set_bepinex_cfg_entry,
            set_bepinex_cfg_entry_for_version,
            write_config_file,
            macos_runtime::get_macos_runtime_status,
            macos_runtime::set_macos_runtime_settings,
            macos_runtime::choose_macos_runtime_path,
            macos_runtime::install_macos_runtime,
            macos_runtime::start_macos_steam,
            get_steam_overlay_config,
            set_steam_overlay_config,
            pick_steam_overlay_path,
            get_game_overlay_config,
            get_game_overlay_modules,
            get_game_overlay_debug_status,
            get_stream_overlays_data,
            get_stream_overlays_ws_url,
            report_game_overlay_frontend_ready,
            report_game_overlay_frontend_info,
            report_game_overlay_frontend_error,
            set_game_overlay_config,
            open_obs_overlay_window,
            close_obs_overlay_window_if_owned,
            close_obs_overlay_window,
            open_game_overlay_modules_folder,
            set_game_overlay_controls_open,
            suspend_game_overlay_controls_for_focus_loss,
            set_game_overlay_file_dialog_active,
            set_game_overlay_input_shortcuts,
            show_game_overlay_end_summary,
            downloader::depot_login,
            downloader::depot_login_start,
            downloader::depot_login_submit_code,
            downloader::depot_get_login_state,
            downloader::depot_logout,
            downloader::depot_download,
            downloader::depot_download_files,
            check_app_update,
            download_app_update,
            install_app_update,
            check_native_overlay_update,
            install_native_overlay_update,
            get_app_version,
            get_release_channel,
            set_release_channel,
            get_game_storage_settings,
            get_selected_run_mode,
            set_selected_run_mode,
            get_selected_version,
            set_selected_version,
            pick_game_storage_dir,
            set_game_storage_dir,
            installer::install_proton_ge,
            installer::get_current_proton_dir,
            delete_installed_version,
            open_custom_layout_docs,
            open_external_url,
            open_version_folder,
            open_downloader_folder,
            open_mod_folder,
            get_global_shortcut,
            discord_presence::set_discord_presence,
            discord_presence::clear_discord_presence
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
