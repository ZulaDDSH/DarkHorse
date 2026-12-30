use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
#[cfg(windows)]
use tokio::process::Command;

use crate::instructions::resolve_home_dir;

#[cfg(any(windows, test))]
const MAX_WINDOWS: usize = 60;
#[cfg(windows)]
const MAX_SCREENSHOT_PREVIEW_BYTES: usize = 2_500_000;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerUseSettings {
    pub enabled: bool,
    pub allow_input: bool,
    pub require_confirmation: bool,
    pub screenshot_retention: usize,
}

impl Default for ComputerUseSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            allow_input: false,
            require_confirmation: true,
            screenshot_retention: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerUseStatus {
    pub platform: String,
    pub available: bool,
    pub settings: ComputerUseSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsWindowInfo {
    pub pid: u32,
    pub process_name: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerScreenshotResult {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: usize,
    pub data_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ComputerInputAction {
    Click {
        x: i32,
        y: i32,
        button: Option<String>,
    },
    Scroll {
        delta: i32,
    },
    TypeText {
        text: String,
    },
    Hotkey {
        keys: String,
    },
}

fn config_path_at(base_dir: &Path) -> PathBuf {
    base_dir.join("computer-use.json")
}

#[cfg(windows)]
fn screenshots_dir_at(base_dir: &Path) -> PathBuf {
    base_dir.join("computer-use").join("screenshots")
}

pub fn default_base_dir() -> PathBuf {
    resolve_home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".darkhorse")
}

pub fn load_settings_at(base_dir: &Path) -> ComputerUseSettings {
    let path = config_path_at(base_dir);
    let Ok(bytes) = std::fs::read(&path) else {
        return ComputerUseSettings::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_settings_at(
    base_dir: &Path,
    mut settings: ComputerUseSettings,
) -> Result<ComputerUseSettings, String> {
    if !settings.enabled {
        settings.allow_input = false;
    }
    settings.screenshot_retention = settings.screenshot_retention.clamp(1, 50);
    std::fs::create_dir_all(base_dir)
        .map_err(|err| format!("failed to create config dir: {err}"))?;
    let json = serde_json::to_vec_pretty(&settings)
        .map_err(|err| format!("failed to serialize computer-use settings: {err}"))?;
    std::fs::write(config_path_at(base_dir), json)
        .map_err(|err| format!("failed to save computer-use settings: {err}"))?;
    Ok(settings)
}

pub fn get_status_at(base_dir: &Path) -> ComputerUseStatus {
    let settings = load_settings_at(base_dir);
    ComputerUseStatus {
        platform: std::env::consts::OS.to_owned(),
        available: cfg!(windows),
        settings,
    }
}

#[cfg(windows)]
async fn run_powershell(script: &str) -> Result<String, String> {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    cmd.creation_flags(0x0800_0000);
    let out = cmd
        .output()
        .await
        .map_err(|err| format!("failed to launch powershell: {err}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            "computer-use helper exited with an error".to_owned()
        } else {
            stderr
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(any(windows, test))]
fn parse_windows_json(raw: &str) -> Vec<OsWindowInfo> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(list) = serde_json::from_str::<Vec<OsWindowInfo>>(trimmed) {
        return list.into_iter().take(MAX_WINDOWS).collect();
    }
    if let Ok(single) = serde_json::from_str::<OsWindowInfo>(trimmed) {
        return vec![single];
    }
    Vec::new()
}

#[cfg_attr(not(windows), allow(clippy::unused_async))]
pub async fn list_visible_windows(base_dir: &Path) -> Result<Vec<OsWindowInfo>, String> {
    let settings = load_settings_at(base_dir);
    if !settings.enabled {
        return Err("Computer Use is disabled. Enable it in Settings -> Computer Use.".to_owned());
    }
    #[cfg(windows)]
    {
        let script = r"
$items = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -ne '' } |
  Sort-Object ProcessName |
  Select-Object -First 60 @{N='pid';E={[int]$_.Id}}, @{N='process_name';E={$_.ProcessName}}, @{N='title';E={$_.MainWindowTitle}}
if ($items) { $items | ConvertTo-Json -Compress } else { '[]' }
";
        let stdout = run_powershell(script).await?;
        Ok(parse_windows_json(&stdout))
    }
    #[cfg(not(windows))]
    {
        Err("OS window listing is currently supported on Windows.".to_owned())
    }
}

#[cfg_attr(not(windows), allow(clippy::unused_async))]
pub async fn focus_window(base_dir: &Path, pid: u32) -> Result<String, String> {
    let settings = load_settings_at(base_dir);
    if !settings.enabled {
        return Err("Computer Use is disabled. Enable it in Settings -> Computer Use.".to_owned());
    }
    #[cfg(windows)]
    {
        let script = format!(
            r#"
$p = Get-Process -Id {pid} -ErrorAction Stop
$h = $p.MainWindowHandle
if ($h -eq 0) {{ throw 'Process has no visible main window' }}
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class DhWin {{ [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd); [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow); }}'
[DhWin]::ShowWindowAsync($h, 9) | Out-Null
[DhWin]::SetForegroundWindow($h) | Out-Null
Write-Output $p.MainWindowTitle
"#
        );
        let title = run_powershell(&script).await?;
        Ok(format!("Focused window: {title}"))
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Err("Window focusing is currently supported on Windows.".to_owned())
    }
}

#[cfg(windows)]
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(windows)]
fn prune_old_screenshots(dir: &Path, keep: usize) {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = read_dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((path, modified))
        })
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (old_path, _) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(old_path);
    }
}

#[cfg_attr(not(windows), allow(clippy::unused_async))]
pub async fn capture_screen(base_dir: &Path) -> Result<ComputerScreenshotResult, String> {
    let settings = load_settings_at(base_dir);
    if !settings.enabled {
        return Err("Computer Use is disabled. Enable it in Settings -> Computer Use.".to_owned());
    }
    #[cfg(windows)]
    {
        let dir = screenshots_dir_at(base_dir);
        std::fs::create_dir_all(&dir)
            .map_err(|err| format!("failed to create screenshot dir: {err}"))?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let out_path = dir.join(format!("screen-{ts}.png"));
        let escaped = out_path.display().to_string().replace('\'', "''");
        let script = format!(
            r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$bmp.Save('{escaped}', [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$bmp.Dispose()
Write-Output "$($bounds.Width)x$($bounds.Height)"
"#
        );
        let dims = run_powershell(&script).await?;
        let (width, height) = dims
            .split_once('x')
            .and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?)))
            .unwrap_or((0, 0));
        let bytes = std::fs::read(&out_path)
            .map_err(|err| format!("failed to read captured screenshot: {err}"))?;
        let size_bytes = bytes.len();
        let data_url = if size_bytes <= MAX_SCREENSHOT_PREVIEW_BYTES {
            Some(format!("data:image/png;base64,{}", encode_base64(&bytes)))
        } else {
            None
        };
        prune_old_screenshots(&dir, settings.screenshot_retention);
        Ok(ComputerScreenshotResult {
            path: out_path.display().to_string(),
            width,
            height,
            size_bytes,
            data_url,
        })
    }
    #[cfg(not(windows))]
    {
        Err("Screen capture is currently supported on Windows.".to_owned())
    }
}

#[cfg_attr(not(windows), allow(clippy::unused_async))]
pub async fn execute_input(
    base_dir: &Path,
    action: ComputerInputAction,
    confirmed: bool,
) -> Result<String, String> {
    let settings = load_settings_at(base_dir);
    if !settings.enabled || !settings.allow_input {
        return Err(
            "Computer Use input is disabled. Enable both Computer Use and Mouse/Keyboard Input in Settings."
                .to_owned(),
        );
    }
    if settings.require_confirmation && !confirmed {
        return Err(
            "Confirmation is required before executing Computer Use input actions.".to_owned(),
        );
    }
    #[cfg(windows)]
    {
        match action {
            ComputerInputAction::Click { x, y, button } => {
                let is_right = button
                    .as_deref()
                    .is_some_and(|b| b.eq_ignore_ascii_case("right"));
                let (down, up) = if is_right {
                    (0x0008, 0x0010)
                } else {
                    (0x0002, 0x0004)
                };
                let script = format!(
                    r#"
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class DhInput {{ [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y); [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, uint dx, uint dy, uint dwData, int dwExtraInfo); }}'
[DhInput]::SetCursorPos({x}, {y}) | Out-Null
[DhInput]::mouse_event({down}, 0, 0, 0, 0)
[DhInput]::mouse_event({up}, 0, 0, 0, 0)
"#
                );
                let _ = run_powershell(&script).await?;
                Ok(format!("Clicked at ({x}, {y})"))
            }
            ComputerInputAction::Scroll { delta } => {
                let clamped = delta.clamp(-2400, 2400);
                let script = format!(
                    r#"
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class DhScroll {{ [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, uint dx, uint dy, int dwData, int dwExtraInfo); }}'
[DhScroll]::mouse_event(0x0800, 0, 0, {clamped}, 0)
"#
                );
                let _ = run_powershell(&script).await?;
                Ok(format!("Scrolled by {clamped}"))
            }
            ComputerInputAction::TypeText { text } => {
                let sanitized = text
                    .chars()
                    .take(500)
                    .map(|ch| match ch {
                        '+' | '^' | '%' | '~' | '(' | ')' | '{' | '}' | '[' | ']' => {
                            format!("{{{ch}}}")
                        }
                        '\'' => "''".to_owned(),
                        _ => ch.to_string(),
                    })
                    .collect::<String>();
                let script = format!(
                    "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{sanitized}')"
                );
                let _ = run_powershell(&script).await?;
                Ok("Typed text".to_owned())
            }
            ComputerInputAction::Hotkey { keys } => {
                let escaped = keys
                    .chars()
                    .take(64)
                    .collect::<String>()
                    .replace('\'', "''");
                let script = format!(
                    "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{escaped}')"
                );
                let _ = run_powershell(&script).await?;
                Ok(format!("Sent hotkey {keys}"))
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err("Computer Use input is currently supported on Windows.".to_owned())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_locked_down_and_persist_cleanly() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let defaults = load_settings_at(tmp.path());
        assert!(!defaults.enabled);
        assert!(!defaults.allow_input);
        assert!(defaults.require_confirmation);

        let saved = save_settings_at(
            tmp.path(),
            ComputerUseSettings {
                enabled: true,
                allow_input: true,
                require_confirmation: true,
                screenshot_retention: 15,
            },
        )
        .expect("save");
        assert!(saved.enabled);
        assert!(saved.allow_input);

        let disabled = save_settings_at(
            tmp.path(),
            ComputerUseSettings {
                enabled: false,
                allow_input: true,
                require_confirmation: true,
                screenshot_retention: 15,
            },
        )
        .expect("disable");
        assert!(!disabled.enabled);
        assert!(!disabled.allow_input);
    }

    #[test]
    fn parses_single_and_array_window_json() {
        let arr = parse_windows_json(
            r#"[{"pid":123,"process_name":"Code","title":"DarkHorse"},{"pid":456,"process_name":"chrome","title":"GitHub"}]"#,
        );
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0].pid, 123);

        let single = parse_windows_json(r#"{"pid":789,"process_name":"notepad","title":"Notes"}"#);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].process_name, "notepad");
    }

    #[tokio::test]
    async fn blocks_actions_when_disabled_or_unconfirmed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let err = execute_input(
            tmp.path(),
            ComputerInputAction::Click {
                x: 10,
                y: 10,
                button: None,
            },
            true,
        )
        .await;
        assert!(err.is_err());

        save_settings_at(
            tmp.path(),
            ComputerUseSettings {
                enabled: true,
                allow_input: true,
                require_confirmation: true,
                screenshot_retention: 5,
            },
        )
        .expect("enable");
        let unconfirmed = execute_input(
            tmp.path(),
            ComputerInputAction::Click {
                x: 10,
                y: 10,
                button: None,
            },
            false,
        )
        .await;
        assert!(unconfirmed.is_err());
    }
}
