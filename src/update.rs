//! Updates from GitHub releases. Nothing is downloaded until the user agrees, and the app never restarts
//! by itself: that would cut off their video. curl and tar ship with Windows 10 and 11.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::Res;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/AbstractJosh/Minecraft-Nametag-Camera/releases/latest";
const DOWNLOADS: &str = "https://github.com/AbstractJosh/Minecraft-Nametag-Camera/releases/download/";
const PROTOCOL: &str = "=https"; // also for redirects
// What the updater expects of a release: a Nametag-Camera-<version>.zip that holds these two files
const EXE: &str = "Nametag Camera.exe";
const DLL: &str = "WebView2Loader.dll";
const AFTER_UPDATE: &str = "--after-update";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    size: u64,
    url: String,
    sha256: String,
}

/// "v1.10.0" -> [1, 10], so versions compare by number and 1.1 equals 1.1.0
fn numbers(version: &str) -> Option<Vec<u32>> {
    let parts: Result<Vec<u32>, _> = version.trim_start_matches('v').split('.').map(str::parse).collect();
    let mut parts = parts.ok()?;
    while parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

/// How a version is written for people: 1.1.0 is 1.1
pub fn shown(version: &str) -> String {
    let mut parts = numbers(version).unwrap_or_default();
    parts.resize(parts.len().max(2), 0);
    parts.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
}

/// The release GitHub described, if it is newer than `current`.
fn newer(current: &str, latest: &Value) -> Res<Option<Release>> {
    let tag = latest["tag_name"].as_str().unwrap_or("");
    if numbers(tag).ok_or("the release has no version number")? <= numbers(current).unwrap_or_default() {
        return Ok(None);
    }
    let zip = latest["assets"].as_array().into_iter().flatten().find_map(|a| {
        let name = a["name"].as_str()?;
        let url = a["browser_download_url"].as_str()?;
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?;
        let ours = name.starts_with("Nametag-Camera-") && name.ends_with(".zip") && url.starts_with(DOWNLOADS);
        ours.then(|| Release { version: shown(tag), size: a["size"].as_u64().unwrap_or(0), url: url.into(), sha256: sha256.into() })
    });
    Ok(Some(zip.ok_or("the release has no zip to install")?))
}

/// Run one of Windows' own tools without a console window, and return what it printed.
fn tool(name: &str, args: &[&str]) -> Res<Vec<u8>> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let path = Path::new(&root).join("System32").join(name);
    let out = Command::new(path).args(args).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output()?;
    if !out.status.success() {
        return Err(format!("{name}: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    Ok(out.stdout)
}

/// Ask GitHub for a release newer than `current`.
pub fn look(current: &str) -> Res<Option<Release>> {
    let json = tool("curl.exe", &["-fsSL", "--proto", PROTOCOL, "--max-time", "20", LATEST])?;
    newer(current, &serde_json::from_slice(&json)?)
}

fn sha256(data: &[u8]) -> Res<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut hash = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.ok()?;
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// Where an update is unpacked: next to the exe, so that its files can be moved into place.
fn work_dir(exe: &Path) -> PathBuf {
    exe.with_file_name("nametag-update.tmp")
}

/// Download the release into `dir`, check that it is the file GitHub lists, and unpack it.
fn fetch(release: &Release, dir: &Path) -> Res<()> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    let zip = dir.join("update.zip");
    let (zip_arg, dir_arg) = (zip.to_string_lossy(), dir.to_string_lossy());
    // gives up when nothing comes in for 30 seconds
    let patience = ["--connect-timeout", "20", "--speed-limit", "1", "--speed-time", "30"];
    tool("curl.exe", &[&["-fsSL", "--proto", PROTOCOL, "-o", &zip_arg, &release.url], &patience[..]].concat())?;
    if !sha256(&std::fs::read(&zip)?)?.eq_ignore_ascii_case(&release.sha256) {
        return Err("the download is damaged".into());
    }
    tool("tar.exe", &["-xf", &zip_arg, "-C", &dir_arg, EXE, DLL])?;
    Ok(())
}

pub fn percent(release: &Release, exe: &Path) -> u64 {
    let have = std::fs::metadata(work_dir(exe).join("update.zip")).map_or(0, |m| m.len());
    (have * 100 / release.size.max(1)).min(100)
}

fn old(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".old");
    name.into()
}

/// Put the new files in place. Windows lets the files of a running program be renamed, not overwritten.
fn swap(dir: &Path, exe: &Path) -> std::io::Result<()> {
    let mut moved = Vec::new();
    let mut put = |from: PathBuf, to: PathBuf| {
        if to.exists() {
            std::fs::rename(&to, old(&to))?;
            moved.push(to.clone());
        }
        std::fs::rename(from, to)
    };
    let result = put(dir.join(DLL), exe.with_file_name(DLL)).and_then(|_| put(dir.join(EXE), exe.into()));
    if result.is_err() {
        for path in &moved {
            let _ = std::fs::rename(old(path), path); // back to the version that works
        }
    }
    result
}

/// Download and install. The new version runs from the next start.
pub fn install(release: &Release, exe: &Path) -> Res<()> {
    let dir = work_dir(exe);
    let result = fetch(release, &dir).and_then(|_| Ok(swap(&dir, exe)?));
    let _ = std::fs::remove_dir_all(dir);
    result
}

/// Start the installed version and close this one.
pub fn restart(exe: &Path) -> std::io::Result<()> {
    let _child = Command::new(exe).arg(AFTER_UPDATE).stdin(Stdio::piped()).spawn()?;
    std::process::exit(0) // closes the child's stdin, which is what it waits for in begin()
}

/// First thing at start: let the old version close, since only one program can use the webcam, and clear up after it.
pub fn begin(exe: &Path) {
    if std::env::args().any(|a| a == AFTER_UPDATE) {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    }
    for path in [exe.into(), exe.with_file_name(DLL)] {
        let _ = std::fs::remove_file(old(&path));
    }
    let _ = std::fs::remove_dir_all(work_dir(exe));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nametag-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions() {
        assert_eq!((shown("1.1.0"), shown("v1.10.2"), shown("2")), ("1.1".into(), "1.10.2".into(), "2.0".into()));
        let release = |tag: &str, url: String, digest: Value| {
            json!({"tag_name": tag, "assets": [
                {"name": "notes.txt", "browser_download_url": format!("{DOWNLOADS}x/notes.txt"), "digest": "sha256:00", "size": 1},
                {"name": "Nametag-Camera-x.zip", "browser_download_url": url, "digest": digest, "size": 9},
            ]})
        };
        let good = |tag| newer("1.2.0", &release(tag, format!("{DOWNLOADS}x/a.zip"), json!("sha256:ab"))).unwrap();
        for tag in ["v1.2", "v1.2.0", "v1.1.9", "v0.9"] {
            assert_eq!(good(tag), None, "{tag}");
        }
        for tag in ["v1.2.1", "v1.10", "v2.0"] {
            assert_eq!(good(tag).unwrap().version, tag[1..], "{tag}");
        }
        assert_eq!(good("v1.3").unwrap().sha256, "ab");
        // no download from elsewhere, none without a checksum, and no guessing at odd tags
        assert!(newer("1.2.0", &release("v1.3", "https://evil.example/a.zip".into(), json!("sha256:ab"))).is_err());
        assert!(newer("1.2.0", &release("v1.3", format!("{DOWNLOADS}x/a.zip"), Value::Null)).is_err());
        assert!(newer("1.2.0", &release("nightly", format!("{DOWNLOADS}x/a.zip"), json!("sha256:ab"))).is_err());
    }

    #[test]
    fn checksum() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn swapping() {
        let dir = temp("swap");
        let (new, exe) = (dir.join("new"), dir.join("My Camera.exe")); // people may rename it
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(&exe, "old exe").unwrap();
        std::fs::write(dir.join(DLL), "old dll").unwrap();

        std::fs::write(new.join(DLL), "new dll").unwrap(); // the exe is missing: everything goes back
        assert!(swap(&new, &exe).is_err());
        assert_eq!((read(&exe), read(&dir.join(DLL))), ("old exe".into(), "old dll".into()));

        std::fs::write(new.join(DLL), "new dll").unwrap();
        std::fs::write(new.join(EXE), "new exe").unwrap();
        swap(&new, &exe).unwrap();
        assert_eq!((read(&exe), read(&dir.join(DLL))), ("new exe".into(), "new dll".into()));
        assert_eq!(read(&old(&exe)), "old exe");
        begin(&exe);
        assert!(!old(&exe).exists() && !old(&dir.join(DLL)).exists() && exe.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Run after publishing: cargo test -- --ignored. Would an older version find, download and unpack the release?
    #[test]
    #[ignore = "downloads the published release"]
    fn published_release() {
        let dir = temp("release");
        let release = look("0.1").unwrap().unwrap();
        fetch(&release, &dir).unwrap();
        println!("{} installs: {} bytes", release.version, std::fs::metadata(dir.join(EXE)).unwrap().len());
        assert!(dir.join(DLL).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
