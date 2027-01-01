//! Self-update engine backed by GitHub Releases (`releases/latest`):
//! - Semantic version comparison (`vX.Y.Z` / `X.Y.Z`)
//! - Automatic Windows Registry system proxy detection + optional mirror prefix
//! - Streaming download with atomic progress & strict `SHA256SUMS.txt` verification
//! - Automatic Installer (`unins000.exe` -> Inno Setup `/SILENT`) vs Portable (journaled file swap)

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const APP_VERSION: &str = env!("PEEK_APP_VERSION");
pub const RELEASES_PAGE_URL: &str = "https://github.com/lj2514321/peek_rs/releases";
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/lj2514321/peek_rs/releases/latest";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Installer,
    Portable,
}

impl InstallKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Installer => "安装版",
            Self::Portable => "便携版",
        }
    }
}

pub fn detect_install_kind() -> InstallKind {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("unins000.exe").is_file()))
        .map(|is_inst| {
            if is_inst {
                InstallKind::Installer
            } else {
                InstallKind::Portable
            }
        })
        .unwrap_or(InstallKind::Portable)
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub html_url: String,
    pub body: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub sha256sums_url: Option<String>,
    pub install_kind: InstallKind,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: u64,
        speed_bps: u64,
    },
    Verifying(ReleaseInfo),
    Installing(ReleaseInfo),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct UpdateState {
    pub install_kind: InstallKind,
    pub status: UpdateStatus,
    pub modal_open: bool,
    pub banner_dismissed: bool,
}

impl UpdateState {
    pub fn new(install_kind: InstallKind) -> Self {
        Self {
            install_kind,
            status: UpdateStatus::Idle,
            modal_open: false,
            banner_dismissed: false,
        }
    }

    pub fn active_release(&self) -> Option<&ReleaseInfo> {
        match &self.status {
            UpdateStatus::Available(r)
            | UpdateStatus::Downloading { release: r, .. }
            | UpdateStatus::Verifying(r)
            | UpdateStatus::Installing(r) => Some(r),
            _ => None,
        }
    }

    pub fn has_badge(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Available(_)
                | UpdateStatus::Downloading { .. }
                | UpdateStatus::Verifying(_)
                | UpdateStatus::Installing(_)
        )
    }

    pub fn show_banner(&self) -> bool {
        matches!(self.status, UpdateStatus::Available(_))
            && !self.banner_dismissed
            && !self.modal_open
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking
                | UpdateStatus::Downloading { .. }
                | UpdateStatus::Verifying(_)
                | UpdateStatus::Installing(_)
        )
    }
}

pub struct UpdateDownloadHandle {
    pub downloaded: AtomicU64,
    pub total: AtomicU64,
    pub verifying: AtomicBool,
    cancelled: AtomicBool,
    cancel_signal: tokio::sync::Notify,
    pub started_at: Instant,
}

impl UpdateDownloadHandle {
    pub fn new(total: u64) -> Self {
        Self {
            downloaded: AtomicU64::new(0),
            total: AtomicU64::new(total),
            verifying: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            cancel_signal: tokio::sync::Notify::new(),
            started_at: Instant::now(),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.cancel_signal.notify_one();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct GhAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    match (parse_semver(current), parse_semver(remote)) {
        (Some(cur), Some(rem)) => rem > cur,
        _ => false,
    }
}

pub fn parse_proxy_server_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let pick_entry = if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        for part in trimmed.split(';').map(str::trim) {
            if let Some(v) = part.strip_prefix("https=") {
                https_val = Some(v.trim());
            } else if let Some(v) = part.strip_prefix("http=") {
                http_val = Some(v.trim());
            }
        }
        https_val.or(http_val)?
    } else {
        trimmed
    };
    if pick_entry.is_empty() {
        return None;
    }
    if pick_entry.starts_with("http://")
        || pick_entry.starts_with("https://")
        || pick_entry.starts_with("socks5://")
        || pick_entry.starts_with("socks5h://")
    {
        Some(pick_entry.to_string())
    } else {
        Some(format!("http://{pick_entry}"))
    }
}

pub fn detect_windows_proxy() -> Option<String> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(val) = std::env::var(key) {
            if let Some(parsed) = parse_proxy_server_string(&val) {
                return Some(parsed);
            }
        }
    }
    #[cfg(windows)]
    {
        read_windows_registry_proxy()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn read_windows_registry_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_DWORD, REG_SZ,
    };

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\0"
        .encode_utf16()
        .collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 || hkey.is_null() {
        return None;
    }

    let result = (|| {
        let enable_name: Vec<u16> = "ProxyEnable\0".encode_utf16().collect();
        let mut reg_type = 0u32;
        let mut enabled = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok_enable = unsafe {
            RegQueryValueExW(
                hkey,
                enable_name.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                (&mut enabled as *mut u32).cast::<u8>(),
                &mut size,
            )
        };
        if ok_enable != 0 || reg_type != REG_DWORD || enabled == 0 {
            return None;
        }

        let server_name: Vec<u16> = "ProxyServer\0".encode_utf16().collect();
        let mut buf = vec![0u16; 512];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok_srv = unsafe {
            RegQueryValueExW(
                hkey,
                server_name.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                buf.as_mut_ptr().cast::<u8>(),
                &mut byte_len,
            )
        };
        if ok_srv != 0 || reg_type != REG_SZ || byte_len < 2 {
            return None;
        }
        let u16_len = (byte_len as usize) / 2;
        let raw = String::from_utf16_lossy(&buf[..u16_len])
            .trim_end_matches('\0')
            .to_string();
        parse_proxy_server_string(&raw)
    })();

    unsafe {
        RegCloseKey(hkey);
    }
    result
}

pub fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("PEeK/{APP_VERSION}"))
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(12));
    if let Some(proxy_url) = detect_windows_proxy() {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            builder = builder.proxy(proxy);
        }
    }
    builder
        .build()
        .map_err(|e| format!("初始化更新网络客户端失败：{e}"))
}

pub fn apply_mirror_prefix(url: &str, mirror_prefix: &str) -> String {
    let prefix = mirror_prefix.trim();
    if prefix.is_empty()
        || (!prefix.starts_with("http://") && !prefix.starts_with("https://"))
    {
        return url.to_string();
    }
    let clean_prefix = prefix.trim_end_matches('/');
    format!("{clean_prefix}/{url}")
}

pub fn parse_sha256sums(content: &str, filename: &str) -> Option<String> {
    let target = filename.trim();
    for line in content.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && name.eq_ignore_ascii_case(target)
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub(crate) fn select_release_assets(
    assets: &[GhAsset],
    kind: InstallKind,
) -> Option<(&GhAsset, Option<&GhAsset>)> {
    let suffix = match kind {
        InstallKind::Installer => "-setup.exe",
        InstallKind::Portable => "-portable.zip",
    };
    let main = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(suffix))?;
    let sums = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));
    Some((main, sums))
}

pub async fn check_for_update(
    current_version: &str,
    install_kind: InstallKind,
) -> Result<Option<ReleaseInfo>, String> {
    let client = build_http_client(Duration::from_secs(20))?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("无法连接 GitHub 检查更新：{e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API 返回异常状态：{}", resp.status()));
    }
    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("解析发布信息失败：{e}"))?;

    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    if !is_newer_version(current_version, &rel.tag_name) {
        return Ok(None);
    }

    let (asset, sums) = select_release_assets(&rel.assets, install_kind)
        .ok_or_else(|| format!("最新版本 {} 暂未包含适用于{}的安装包", rel.tag_name, install_kind.label()))?;

    Ok(Some(ReleaseInfo {
        version: rel.tag_name.trim_start_matches(['v', 'V']).to_string(),
        tag_name: rel.tag_name,
        html_url: rel.html_url,
        body: rel.body,
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        sha256sums_url: sums.map(|s| s.browser_download_url.clone()),
        install_kind,
    }))
}

pub fn update_temp_dir() -> PathBuf {
    std::env::temp_dir().join("PEeK-update")
}

pub async fn download_and_verify(
    release: ReleaseInfo,
    mirror_prefix: String,
    handle: Arc<UpdateDownloadHandle>,
) -> Result<PathBuf, String> {
    let client = build_http_client(Duration::from_secs(300))?;
    download_into(&client, &release, &mirror_prefix, &handle, &update_temp_dir()).await
}

async fn download_into(
    client: &reqwest::Client,
    release: &ReleaseInfo,
    mirror_prefix: &str,
    handle: &UpdateDownloadHandle,
    temp_dir: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(temp_dir).map_err(|e| format!("创建临时下载目录失败：{e}"))?;
    // Each attempt owns its file, including when two PEeK instances coexist.
    let extension = match release.install_kind {
        InstallKind::Installer => "exe",
        InstallKind::Portable => "zip",
    };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_nanos();
    let dest = temp_dir.join(format!("PEeK-{}-{stamp}.{extension}", std::process::id()));
    let file = File::create_new(&dest).map_err(|e| format!("创建临时文件失败：{e}"))?;
    let result = tokio::select! {
        biased;
        _ = handle.cancel_signal.notified() => Err("已取消下载".to_string()),
        result = transfer_and_verify(client, release, mirror_prefix, handle, file) => result,
    };
    // The transfer future (and its open file) has been dropped before removal.
    if result.is_err() || handle.is_cancelled() {
        let _ = fs::remove_file(&dest);
        return Err(result.err().unwrap_or_else(|| "已取消下载".to_string()));
    }
    Ok(dest)
}

async fn transfer_and_verify(
    client: &reqwest::Client,
    release: &ReleaseInfo,
    mirror_prefix: &str,
    handle: &UpdateDownloadHandle,
    mut file: File,
) -> Result<(), String> {
    let download_url = apply_mirror_prefix(&release.asset_url, mirror_prefix);
    let mut resp = client
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("下载更新包失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载服务器返回异常状态：{}", resp.status()));
    }

    let content_len = resp.content_length().unwrap_or(release.asset_size);
    handle.total.store(content_len, Ordering::Relaxed);

    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("下载流中断：{e}"))?
    {
        if handle.is_cancelled() {
            return Err("已取消下载".to_string());
        }
        file.write_all(&chunk).map_err(|e| format!("写入更新包失败：{e}"))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        handle.downloaded.store(downloaded, Ordering::Relaxed);
    }
    file.flush().map_err(|e| format!("刷写更新包失败：{e}"))?;
    drop(file);
    handle.verifying.store(true, Ordering::Relaxed);

    let actual_hex = hex::encode(hasher.finalize());

    let sums_url = release
        .sha256sums_url
        .as_deref()
        .ok_or_else(|| "发布页缺少 SHA256SUMS.txt 校验文件，已拒绝安装".to_string())?;
    let sums_text = fetch_sha256sums_text(client, sums_url, mirror_prefix).await?;
    let expected_hex = parse_sha256sums(&sums_text, &release.asset_name).ok_or_else(|| {
        format!("SHA256SUMS.txt 中未找到 {} 的校验值，已拒绝安装", release.asset_name)
    })?;
    if actual_hex != expected_hex {
        return Err(format!(
            "SHA-256 校验失败（已删除临时文件）：期望 {}，实际 {}",
            &expected_hex[..12],
            &actual_hex[..12]
        ));
    }

    Ok(())
}

async fn fetch_sha256sums_text(
    client: &reqwest::Client,
    sums_url: &str,
    mirror_prefix: &str,
) -> Result<String, String> {
    let mirrored = apply_mirror_prefix(sums_url, mirror_prefix);
    if let Ok(resp) = client.get(&mirrored).send().await {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                return Ok(text);
            }
        }
    }
    if mirrored != sums_url {
        let resp = client
            .get(sums_url)
            .send()
            .await
            .map_err(|e| format!("下载 SHA256SUMS.txt 失败：{e}"))?;
        if resp.status().is_success() {
            return resp
                .text()
                .await
                .map_err(|e| format!("读取 SHA256SUMS.txt 失败：{e}"));
        }
        return Err(format!("下载 SHA256SUMS.txt 返回异常状态：{}", resp.status()));
    }
    Err("下载 SHA256SUMS.txt 失败".to_string())
}

fn portable_swap_script_body() -> &'static str {
    include_str!("../../../scripts/apply_portable_update.ps1")
}

pub fn launch_update_and_prepare_exit(
    release: &ReleaseInfo,
    verified_path: &Path,
) -> Result<(), String> {
    match release.install_kind {
        InstallKind::Installer => {
            let mut cmd = Command::new(verified_path);
            cmd.args([
                "/SP-",
                "/SILENT",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
                "/NORESTART",
            ]);
            cmd.spawn()
                .map_err(|e| format!("启动安装程序失败：{e}"))?;
            Ok(())
        }
        InstallKind::Portable => {
            let current_exe =
                std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{e}"))?;
            let target_dir = current_exe
                .parent()
                .ok_or_else(|| "无法获取当前程序目录".to_string())?;
            let pid = std::process::id();
            let temp_dir = update_temp_dir();
            let stage_dir = temp_dir.join(format!("stage_{pid}"));
            let _ = fs::remove_dir_all(&stage_dir);
            fs::create_dir_all(&stage_dir).map_err(|e| format!("创建解压目录失败：{e}"))?;

            let mut tar_cmd = Command::new("tar.exe");
            tar_cmd
                .arg("-xf")
                .arg(verified_path)
                .arg("-C")
                .arg(&stage_dir);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                tar_cmd.creation_flags(CREATE_NO_WINDOW);
            }
            let status = tar_cmd
                .status()
                .map_err(|e| format!("调用 tar.exe 解压更新包失败：{e}"))?;
            if !status.success() {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err(format!("解压便携包失败（退出码 {status}）"));
            }
            if !stage_dir.join("PEeK.exe").is_file() {
                let _ = fs::remove_dir_all(&stage_dir);
                return Err("解压后的便携包中缺少 PEeK.exe".to_string());
            }

            let script_path = temp_dir.join(format!("apply_update_{pid}.ps1"));
            fs::write(&script_path, portable_swap_script_body())
                .map_err(|e| format!("写入更新脚本失败：{e}"))?;

            let mut ps_cmd = Command::new("powershell.exe");
            ps_cmd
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
                .arg("-WaitPid")
                .arg(pid.to_string())
                .arg("-StageDir")
                .arg(&stage_dir)
                .arg("-TargetDir")
                .arg(target_dir)
                .arg("-ZipPath")
                .arg(verified_path);
            if let Some(dir) = peek_storage::data_dir() {
                let logs = dir.join("logs");
                if fs::create_dir_all(&logs).is_ok() {
                    ps_cmd.arg("-LogPath").arg(logs.join("apply_update.log"));
                }
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                ps_cmd.creation_flags(CREATE_NO_WINDOW);
            }
            ps_cmd
                .spawn()
                .map_err(|e| format!("启动后台更新脚本失败：{e}"))?;
            Ok(())
        }
    }
}

pub fn cleanup_stale_backup() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bak = dir.join("PEeK.exe.old");
            if bak.is_file() {
                let _ = fs::remove_file(bak);
            }
        }
    }
}

pub fn open_in_browser(url: &str) {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd.spawn();
}

pub fn format_bytes_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regression_tests::{release, TestDir};

    async fn cancel_stalled_response(verifying: bool) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let dir = TestDir::new(if verifying { "verify" } else { "download" });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let rel = release(&format!("http://{}", listener.local_addr().unwrap()));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let handle = UpdateDownloadHandle::new(3);
        let transfer = download_into(&client, &rel, "", &handle, &dir.0);
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            assert!(stream.read(&mut buf).await.unwrap() > 0);
            let len = if verifying { 3 } else { 8 };
            let headers = format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\nabc");
            stream.write_all(headers.as_bytes()).await.unwrap();
            if verifying {
                stream.shutdown().await.unwrap();
                (stream, _) = listener.accept().await.unwrap();
                assert!(stream.read(&mut buf).await.unwrap() > 0);
            }
            while handle.downloaded.load(Ordering::Relaxed) < 3 {
                tokio::task::yield_now().await;
            }
            assert_eq!(handle.verifying.load(Ordering::Relaxed), verifying);
            handle.cancel();
            // Keep the socket open until the client stops without another byte.
            stream
        };
        let (result, _socket) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(transfer, server)
        }).await.expect("cancellation must wake a stalled transfer");
        assert_eq!(result.unwrap_err(), "已取消下载");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn cancels_stalled_package_download() {
        cancel_stalled_response(false).await;
    }

    #[tokio::test]
    async fn cancels_stalled_checksum_request() {
        cancel_stalled_response(true).await;
    }

    #[test]
    fn semver_comparison_handles_v_prefix_and_multidigit() {
        assert_eq!(parse_semver("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("1.12.3-beta.1"), Some((1, 12, 3)));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.9.9", "0.10.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }

    #[test]
    fn proxy_server_string_parser_handles_windows_registry_formats() {
        assert_eq!(
            parse_proxy_server_string("127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            parse_proxy_server_string("http=127.0.0.1:1080;https=127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            parse_proxy_server_string("socks5://127.0.0.1:10808"),
            Some("socks5://127.0.0.1:10808".to_string())
        );
        assert_eq!(parse_proxy_server_string("   "), None);
    }

    #[test]
    fn mirror_prefix_rewrites_cleanly_and_ignores_invalid_schemes() {
        let orig = "https://github.com/lj2514321/peek_rs/releases/download/v0.1.0/a.zip";
        assert_eq!(apply_mirror_prefix(orig, ""), orig);
        assert_eq!(apply_mirror_prefix(orig, "ftp://bad"), orig);
        assert_eq!(
            apply_mirror_prefix(orig, "https://mirror.example.com/"),
            format!("https://mirror.example.com/{orig}")
        );
    }

    #[test]
    fn sha256sums_parser_matches_exact_asset_and_rejects_missing() {
        let good_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let text = format!(
            "\u{feff}{good_hash}  PEeK-v0.1.0-windows-x64-portable.zip\n\
             fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 *PEeK-v0.1.0-windows-x64-setup.exe\n"
        );
        assert_eq!(
            parse_sha256sums(&text, "PEeK-v0.1.0-windows-x64-portable.zip").as_deref(),
            Some(good_hash)
        );
        assert_eq!(
            parse_sha256sums(&text, "PEeK-v0.1.0-windows-x64-setup.exe").as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
        );
        assert!(parse_sha256sums(&text, "other.zip").is_none());
    }

    #[test]
    fn asset_selector_distinguishes_installer_and_portable() {
        let assets = vec![
            GhAsset {
                name: "PEeK-v0.1.0-windows-x64-portable.zip".into(),
                browser_download_url: "https://example/portable.zip".into(),
                size: 100,
            },
            GhAsset {
                name: "PEeK-v0.1.0-windows-x64-setup.exe".into(),
                browser_download_url: "https://example/setup.exe".into(),
                size: 200,
            },
            GhAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example/SHA256SUMS.txt".into(),
                size: 10,
            },
        ];
        let (p, s) = select_release_assets(&assets, InstallKind::Portable).unwrap();
        assert!(p.name.ends_with("-portable.zip"));
        assert_eq!(s.unwrap().name, "SHA256SUMS.txt");

        let (i, _) = select_release_assets(&assets, InstallKind::Installer).unwrap();
        assert!(i.name.ends_with("-setup.exe"));
    }

    #[cfg(windows)]
    #[test]
    fn portable_swap_script_replaces_exe_and_creates_backup_in_temp_dir() {
        run_portable_swap(false);
    }

    #[cfg(windows)]
    #[test]
    fn portable_failure_restores_all_old_files_and_removes_only_new_entries() {
        run_portable_swap(true);
    }

    #[cfg(windows)]
    fn run_portable_swap(fail: bool) {
        let dir = TestDir::new(&format!("swap 测试 [{fail}]"));
        let root = &dir.0;
        let stage = root.join("stage");
        let target = root.join("target");
        let zip_path = root.join("dummy.zip");
        let script = root.join("swap.ps1");
        fs::create_dir_all(&stage).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(target.join("PEeK.exe"), b"OLD_BINARY").unwrap();
        fs::write(stage.join("PEeK.exe"), b"NEW_BINARY").unwrap();
        fs::write(stage.join("README.txt"), b"NEW_README").unwrap();
        fs::write(target.join("libmpv-2.dll"), b"OLD_DLL").unwrap();
        fs::write(stage.join("libmpv-2.dll"), b"NEW_DLL").unwrap();
        for dir in [&target, &stage] {
            fs::create_dir(dir.join("assets")).unwrap();
        }
        fs::write(target.join("assets/icon"), b"OLD_ICON").unwrap();
        fs::write(stage.join("assets/icon"), b"NEW_ICON").unwrap();
        fs::create_dir_all(stage.join("assets/new")).unwrap();
        fs::write(stage.join("assets/new/font"), b"FONT").unwrap();
        fs::create_dir(target.join("Data")).unwrap();
        fs::write(target.join("Data/settings"), b"USER").unwrap();
        if fail {
            // Sorts last, after replacing the binary, DLL and nested artwork.
            fs::create_dir(target.join("zzz")).unwrap();
            fs::write(stage.join("zzz"), b"CONFLICT").unwrap();
        }
        fs::write(&zip_path, b"ZIP_BYTES").unwrap();
        fs::write(&script, portable_swap_script_body()).unwrap();

        // Use a non-existent PID so script proceeds immediately.
        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .args(["-WaitPid", "999999"])
            .arg("-StageDir")
            .arg(&stage)
            .arg("-TargetDir")
            .arg(&target)
            .arg("-ZipPath")
            .arg(&zip_path)
            .arg("-SkipLaunch")
            .status()
            .expect("run swap script");
        assert_eq!(fs::read(target.join("Data/settings")).unwrap(), b"USER");
        assert!(!fs::read_dir(&target).unwrap().flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".peek-rollback-")));
        if fail {
            assert!(!status.success());
            let log = String::from_utf8_lossy(&fs::read(root.join("apply_update.log")).unwrap()).into_owned();
            assert!(log.contains("Directory in place of file") && log.contains("Rollback complete."));
            assert_eq!(fs::read(target.join("PEeK.exe")).unwrap(), b"OLD_BINARY");
            assert_eq!(fs::read(target.join("libmpv-2.dll")).unwrap(), b"OLD_DLL");
            assert_eq!(fs::read(target.join("assets/icon")).unwrap(), b"OLD_ICON");
            assert!(target.join("zzz").is_dir());
            assert!(!target.join("assets/new").exists());
            assert!(!target.join("README.txt").exists());
            assert!(zip_path.exists());
            return;
        }
        assert!(status.success(), "swap script failed: {status}");
        assert_eq!(fs::read(target.join("libmpv-2.dll")).unwrap(), b"NEW_DLL");
        assert_eq!(fs::read(target.join("assets/new/font")).unwrap(), b"FONT");
        assert_eq!(fs::read(target.join("PEeK.exe")).unwrap(), b"NEW_BINARY");
        assert_eq!(fs::read(target.join("PEeK.exe.old")).unwrap(), b"OLD_BINARY");
        assert_eq!(fs::read(target.join("README.txt")).unwrap(), b"NEW_README");
        assert!(!stage.exists());
        assert!(!zip_path.exists());
    }

    #[tokio::test]
    #[ignore]
    async fn live_github_release_check_download_and_sha256_verify() {
        let rel = check_for_update("0.0.1", InstallKind::Portable)
            .await
            .expect("live check_for_update failed")
            .expect("expected live v0.1.0 release newer than 0.0.1");
        println!(
            "LIVE RELEASE FOUND: tag={} asset={} size={} url={}",
            rel.tag_name, rel.asset_name, rel.asset_size, rel.asset_url
        );
        let handle = Arc::new(UpdateDownloadHandle::new(rel.asset_size));
        let path = download_and_verify(rel.clone(), String::new(), handle.clone())
            .await
            .expect("live download_and_verify failed");
        let len = fs::metadata(&path).unwrap().len();
        println!(
            "LIVE VERIFY OK: path={} bytes={} downloaded_counter={}",
            path.display(),
            len,
            handle.downloaded.load(Ordering::Relaxed)
        );
        assert!(len > 1_000_000);
        let _ = fs::remove_file(&path);
    }
}
