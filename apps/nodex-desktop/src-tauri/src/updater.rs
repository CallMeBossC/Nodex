use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
#[cfg(target_os = "macos")]
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

pub const GITHUB_REPO: &str = "CallMeBossC/Nodex";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterSettings {
    pub current_version: String,
    pub repo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub has_update: bool,
    pub release_name: String,
    pub release_notes: String,
    pub published_at: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
    pub asset_download_url: Option<String>,
    pub asset_digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateDownloadRequest {
    pub asset_name: String,
    pub asset_download_url: Option<String>,
    pub asset_size: Option<u64>,
    pub asset_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgressEvent {
    pub stage: String, // "downloading" | "verifying" | "installing" | "done" | "error"
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub message: String,
    pub saved_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GhAsset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

pub fn get_settings() -> UpdaterSettings {
    UpdaterSettings {
        current_version: CURRENT_VERSION.to_string(),
        repo: GITHUB_REPO.to_string(),
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let no_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = no_v
        .split(['-', '+'])
        .next()
        .unwrap_or(no_v)
        .trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = match parts.next() {
        Some(p) => p.parse::<u64>().ok()?,
        None => 0,
    };
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => {
            let c = current.trim().trim_start_matches(['v', 'V']);
            let l = latest.trim().trim_start_matches(['v', 'V']);
            !l.is_empty() && l != c
        }
    }
}

pub(crate) fn select_platform_asset<'a>(
    assets: &'a [GhAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GhAsset> {
    let find = |pred: &dyn Fn(&str) -> bool| -> Option<&'a GhAsset> {
        assets.iter().find(|a| pred(&a.name.to_lowercase()))
    };

    match (os, arch) {
        ("macos", "aarch64") => find(&|n| n.ends_with(".dmg") && (n.contains("aarch64") || n.contains("arm64")))
            .or_else(|| find(&|n| n.ends_with(".dmg") && n.contains("macos")))
            .or_else(|| find(&|n| n.ends_with(".dmg"))),
        ("macos", "x86_64") => find(&|n| n.ends_with(".dmg") && (n.contains("x64") || n.contains("x86_64")))
            .or_else(|| find(&|n| n.ends_with(".dmg"))),
        ("macos", _) => find(&|n| n.ends_with(".dmg")),
        ("windows", _) => find(&|n| n.ends_with(".exe") && n.contains("setup") && n.contains("x64"))
            .or_else(|| find(&|n| n.ends_with(".exe") && (n.contains("setup") || n.contains("x64"))))
            .or_else(|| find(&|n| n.ends_with(".exe")))
            .or_else(|| find(&|n| n.ends_with(".msi"))),
        ("linux", _) => find(&|n| n.ends_with(".deb") && (n.contains("amd64") || n.contains("x64")))
            .or_else(|| find(&|n| n.ends_with(".deb")))
            .or_else(|| find(&|n| n.ends_with(".appimage"))),
        _ => None,
    }
}

pub fn sanitize_asset_name(raw: &str) -> String {
    let base = Path::new(raw)
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .next_back()
        .unwrap_or("nodex-update");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' => '_',
            other => other,
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "nodex-update".to_string()
    } else {
        cleaned
    }
}

pub fn verify_sha256_digest(actual_hex: &str, expected_digest: Option<&str>) -> Result<(), String> {
    let Some(expected_raw) = expected_digest.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let expected = expected_raw
        .strip_prefix("sha256:")
        .or_else(|| expected_raw.strip_prefix("SHA256:"))
        .unwrap_or(expected_raw);
    if !actual_hex.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "安装包 SHA-256 校验失败（预期 {}…，实际 {}…）",
            &expected[..expected.len().min(12)],
            &actual_hex[..actual_hex.len().min(12)]
        ));
    }
    Ok(())
}

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    nodex_crypto::install_ring_provider();
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .http_status_as_error(false)
        .build();
    cfg.into()
}

pub fn check_for_update_blocking() -> Result<UpdateCheckResult, String> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let agent = build_agent(20);
    let mut resp = agent
        .get(&url)
        .header("User-Agent", &format!("NodeX/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("无法连接 GitHub Releases API：{e}"))?;
    let status = resp.status().as_u16();
    if status == 404 {
        return Err("未找到已发布的 Release（HTTP 404）".to_string());
    }
    if status == 403 {
        return Err("GitHub API 触发访问限制 (HTTP 403)，请稍后再试".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("检查更新失败 (HTTP {status})"));
    }

    let release: GhRelease = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("解析 GitHub Release 响应失败：{e}"))?;

    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let has_update = is_newer_version(CURRENT_VERSION, &release.tag_name);
    let asset = select_platform_asset(&release.assets, std::env::consts::OS, std::env::consts::ARCH);

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        tag_name: release.tag_name,
        has_update,
        release_name: release.name.unwrap_or_default(),
        release_notes: release.body.unwrap_or_default(),
        published_at: release.published_at.unwrap_or_default(),
        release_url: release.html_url,
        asset_name: asset.map(|a| a.name.clone()),
        asset_size: asset.map(|a| a.size),
        asset_download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_digest: asset.and_then(|a| a.digest.clone()),
    })
}

fn emit_progress(app: &AppHandle, event: UpdateProgressEvent) {
    let _ = app.emit("update-progress", event);
}

pub fn download_and_install_blocking<F>(
    app: AppHandle,
    data_dir: PathBuf,
    req: UpdateDownloadRequest,
    prepare_for_update: F,
) -> Result<String, String>
where
    F: FnOnce(),
{
    let safe_name = sanitize_asset_name(&req.asset_name);
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| format!("创建更新目录失败: {e}"))?;
    let part_path = updates_dir.join(format!("{safe_name}.part"));
    let final_path = updates_dir.join(&safe_name);

    let download_url = req
        .asset_download_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "未找到可用的安装包下载地址".to_string())?;

    emit_progress(
        &app,
        UpdateProgressEvent {
            stage: "downloading".to_string(),
            downloaded_bytes: 0,
            total_bytes: req.asset_size.unwrap_or(0),
            percent: 0.0,
            message: format!("正在下载 {safe_name}…"),
            saved_path: None,
        },
    );

    let agent = build_agent(600);
    let resp = agent
        .get(download_url)
        .header("User-Agent", &format!("NodeX/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("下载安装包失败：{e}"))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("下载安装包失败 (HTTP {status})"));
    }

    let content_len = resp
        .body()
        .content_length()
        .or(req.asset_size)
        .unwrap_or(0);
    let mut reader = resp
        .into_body()
        .into_with_config()
        .limit(MAX_UPDATE_BYTES)
        .reader();

    let mut file = fs::File::create(&part_path).map_err(|e| format!("创建临时文件失败：{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_emit = Instant::now();

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("读取下载流失败：{e}")
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("写入安装包失败：{e}")
        })?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;

        if last_emit.elapsed() >= Duration::from_millis(80)
            || (content_len > 0 && downloaded == content_len)
        {
            let pct = if content_len > 0 {
                ((downloaded as f32 / content_len as f32) * 100.0).min(100.0)
            } else {
                0.0
            };
            emit_progress(
                &app,
                UpdateProgressEvent {
                    stage: "downloading".to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes: content_len,
                    percent: pct,
                    message: format!("正在下载 {safe_name}…"),
                    saved_path: None,
                },
            );
            last_emit = Instant::now();
        }
    }
    file.flush().map_err(|e| format!("刷盘失败：{e}"))?;
    drop(file);

    emit_progress(
        &app,
        UpdateProgressEvent {
            stage: "verifying".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: content_len.max(downloaded),
            percent: 100.0,
            message: "正在校验安装包 SHA-256…".to_string(),
            saved_path: None,
        },
    );

    let actual_hex = hex::encode(hasher.finalize());
    if let Err(e) = verify_sha256_digest(&actual_hex, req.asset_digest.as_deref()) {
        let _ = fs::remove_file(&part_path);
        emit_progress(
            &app,
            UpdateProgressEvent {
                stage: "error".to_string(),
                downloaded_bytes: downloaded,
                total_bytes: content_len.max(downloaded),
                percent: 0.0,
                message: e.clone(),
                saved_path: None,
            },
        );
        return Err(e);
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path).map_err(|e| format!("保存安装包失败：{e}"))?;

    let saved = final_path.to_string_lossy().to_string();
    install_downloaded_asset(
        &app,
        &final_path,
        downloaded,
        content_len.max(downloaded),
        prepare_for_update,
    )?;
    Ok(saved)
}

#[cfg(target_os = "macos")]
fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nodex_write_probe_{}", std::process::id()));
    match fs::File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(target_os = "macos")]
fn detect_macos_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    if app_dir.extension()? != "app" {
        return None;
    }
    let parent = app_dir.parent()?;
    if is_dir_writable(parent) {
        Some(app_dir.to_path_buf())
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn install_downloaded_asset<F>(
    app: &AppHandle,
    dmg_path: &Path,
    downloaded: u64,
    total: u64,
    prepare_for_update: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    let saved = dmg_path.to_string_lossy().to_string();
    if let Some(target_app) = detect_macos_app_bundle() {
        emit_progress(
            app,
            UpdateProgressEvent {
                stage: "installing".to_string(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                percent: 100.0,
                message: "正在关闭远控会话与后台服务，准备自动更新…".to_string(),
                saved_path: Some(saved.clone()),
            },
        );

        let mount_point = std::env::temp_dir().join(format!("nodex_update_{}", std::process::id()));
        let _ = fs::create_dir_all(&mount_point);
        let status = Command::new("/usr/bin/hdiutil")
            .args(["attach", &saved, "-nobrowse", "-readonly", "-mountpoint"])
            .arg(&mount_point)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .status()
            .map_err(|e| format!("挂载 DMG 失败：{e}"))?;

        if status.success() && mount_point.join("NodeX.app").is_dir() {
            prepare_for_update();
            let pid = std::process::id().to_string();
            let script = r#"
PID="$1"
MNT="$2"
TARGET="$3"
DMG="$4"
BACKUP="${TARGET}.bak"
i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 40 ]; do
  sleep 0.2
  i=$((i + 1))
done
if kill -0 "$PID" 2>/dev/null; then
  kill -TERM "$PID" 2>/dev/null || true
  sleep 0.5
  kill -KILL "$PID" 2>/dev/null || true
fi
pkill -TERM -f "$TARGET/Contents/MacOS/" 2>/dev/null || true
sleep 0.3
pkill -KILL -f "$TARGET/Contents/MacOS/" 2>/dev/null || true
rm -rf "$BACKUP"
if [ -d "$TARGET" ]; then
  mv "$TARGET" "$BACKUP" || { hdiutil detach "$MNT" -quiet; exit 1; }
fi
if ditto "$MNT/NodeX.app" "$TARGET"; then
  rm -rf "$BACKUP"
  xattr -dr com.apple.quarantine "$TARGET" 2>/dev/null || true
  hdiutil detach "$MNT" -quiet 2>/dev/null || true
  rm -f "$DMG" 2>/dev/null || true
  open "$TARGET"
else
  if [ -d "$BACKUP" ]; then
    mv "$BACKUP" "$TARGET"
  fi
  hdiutil detach "$MNT" -quiet 2>/dev/null || true
fi
"#;
            let spawned = Command::new("/usr/bin/nohup")
                .args(["/bin/sh", "-c", script, "_", &pid])
                .arg(&mount_point)
                .arg(&target_app)
                .arg(dmg_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if spawned.is_ok() {
                std::thread::sleep(Duration::from_millis(250));
                app.exit(0);
                return Ok(());
            }
            let _ = Command::new("/usr/bin/hdiutil")
                .arg("detach")
                .arg(&mount_point)
                .arg("-quiet")
                .status();
        }
    }

    // Fallback: open DMG for manual drag-install (dev mode or non-writable parent)
    let _ = Command::new("/usr/bin/open").arg(dmg_path).spawn();
    emit_progress(
        app,
        UpdateProgressEvent {
            stage: "done".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 100.0,
            message: "安装包已下载并打开，请拖拽覆盖安装 NodeX.app 后重启".to_string(),
            saved_path: Some(saved),
        },
    );
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
fn windows_update_waiter_script() -> &'static str {
    r#"$targetPid = [int]$args[0]
$installer = $args[1]
$isMsi = ($args[2] -eq '1')
for ($i = 0; $i -lt 40; $i++) {
    if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) { break }
    Start-Sleep -Milliseconds 250
}
if (Get-Process -Id $targetPid -ErrorAction SilentlyContinue) {
    Stop-Process -Id $targetPid -Force -ErrorAction SilentlyContinue
}
Get-Process -Name 'nodex-viewer','nodex-hostd' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400
if ($isMsi) {
    Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/i', $installer)
} else {
    Start-Process -FilePath $installer
}
Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
"#
}

#[cfg(target_os = "windows")]
fn install_downloaded_asset<F>(
    app: &AppHandle,
    installer_path: &Path,
    downloaded: u64,
    total: u64,
    prepare_for_update: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let saved = installer_path.to_string_lossy().to_string();
    emit_progress(
        app,
        UpdateProgressEvent {
            stage: "installing".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 100.0,
            message: "正在关闭远控会话并退出当前版本，随后启动安装程序…".to_string(),
            saved_path: Some(saved),
        },
    );

    prepare_for_update();

    let is_msi = installer_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("msi"))
        .unwrap_or(false);
    let pid = std::process::id().to_string();
    let script_path = std::env::temp_dir().join(format!("nodex_update_{pid}.ps1"));
    let launched_via_ps = fs::write(&script_path, windows_update_waiter_script()).is_ok()
        && Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script_path)
            .arg(&pid)
            .arg(installer_path)
            .arg(if is_msi { "1" } else { "0" })
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .is_ok();

    if !launched_via_ps {
        let _ = fs::remove_file(&script_path);
        let spawn_res = if is_msi {
            Command::new("msiexec").arg("/i").arg(installer_path).spawn()
        } else {
            Command::new(installer_path).spawn()
        };
        spawn_res.map_err(|e| format!("启动安装程序失败：{e}"))?;
    }

    std::thread::sleep(Duration::from_millis(250));
    app.exit(0);
    Ok(())
}

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
fn is_deb_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("deb"))
        .unwrap_or(false)
}

#[cfg(any(not(any(target_os = "macos", target_os = "windows")), test))]
fn is_appimage_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("appimage"))
        .unwrap_or(false)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn find_executable_in_path(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                return true;
            }
        }
    }
    false
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn install_downloaded_asset<F>(
    app: &AppHandle,
    installer_path: &Path,
    downloaded: u64,
    total: u64,
    prepare_for_update: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    use std::os::unix::fs::PermissionsExt;
    use std::process::Stdio;

    let saved = installer_path.to_string_lossy().to_string();
    let pid = std::process::id().to_string();

    // Path 1: AppImage self-replacement when running from a writable AppImage path.
    if is_appimage_path(installer_path) {
        if let Some(target_appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
            let parent_writable = target_appimage
                .parent()
                .map(|dir| {
                    let probe = dir.join(format!(".nodex_write_probe_{pid}"));
                    match fs::File::create(&probe) {
                        Ok(_) => {
                            let _ = fs::remove_file(&probe);
                            true
                        }
                        Err(_) => false,
                    }
                })
                .unwrap_or(false);
            if target_appimage.is_file() && parent_writable {
                emit_progress(
                    app,
                    UpdateProgressEvent {
                        stage: "installing".to_string(),
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        percent: 100.0,
                        message: "正在关闭远控会话并替换 AppImage 更新包…".to_string(),
                        saved_path: Some(saved),
                    },
                );
                prepare_for_update();
                let script = r#"
PID="$1"
NEW="$2"
TARGET="$3"
BACKUP="${TARGET}.bak"
i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 40 ]; do
  sleep 0.2
  i=$((i + 1))
done
if kill -0 "$PID" 2>/dev/null; then
  kill -TERM "$PID" 2>/dev/null || true
  sleep 0.5
  kill -KILL "$PID" 2>/dev/null || true
fi
pkill -TERM -x nodex-viewer 2>/dev/null || true
pkill -TERM -x nodex-hostd 2>/dev/null || true
sleep 0.3
pkill -KILL -x nodex-viewer 2>/dev/null || true
pkill -KILL -x nodex-hostd 2>/dev/null || true
chmod +x "$NEW" || exit 1
rm -f "$BACKUP"
if [ -f "$TARGET" ]; then
  mv "$TARGET" "$BACKUP" || exit 1
fi
if cp "$NEW" "$TARGET" && chmod +x "$TARGET"; then
  rm -f "$BACKUP" "$NEW"
  nohup "$TARGET" >/dev/null 2>&1 &
else
  if [ -f "$BACKUP" ]; then
    mv "$BACKUP" "$TARGET"
  fi
  nohup "$TARGET" >/dev/null 2>&1 &
fi
"#;
                Command::new("nohup")
                    .args(["/bin/sh", "-c", script, "_", &pid])
                    .arg(installer_path)
                    .arg(&target_appimage)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("启动 AppImage 更新脚本失败：{e}"))?;
                std::thread::sleep(Duration::from_millis(250));
                app.exit(0);
                return Ok(());
            }
        }
    }

    // Path 2: .deb automated install via single pkexec elevation (apt-get or dpkg).
    if is_deb_path(installer_path)
        && find_executable_in_path("pkexec")
        && (find_executable_in_path("apt-get") || find_executable_in_path("dpkg"))
    {
        let tmp_deb = std::env::temp_dir().join(format!("nodex_update_{pid}.deb"));
        let copy_ok = fs::copy(installer_path, &tmp_deb).is_ok()
            && fs::set_permissions(&tmp_deb, fs::Permissions::from_mode(0o644)).is_ok();
        if copy_ok {
            let relaunch_bin = std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("/usr/bin/nodex-desktop"));
            emit_progress(
                app,
                UpdateProgressEvent {
                    stage: "installing".to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    percent: 100.0,
                    message: "正在关闭远控会话并请求管理员权限自动安装更新…".to_string(),
                    saved_path: Some(saved.clone()),
                },
            );
            prepare_for_update();
            let script = r#"
PID="$1"
TMP_DEB="$2"
ORIG_DEB="$3"
RELAUNCH="$4"
i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 40 ]; do
  sleep 0.2
  i=$((i + 1))
done
if kill -0 "$PID" 2>/dev/null; then
  kill -TERM "$PID" 2>/dev/null || true
  sleep 0.5
  kill -KILL "$PID" 2>/dev/null || true
fi
pkill -TERM -x nodex-viewer 2>/dev/null || true
pkill -TERM -x nodex-hostd 2>/dev/null || true
sleep 0.3
pkill -KILL -x nodex-viewer 2>/dev/null || true
pkill -KILL -x nodex-hostd 2>/dev/null || true
OK=0
if command -v apt-get >/dev/null 2>&1; then
  if pkexec env DEBIAN_FRONTEND=noninteractive apt-get install -y --allow-downgrades "$TMP_DEB"; then
    OK=1
  fi
elif command -v dpkg >/dev/null 2>&1; then
  if pkexec dpkg -i "$TMP_DEB"; then
    OK=1
  fi
fi
rm -f "$TMP_DEB"
if [ "$OK" -eq 1 ]; then
  rm -f "$ORIG_DEB"
  if [ -x /usr/bin/nodex-desktop ]; then
    RELAUNCH="/usr/bin/nodex-desktop"
  fi
  nohup "$RELAUNCH" >/dev/null 2>&1 &
else
  xdg-open "$(dirname "$ORIG_DEB")" >/dev/null 2>&1 || true
  if [ -x "$RELAUNCH" ]; then
    nohup "$RELAUNCH" >/dev/null 2>&1 &
  fi
fi
"#;
            let spawned = Command::new("nohup")
                .args(["/bin/sh", "-c", script, "_", &pid])
                .arg(&tmp_deb)
                .arg(installer_path)
                .arg(&relaunch_bin)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if spawned.is_ok() {
                std::thread::sleep(Duration::from_millis(250));
                app.exit(0);
                return Ok(());
            }
            let _ = fs::remove_file(&tmp_deb);
        }
    }

    // Path 3: Fallback when pkexec is unavailable or package format is unknown.
    if let Some(dir) = installer_path.parent() {
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
    emit_progress(
        app,
        UpdateProgressEvent {
            stage: "done".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 100.0,
            message: format!(
                "更新包已下载至 {saved}，当前系统未检测到 pkexec 自动提权工具，请手动安装"
            ),
            saved_path: Some(saved),
        },
    );
    Ok(())
}

pub fn open_release_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://github.com/") {
        return Err("仅允许打开 github.com 的 Release 链接".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("打开浏览器失败：{e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("打开浏览器失败：{e}"))?;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("打开浏览器失败：{e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_asset(name: &str) -> GhAsset {
        GhAsset {
            name: name.to_string(),
            size: 1024,
            browser_download_url: format!("https://github.com/o/r/releases/download/v0.1.1/{name}"),
            digest: None,
        }
    }

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("v0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_semver("V1.2.3-beta.1+build"), Some((1, 2, 3)));
        assert_eq!(parse_semver("2.5"), Some((2, 5, 0)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.9", "0.2.0"));
        assert!(!is_newer_version("0.1.1", "v0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }

    #[test]
    fn platform_asset_selection() {
        let assets = vec![
            mk_asset("NodeX_0.1.1_linux_amd64.deb"),
            mk_asset("NodeX_0.1.1_macos_aarch64.dmg"),
            mk_asset("NodeX_0.1.1_windows_x64-setup.exe"),
        ];
        assert_eq!(
            select_platform_asset(&assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("NodeX_0.1.1_macos_aarch64.dmg")
        );
        assert_eq!(
            select_platform_asset(&assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("NodeX_0.1.1_windows_x64-setup.exe")
        );
        assert_eq!(
            select_platform_asset(&assets, "linux", "x86_64").map(|a| a.name.as_str()),
            Some("NodeX_0.1.1_linux_amd64.deb")
        );
    }

    #[test]
    fn sha256_digest_verification() {
        let hash = "abcdef0123456789";
        assert!(verify_sha256_digest(hash, None).is_ok());
        assert!(verify_sha256_digest(hash, Some("sha256:abcdef0123456789")).is_ok());
        assert!(verify_sha256_digest(hash, Some("SHA256:ABCDEF0123456789")).is_ok());
        assert!(verify_sha256_digest(hash, Some("sha256:0000000000000000")).is_err());
    }

    #[test]
    fn windows_waiter_script_is_ascii_and_handles_cleanup() {
        let script = windows_update_waiter_script();
        assert!(script.is_ascii(), "PowerShell waiter script must be pure ASCII");
        assert!(script.contains("$targetPid"));
        assert!(script.contains("nodex-viewer"));
        assert!(script.contains("nodex-hostd"));
        assert!(script.contains("msiexec.exe"));
        assert!(script.contains("Remove-Item"));
    }

    #[test]
    fn linux_package_extension_detection() {
        assert!(is_deb_path(Path::new("/tmp/NodeX_1.0.4_linux_amd64.deb")));
        assert!(is_deb_path(Path::new("/tmp/NodeX.DEB")));
        assert!(!is_deb_path(Path::new("/tmp/NodeX.AppImage")));

        assert!(is_appimage_path(Path::new("/tmp/NodeX.AppImage")));
        assert!(is_appimage_path(Path::new("/tmp/nodex.appimage")));
        assert!(!is_appimage_path(Path::new("/tmp/NodeX.deb")));
    }
}
