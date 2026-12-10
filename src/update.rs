//! Updates from GitHub Releases. At start a background thread asks GitHub for the newest
//! release. A copy unpacked from the Windows zip or the Linux tarball can download it, check it
//! against the release's SHA256SUMS.txt and put it in place of the running program; the new
//! version starts at the next launch. A copy installed by a package manager (it lives in /usr)
//! is only told a new version is out, since the package manager owns that file.

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use semver::Version;

const RELEASES: &str = "https://api.github.com/repos/Zer0Hiro/VisualCraft/releases?per_page=30";
const USER_AGENT: &str = concat!("VisualCraft/", env!("CARGO_PKG_VERSION"));
/// Largest download accepted; a release archive is a few megabytes.
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

/// The end of the release file name holding this system's program, if there is one.
const ASSET_SUFFIX: Option<&str> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some("-windows-x64.zip")
} else if cfg!(all(windows, target_arch = "x86")) {
    Some("-windows-x86.zip")
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("-linux-x86_64.tar.gz")
} else {
    None
};

/// The program's name inside the archive.
const EXE_NAME: &str = if cfg!(windows) { "VisualCraft.exe" } else { "visualcraft" };

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// The release's page on GitHub.
    pub page: String,
    /// What to download to update in place; `None` when this copy can't update itself (a
    /// package manager's copy, or a system with no download).
    download: Option<Download>,
}

impl Release {
    pub fn installable(&self) -> bool {
        self.download.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Download {
    name: String,
    url: String,
    sums_url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// The new program is in place; it runs from the next start.
    Installed(Release),
    Failed { release: Option<Release>, error: String },
}

pub struct Updater {
    state: Arc<Mutex<State>>,
    ctx: egui::Context,
    /// Where the program was started from, kept from the start: once the file is replaced the
    /// running process can no longer name it.
    pub exe: Option<PathBuf>,
}

impl Updater {
    /// Starts looking for a newer release in the background.
    pub fn start(ctx: &egui::Context) -> Self {
        let exe = std::env::current_exe().ok();
        let can_install = exe.as_deref().is_some_and(|p| !p.starts_with("/usr/"));
        let updater = Updater { state: Arc::new(Mutex::new(State::Checking)), ctx: ctx.clone(), exe };
        updater.run(None, move || {
            let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is semver");
            let releases: Vec<GhRelease> = get(RELEASES)?.body_mut().read_json().map_err(|e| e.to_string())?;
            Ok(match newest(&releases, &current, can_install) {
                Some(r) => State::Available(r),
                None => State::UpToDate,
            })
        });
        updater
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// Downloads and puts in place the release found, when it can be installed.
    pub fn install(&self) {
        let State::Available(release) = self.state() else { return };
        let Some(download) = release.download.clone() else { return };
        *self.state.lock().unwrap() = State::Downloading(release.clone());
        self.run(Some(release.clone()), move || {
            install(&download)?;
            Ok(State::Installed(release))
        });
    }

    /// Runs `job` on its own thread and shows its outcome; a failure keeps `release` so the
    /// person can still reach its page.
    fn run(&self, release: Option<Release>, job: impl FnOnce() -> Result<State, String> + Send + 'static) {
        let (state, ctx) = (self.state.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let next = job().unwrap_or_else(|error| State::Failed { release, error });
            *state.lock().unwrap() = next;
            ctx.request_repaint();
        });
    }
}

#[derive(serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(serde::Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// The newest release above `current`. Beta versions are offered only to people running a beta.
fn newest(releases: &[GhRelease], current: &Version, can_install: bool) -> Option<Release> {
    let (r, version) = releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Some((r, Version::parse(r.tag_name.trim_start_matches('v')).ok()?)))
        .filter(|(_, v)| v > current && (v.pre.is_empty() || !current.pre.is_empty()))
        .max_by(|a, b| a.1.cmp(&b.1))?;
    let asset = |pick: &dyn Fn(&str) -> bool| r.assets.iter().find(|a| pick(&a.name)).map(|a| a.browser_download_url.clone());
    let download = ASSET_SUFFIX.filter(|_| can_install).and_then(|suffix| {
        let name = r.assets.iter().find(|a| a.name.ends_with(suffix))?.name.clone();
        let url = asset(&|n| n == name)?;
        let sums_url = asset(&|n| n == "SHA256SUMS.txt")?;
        Some(Download { name, url, sums_url })
    });
    Some(Release { version, page: r.html_url.clone(), download })
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    ureq::get(url).header("User-Agent", USER_AGENT).call().map_err(|e| format!("couldn't reach GitHub: {e}"))
}

fn install(d: &Download) -> Result<(), String> {
    let sums = get(&d.sums_url)?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let expected = checksum_for(&sums, &d.name).ok_or("the release lists no checksum for this download")?;
    let archive = get(&d.url)?.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(|e| e.to_string())?;
    if sha256_hex(&archive) != expected {
        return Err("the download doesn't match its checksum".into());
    }
    let program = if d.name.ends_with(".zip") { from_zip(&archive)? } else { from_tar_gz(&archive)? };
    let temp = std::env::temp_dir().join(format!("visualcraft-update-{}", std::process::id()));
    std::fs::write(&temp, program).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let replaced = self_replace::self_replace(&temp).map_err(|e| format!("couldn't replace the program: {e}"));
    let _ = std::fs::remove_file(&temp);
    replaced
}

/// The checksum SHA256SUMS.txt (`sha256sum` output) gives for `name`.
fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then(|| hash.to_ascii_lowercase())
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn is_program(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(EXE_NAME))
}

fn from_zip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().map_err(|e| e.to_string())?.replace('\\', "/");
        if file.is_file() && is_program(&name) {
            let mut out = Vec::new();
            file.read_to_end(&mut out).map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err(format!("{EXE_NAME} isn't in the download"))
}

fn from_tar_gz(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        if entry.header().entry_type().is_file() && is_program(&path) {
            let mut out = Vec::new();
            entry.read_to_end(&mut out).map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err(format!("{EXE_NAME} isn't in the download"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, assets: &[&str]) -> GhRelease {
        GhRelease {
            tag_name: tag.into(),
            html_url: format!("https://example.com/{tag}"),
            draft: false,
            assets: assets.iter().map(|a| GhAsset { name: a.to_string(), browser_download_url: format!("https://example.com/{a}") }).collect(),
        }
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn picks_the_newest_newer_release() {
        let list = [release("v0.6.0-beta.2", &[]), release("v0.6.0-beta.10", &[]), release("v0.5.0", &[])];
        assert_eq!(newest(&list, &v("0.6.0-beta.2"), true).unwrap().version, v("0.6.0-beta.10"));
        assert_eq!(newest(&list, &v("0.6.0-beta.10"), true), None);
    }

    #[test]
    fn betas_only_for_beta_users() {
        let list = [release("v0.7.0-beta.1", &[]), release("v0.6.1", &[])];
        assert_eq!(newest(&list, &v("0.6.0"), true).unwrap().version, v("0.6.1"));
        assert_eq!(newest(&list, &v("0.6.0-beta.2"), true).unwrap().version, v("0.7.0-beta.1"));
        // The finished version is newer than its betas.
        assert_eq!(newest(&[release("v0.6.0", &[])], &v("0.6.0-beta.2"), true).unwrap().version, v("0.6.0"));
    }

    #[test]
    fn skips_drafts_and_odd_tags() {
        let mut draft = release("v9.0.0", &[]);
        draft.draft = true;
        assert_eq!(newest(&[draft, release("nightly", &[])], &v("0.6.0"), true), None);
    }

    #[test]
    fn installable_only_with_this_systems_download_and_checksums() {
        let Some(suffix) = ASSET_SUFFIX else { return };
        let file = format!("visualcraft-v0.7.0{suffix}");
        let full = [release("v0.7.0", &[file.as_str(), "SHA256SUMS.txt"])];
        let d = newest(&full, &v("0.6.0"), true).unwrap().download.unwrap();
        assert_eq!((d.name.as_str(), d.sums_url.as_str()), (file.as_str(), "https://example.com/SHA256SUMS.txt"));
        // A package manager's copy only hears about it.
        assert!(!newest(&full, &v("0.6.0"), false).unwrap().installable());
        // No checksums, no install.
        assert!(!newest(&[release("v0.7.0", &[file.as_str()])], &v("0.6.0"), true).unwrap().installable());
    }

    #[test]
    fn reads_sha256sums() {
        let sums = "ABC123  visualcraft-v1-linux-x86_64.tar.gz\ndef456 *visualcraft-v1-windows-x64.zip\n";
        assert_eq!(checksum_for(sums, "visualcraft-v1-linux-x86_64.tar.gz").as_deref(), Some("abc123"));
        assert_eq!(checksum_for(sums, "visualcraft-v1-windows-x64.zip").as_deref(), Some("def456"));
        assert_eq!(checksum_for(sums, "other.zip"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn finds_the_program_in_a_tarball() {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        {
            let mut tar = tar::Builder::new(&mut gz);
            for (path, body) in [("visualcraft-v1/README.md", &b"readme"[..]), (&format!("visualcraft-v1/{EXE_NAME}"), b"program")] {
                let mut h = tar::Header::new_gnu();
                h.set_size(body.len() as u64);
                h.set_mode(0o755);
                h.set_cksum();
                tar.append_data(&mut h, path, body).unwrap();
            }
            tar.finish().unwrap();
        }
        assert_eq!(from_tar_gz(&gz.finish().unwrap()).unwrap(), b"program");
    }

    #[test]
    fn finds_the_program_in_a_zip() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("visualcraft-v1/README.md", opts).unwrap();
            zip.write_all(b"readme").unwrap();
            zip.start_file(format!("visualcraft-v1/{EXE_NAME}"), opts).unwrap();
            zip.write_all(b"program").unwrap();
            zip.finish().unwrap();
        }
        assert_eq!(from_zip(buf.get_ref()).unwrap(), b"program");
    }
}
