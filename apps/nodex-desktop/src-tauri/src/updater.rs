use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

pub const GITHUB_REPO: &str = "CallMeBossC/Nodex";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UpdaterConfig {
    github_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterSettings {
    pub current_version: String,
    pub repo: String,
    pub has_token: bool,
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
    pub asset_api_url: Option<String>,
    pub asset_digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateDownloadRequest {
    pub asset_name: String,
    pub asset_download_url: Option<String>,
    pub asset_api_url: Option<String>,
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
    pub url: String,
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

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("updater.json")
}

fn load_config(data_dir: &Path) -> UpdaterConfig {
    let path = config_path(data_dir);
    let Ok(text) = fs::read_to_string(&path) else {
        return UpdaterConfig::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save_config(data_dir: &Path, cfg: &UpdaterConfig) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let path = config_path(data_dir);
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("写入更新配置失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, &path).map_err(|e| format!("保存更新配置失败: {e}"))?;
    Ok(())
}

pub fn get_settings(data_dir: &Path) -> UpdaterSettings {
    let cfg = load_config(data_dir);
    let has_token = cfg
        .github_token
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    UpdaterSettings {
        current_version: CURRENT_VERSION.to_string(),
        repo: GITHUB_REPO.to_string(),
        has_token,
    }
}

pub fn set_token(data_dir: &Path, token: Option<String>) -> Result<UpdaterSettings, String> {
    let cleaned = token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let cfg = UpdaterConfig {
        github_token: cleaned,
    };
    save_config(data_dir, &cfg)?;
    Ok(get_settings(data_dir))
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

pub fn check_for_update_blocking(data_dir: &Path) -> Result<UpdateCheckResult, String> {
    let cfg = load_config(data_dir);
    let token = cfg
        .github_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let agent = build_agent(20);
    let mut req = agent
        .get(&url)
        .header("User-Agent", &format!("NodeX/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(tok) = token {
        req = req.header("Authorization", &format!("Bearer {tok}"));
    }

    let mut resp = req
        .call()
        .map_err(|e| format!("无法连接 GitHub Releases API：{e}"))?;
    let status = resp.status().as_u16();
    if status == 404 {
        return Err(if token.is_some() {
            "未找到 Release 或当前 Token 无权访问该私有仓库（请确认已勾选 repo / Contents: Read 权限）".to_string()
        } else {
            "无法读取最新版本（若仓库为私有，请在下方填写只读 GitHub Token；或将仓库改为公开）".to_string()
        });
    }
    if status == 401 || status == 403 {
        return Err(format!(
            "GitHub API 拒绝访问 (HTTP {status})，请检查 Token 是否有效或是否触发频率限制"
        ));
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
        asset_api_url: asset.map(|a| a.url.clone()),
        asset_digest: asset.and_then(|a| a.digest.clone()),
    })
}

fn emit_progress(app: &AppHandle, event: UpdateProgressEvent) {
    let _ = app.emit("update-progress", event);
}

pub fn download_and_install_blocking(
    app: AppHandle,
    data_dir: PathBuf,
    req: UpdateDownloadRequest,
) -> Result<String, String> {
    let cfg = load_config(&data_dir);
    let token = cfg
        .github_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let safe_name = sanitize_asset_name(&req.asset_name);
    let updates_dir = data_dir.join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| format!("创建更新目录失败: {e}"))?;
    let part_path = updates_dir.join(format!("{safe_name}.part"));
    let final_path = updates_dir.join(&safe_name);

    let (download_url, use_api_asset) = match (token, req.asset_api_url.as_deref(), req.asset_download_url.as_deref()) {
        (Some(_), Some(api_url), _) if !api_url.trim().is_empty() => (api_url.trim(), true),
        (_, _, Some(browser_url)) if !browser_url.trim().is_empty() => (browser_url.trim(), false),
        (_, Some(api_url), _) if !api_url.trim().is_empty() => (api_url.trim(), true),
        _ => return Err("未找到可用的安装包下载地址".to_string()),
    };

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
    let mut http_req = agent
        .get(download_url)
        .header("User-Agent", &format!("NodeX/{CURRENT_VERSION}"));
    if use_api_asset {
        http_req = http_req
            .header("Accept", "application/octet-stream")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(tok) = token {
            http_req = http_req.header("Authorization", &format!("Bearer {tok}"));
        }
    }

    let resp = http_req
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
    install_downloaded_asset(&app, &final_path, downloaded, content_len.max(downloaded))?;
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
fn install_downloaded_asset(
    app: &AppHandle,
    dmg_path: &Path,
    downloaded: u64,
    total: u64,
) -> Result<(), String> {
    let saved = dmg_path.to_string_lossy().to_string();
    if let Some(target_app) = detect_macos_app_bundle() {
        emit_progress(
            app,
            UpdateProgressEvent {
                stage: "installing".to_string(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                percent: 100.0,
                message: "正在挂载更新包并准备自动重启…".to_string(),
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
            let pid = std::process::id().to_string();
            let script = r#"
PID="$1"
MNT="$2"
TARGET="$3"
DMG="$4"
BACKUP="${TARGET}.bak"
i=0
while kill -0 "$PID" 2>/dev/null && [ "$i" -lt 60 ]; do
  sleep 0.2
  i=$((i + 1))
done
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

#[cfg(target_os = "windows")]
fn install_downloaded_asset(
    app: &AppHandle,
    installer_path: &Path,
    downloaded: u64,
    total: u64,
) -> Result<(), String> {
    let saved = installer_path.to_string_lossy().to_string();
    emit_progress(
        app,
        UpdateProgressEvent {
            stage: "installing".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 100.0,
            message: "正在启动安装程序并退出当前版本…".to_string(),
            saved_path: Some(saved),
        },
    );

    let is_msi = installer_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("msi"))
        .unwrap_or(false);
    let spawn_res = if is_msi {
        Command::new("msiexec").arg("/i").arg(installer_path).spawn()
    } else {
        Command::new(installer_path).spawn()
    };
    spawn_res.map_err(|e| format!("启动安装程序失败：{e}"))?;
    std::thread::sleep(Duration::from_millis(300));
    app.exit(0);
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn install_downloaded_asset(
    app: &AppHandle,
    installer_path: &Path,
    downloaded: u64,
    total: u64,
) -> Result<(), String> {
    let saved = installer_path.to_string_lossy().to_string();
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
            message: format!("更新包已下载至 {saved}，请手动安装"),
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
        Command::new("cmd")
            .args(["/C", "start", "", trimmed])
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
            url: format!("https://api.github.com/repos/o/r/releases/assets/1"),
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
}
