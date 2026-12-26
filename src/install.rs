// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::{Command, Stdio};

const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");

#[cfg(all(unix, not(target_os = "macos")))]
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

pub(crate) fn run_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first()?.as_str();
    match first {
        "--version" | "-V" => {
            println!(
                "albero {VERSION}\nCopyright (C) 2026 MOLF1 <https://github.com/molf1/albero>\nLicense GPL-3.0-only: <https://www.gnu.org/licenses/gpl-3.0.html>"
            );
            Some(0)
        }
        "--help" | "-h" => {
            println!(
                "Albero — Git history, grown as a living bonsai.\n\n\
                 Usage:\n  \
                 albero                 launch in the current Git repository\n  \
                 albero --config <path> use a config file\n  \
                 albero --dump <COLSxROWS> print one frame as plain text and exit\n  \
                 albero --zoom <x|max>  initial zoom (or dump zoom)\n  \
                 albero --focus <branch> center view (or dump) on a branch\n  \
                 albero register [--quiet] register desktop integration and uninstaller\n  \
                 albero uninstall [--quiet] remove Albero from this computer\n  \
                 albero --version       print version\n  \
                 albero --help          print help\n\n\
                 Controls:\n  \
                 arrows / hjkl          pan\n  \
                 + / -                  zoom\n  \
                 R                      reset view / retry\n  \
                 Home / End             panel top / bottom (Home resets canvas)\n  \
                 n / p                  previous / next commit\n  \
                 Enter                  open inspector\n  \
                 Tab                    switch panel focus\n  \
                 Esc                    close / deselect\n  \
                 F1 / t                 tree only\n  \
                 q / Ctrl+C             quit"
            );
            Some(0)
        }
        "register" => {
            let quiet = args.iter().any(|arg| arg == "--quiet" || arg == "-q");
            match register(quiet) {
                Ok(()) => Some(0),
                Err(err) => {
                    eprintln!("albero: {err}");
                    Some(1)
                }
            }
        }
        "uninstall" => {
            let quiet = args.iter().any(|arg| arg == "--quiet" || arg == "-q");
            match uninstall(quiet) {
                Ok(()) => Some(0),
                Err(err) => {
                    eprintln!("albero: {err}");
                    Some(1)
                }
            }
        }
        _ => None,
    }
}

pub(crate) fn auto_register_if_installed() {
    let Ok(exe) = current_exe() else {
        return;
    };
    if already_registered(&exe) {
        return;
    }
    if receipt_prefixes()
        .iter()
        .any(|prefix| exe_in_prefix(&exe, prefix))
    {
        let _ = register(true);
    }
}

fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

fn current_exe() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|err| format!("cannot locate albero binary: {err}"))?;
    Ok(clean_path(exe.canonicalize().unwrap_or(exe)))
}

#[cfg(windows)]
fn config_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        dirs.push(PathBuf::from(xdg).join("albero"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
        let dir = PathBuf::from(local).join("albero");
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

#[cfg(not(windows))]
fn config_dirs() -> Vec<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        });
    base.into_iter().map(|dir| dir.join("albero")).collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".local").join("share"))
        })
}

fn receipt_prefixes() -> Vec<PathBuf> {
    let mut prefixes = Vec::new();
    for dir in config_dirs() {
        let receipt = dir.join("albero-receipt.json");
        let Ok(text) = fs::read_to_string(receipt) else {
            continue;
        };
        let Some(raw) = json_string(&text, "install_prefix") else {
            continue;
        };
        let unescaped = raw.replace("\\\\", "\\").replace("\\\"", "\"");
        prefixes.push(PathBuf::from(unescaped));
    }
    prefixes
}

fn json_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            out.push('\\');
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn normalize_for_compare(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let text = text.trim_end_matches('\\');
    if cfg!(windows) {
        text.to_ascii_lowercase()
    } else {
        text.to_owned()
    }
}

fn exe_in_prefix(exe: &Path, prefix: &Path) -> bool {
    let Some(parent) = exe.parent() else {
        return false;
    };
    let parent = normalize_for_compare(parent);
    parent == normalize_for_compare(&prefix.join("bin")) || parent == normalize_for_compare(prefix)
}

fn marker_path() -> Option<PathBuf> {
    config_dirs()
        .into_iter()
        .next()
        .map(|dir| dir.join("registered"))
}

#[cfg(all(unix, not(target_os = "macos")))]
const PACKAGE_MARKER: &str = "/usr/share/albero/package-managed";

#[cfg(all(unix, not(target_os = "macos")))]
fn package_managed() -> bool {
    Path::new(PACKAGE_MARKER).exists()
}

fn already_registered(exe: &Path) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    if package_managed() {
        return true;
    }
    marker_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|saved| saved.trim() == normalize_for_compare(exe))
        .unwrap_or(false)
}

fn write_marker(exe: &Path) -> Result<(), String> {
    let Some(path) = marker_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    fs::write(path, normalize_for_compare(exe))
        .map_err(|err| format!("cannot save registration: {err}"))
}

#[cfg(windows)]
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Albero";

#[cfg(windows)]
fn reg_add(key: &str, name: &str, kind: &str, value: &str) -> Result<(), String> {
    let status = Command::new("reg")
        .args(["add", key, "/v", name, "/t", kind, "/d", value, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("reg.exe: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("failed to register `{name}` in Windows"))
    }
}

#[cfg(windows)]
fn register_windows(exe: &Path, dir: &Path) -> Result<(), String> {
    let exe_text = exe.to_string_lossy().to_string();
    let dir_text = dir.to_string_lossy().to_string();
    let uninstall = format!("\"{exe_text}\" uninstall");
    let quiet_uninstall = format!("\"{exe_text}\" uninstall --quiet");
    let icon_path = config_dirs()
        .into_iter()
        .next()
        .map(|dir| dir.join("albero.ico"));
    let mut icon_text = exe_text.clone();
    if let Some(icon_path) = icon_path {
        if let Some(parent) = icon_path.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        if fs::write(&icon_path, ICON_ICO).is_ok() {
            icon_text = icon_path.to_string_lossy().to_string();
        }
    }
    let entries = [
        ("DisplayName", "REG_SZ", "Albero".to_owned()),
        ("DisplayVersion", "REG_SZ", VERSION.to_owned()),
        ("Publisher", "REG_SZ", "molf1".to_owned()),
        ("InstallLocation", "REG_SZ", dir_text.clone()),
        ("DisplayIcon", "REG_SZ", icon_text),
        ("UninstallString", "REG_SZ", uninstall),
        ("QuietUninstallString", "REG_SZ", quiet_uninstall),
        ("NoModify", "REG_DWORD", "1".to_owned()),
        ("NoRepair", "REG_DWORD", "1".to_owned()),
    ];
    for (name, kind, value) in entries {
        reg_add(UNINSTALL_KEY, name, kind, &value)?;
    }
    register_shortcut(exe, dir)?;
    Ok(())
}

#[cfg(windows)]
fn shortcut_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(|dir| {
            PathBuf::from(dir)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Albero.lnk")
        })
}

#[cfg(windows)]
fn register_shortcut(exe: &Path, dir: &Path) -> Result<(), String> {
    let Some(link) = shortcut_path() else {
        return Ok(());
    };
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    let script = r#"$shell = New-Object -ComObject WScript.Shell; $s = $shell.CreateShortcut($env:ALBERO_SHORTCUT); $s.TargetPath = $env:ALBERO_SHORTCUT_EXE; $s.WorkingDirectory = $env:ALBERO_SHORTCUT_DIR; $s.IconLocation = $env:ALBERO_SHORTCUT_EXE; $s.Description = 'Albero'; $s.Save()"#;
    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("ALBERO_SHORTCUT", &link)
        .env("ALBERO_SHORTCUT_EXE", exe)
        .env("ALBERO_SHORTCUT_DIR", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("powershell: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("failed to create Albero shortcut".to_owned())
    }
}

#[cfg(windows)]
fn remove_shortcut() {
    if let Some(link) = shortcut_path() {
        let _ = fs::remove_file(link);
    }
}

#[cfg(windows)]
fn remove_from_user_path(dir: &Path) {
    let script = r#"$dir = $env:ALBERO_UNINSTALL_DIR; if (-not $dir) { exit 0 }; $old = [Environment]::GetEnvironmentVariable('Path','User'); if (-not $old) { exit 0 }; $target = $dir.TrimEnd('\'); $parts = $old -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ne $target) }; $new = $parts -join ';'; if ($new -ne $old) { [Environment]::SetEnvironmentVariable('Path', $new, 'User') }"#;
    let _ = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("ALBERO_UNINSTALL_DIR", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn schedule_delete(exe: &Path, dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let script = r#"Start-Sleep -Seconds 1; Remove-Item -LiteralPath $env:ALBERO_UNINSTALL_EXE -Force -ErrorAction SilentlyContinue; $d = $env:ALBERO_UNINSTALL_DIR; if ($d -and -not (Get-ChildItem -LiteralPath $d -Force -ErrorAction SilentlyContinue)) { Remove-Item -LiteralPath $d -Force -ErrorAction SilentlyContinue }"#;
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("ALBERO_UNINSTALL_EXE", exe)
        .env("ALBERO_UNINSTALL_DIR", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("cannot schedule removal: {err}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Albero\n\
         Comment=Git history, grown as a living bonsai.\n\
         Exec={}\n\
         Icon=albero\n\
         Terminal=true\n\
         Categories=Development;\n\
         StartupNotify=false\n",
        desktop_quote(exe)
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn register_linux(exe: &Path) -> Result<(), String> {
    let Some(data) = data_home() else {
        return Ok(());
    };
    let apps = data.join("applications");
    fs::create_dir_all(&apps).map_err(|err| format!("{}: {err}", apps.display()))?;
    let entry = desktop_entry(exe);
    let desktop = apps.join("albero.desktop");
    fs::write(&desktop, entry).map_err(|err| format!("{}: {err}", desktop.display()))?;
    let icons = data
        .join("icons")
        .join("hicolor")
        .join("256x256")
        .join("apps");
    fs::create_dir_all(&icons).map_err(|err| format!("{}: {err}", icons.display()))?;
    let icon = icons.join("albero.png");
    fs::write(&icon, ICON_PNG).map_err(|err| format!("{}: {err}", icon.display()))?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn unregister_linux() {
    let Some(data) = data_home() else {
        return;
    };
    let _ = fs::remove_file(data.join("applications").join("albero.desktop"));
    let _ = fs::remove_file(
        data.join("icons")
            .join("hicolor")
            .join("256x256")
            .join("apps")
            .join("albero.png"),
    );
}

fn cleanup_metadata() {
    for dir in config_dirs() {
        let _ = fs::remove_file(dir.join("albero-receipt.json"));
        let _ = fs::remove_file(dir.join("registered"));
        let _ = fs::remove_file(dir.join("albero.ico"));
        let _ = fs::remove_dir(&dir);
    }
}

#[cfg(windows)]
fn unregister_windows(dir: &Path) {
    remove_shortcut();
    let _ = Command::new("reg")
        .args(["delete", UNINSTALL_KEY, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    remove_from_user_path(dir);
}

fn register(quiet: bool) -> Result<(), String> {
    let exe = current_exe()?;
    #[cfg(windows)]
    let dir = exe
        .parent()
        .ok_or_else(|| "cannot locate install directory".to_owned())?
        .to_path_buf();
    #[cfg(windows)]
    register_windows(&exe, &dir)?;
    #[cfg(all(unix, not(target_os = "macos")))]
    register_linux(&exe)?;
    write_marker(&exe)?;
    if !quiet {
        println!("Albero {VERSION} registered.");
    }
    Ok(())
}

fn uninstall(quiet: bool) -> Result<(), String> {
    let exe = current_exe()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    if package_managed() {
        return Err(
            "Albero is managed by a system package manager; remove it with your package manager (for example: sudo apt remove albero, sudo dnf remove albero, sudo pacman -R albero, or sudo apk del albero)"
                .to_owned(),
        );
    }
    let dir = exe
        .parent()
        .ok_or_else(|| "cannot locate install directory".to_owned())?
        .to_path_buf();
    cleanup_metadata();
    #[cfg(windows)]
    {
        unregister_windows(&dir);
        schedule_delete(&exe, &dir)?;
    }
    #[cfg(not(windows))]
    {
        #[cfg(not(target_os = "macos"))]
        unregister_linux();
        fs::remove_file(&exe).map_err(|err| format!("cannot remove {}: {err}", exe.display()))?;
        let _ = fs::remove_dir(&dir);
    }
    if !quiet {
        println!("Albero uninstalled.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_install_prefix_from_receipt() {
        let receipt = r#"{"install_prefix":"/home/user/.cargo","install_layout":"flat","binaries":["albero"]}"#;
        assert_eq!(
            json_string(receipt, "install_prefix").as_deref(),
            Some("/home/user/.cargo")
        );
        assert!(exe_in_prefix(
            Path::new("/home/user/.cargo/bin/albero"),
            Path::new("/home/user/.cargo")
        ));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn desktop_entry_launches_in_a_terminal() {
        let entry = desktop_entry(Path::new("/usr/bin/albero"));
        assert!(entry.contains("Terminal=true"));
        assert!(entry.contains("Exec=\"/usr/bin/albero\""));
    }

    #[test]
    fn windows_receipt_prefix_unescapes() {
        let receipt = r#"{"install_prefix":"C:\\Users\\me\\.cargo","version":"0.1.0"}"#;
        let raw = json_string(receipt, "install_prefix").unwrap();
        assert!(raw.contains("\\\\"));
        assert!(raw.replace("\\\\", "\\").contains(r"C:\Users\me\.cargo"));
    }
}
