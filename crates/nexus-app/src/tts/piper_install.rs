//! Install the pinned Piper runtime and Kristin voice into the user's data directory.

use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(windows)]
const INSTALL_DIR: &str = "piper-kristin-sherpa-1.12.20";
#[cfg(target_os = "linux")]
const INSTALL_DIR: &str = "piper-kristin-sherpa-1.12.20-linux";
const STAGING_DIR: &str = "piper-download";
const MODEL: &str = "model/en_US-kristin-medium.onnx";
#[cfg(windows)]
pub(super) const HELPER: &str = "nexus-piper.exe";
#[cfg(target_os = "linux")]
pub(super) const HELPER: &str = "nexus-piper";
#[cfg(windows)]
const LIBRARIES: &[&str] = &[
    "sherpa-onnx-c-api.dll",
    "onnxruntime.dll",
    "onnxruntime_providers_shared.dll",
];
#[cfg(target_os = "linux")]
const LIBRARIES: &[&str] = &["libsherpa-onnx-c-api.so", "libonnxruntime.so"];

pub(super) fn installed() -> Option<PathBuf> {
    // Existing portable packages can supply the model and runtime.
    portable_folder().filter(|path| complete(path)).or_else(|| {
        let local = crate::settings::data_dir().join(INSTALL_DIR);
        complete(&local).then_some(local)
    })
}

fn portable_folder() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("piper"))
}

fn complete(folder: &Path) -> bool {
    folder.join(HELPER).is_file()
        && folder.join(MODEL).is_file()
        && folder.join("model/tokens.txt").is_file()
        && folder.join("model/espeak-ng-data").is_dir()
        && LIBRARIES
            .iter()
            .all(|library| folder.join(library).is_file())
}

pub(super) fn lock_file(root: &Path) -> Result<fs::File> {
    fs::create_dir_all(root).context("creating the Elite Nexus data folder")?;
    fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("piper-install.lock"))
        .context("opening the Piper installation lock")
}

fn removable_folders(root: &Path) -> impl Iterator<Item = PathBuf> {
    [
        Some(root.join(INSTALL_DIR)),
        Some(root.join(STAGING_DIR)),
        portable_folder().filter(|path| complete(path)),
        // Uninstall also cleans up audio left by older builds.
        Some(root.join("piper-audio")),
    ]
    .into_iter()
    .flatten()
}

pub(super) fn has_files() -> bool {
    removable_folders(&crate::settings::data_dir()).any(|folder| folder.is_dir())
}

pub(super) fn remove() -> Result<bool> {
    let root = crate::settings::data_dir();
    let lock = lock_file(&root)?;
    lock.try_lock()
        .context("Piper is in use. Close other Elite Nexus instances and try again")?;
    let mut removed = false;
    for folder in removable_folders(&root) {
        if folder.is_dir() {
            remove_folder(&folder)?;
            removed = true;
        }
    }
    Ok(removed)
}

fn remove_folder(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("removing {}", folder.display())),
    }
}

#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
pub(super) fn install(mut report: impl FnMut(Progress)) -> Result<()> {
    let root = std::path::absolute(crate::settings::data_dir())?;
    let lock = lock_file(&root)?;
    let locked = lock.try_lock();
    if installed().is_some() {
        return Ok(());
    }
    locked.context("Piper is in use or another Elite Nexus instance is installing it")?;
    let staging = root.join(STAGING_DIR);
    // A process that was closed during a download may have left partial files here.
    remove_folder(&staging)?;
    fs::create_dir(&staging)?;
    let result = install_staged(&staging, &root.join(INSTALL_DIR), &mut report);
    let cleanup = remove_folder(&staging);
    result.and(cleanup)
}

#[cfg(not(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
)))]
pub(super) fn install(_: impl FnMut(Progress)) -> Result<()> {
    anyhow::bail!("Automatic Piper installation requires a supported Windows or Linux x64 build")
}

#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
fn install_staged(staging: &Path, dest: &Path, report: &mut impl FnMut(Progress)) -> Result<()> {
    use anyhow::ensure;
    use std::time::Duration;

    #[cfg(windows)]
    const RUNTIME: (&str, u64, &str) = (
        "sherpa-onnx-v1.12.20-win-x64-shared",
        26_662_986,
        "2aa9c11f13d6a20308afedcaa8c04a678a1aaebc206b7609e4df7d7910582f56",
    );
    #[cfg(target_os = "linux")]
    const RUNTIME: (&str, u64, &str) = (
        "sherpa-onnx-v1.12.20-linux-x64-shared",
        26_742_838,
        "13a2c502f5ef373f514a5fc5c5ad03cc0798dcb564a6f8cbd54f8f6ce9e47462",
    );
    const VOICE: &str = "vits-piper-en_US-kristin-medium";
    const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(600))
        .build()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    const VOICE_BYTES: u64 = 67_259_230;
    let mut progress = Progress::new(RUNTIME.1 + VOICE_BYTES);
    for (release, name, size, digest) in [
        ("v1.12.20", RUNTIME.0, RUNTIME.1, RUNTIME.2),
        (
            "tts-models",
            VOICE,
            VOICE_BYTES,
            "c2206f572df2956c50b1ae3367eebce3853c663e890cba8048cd62b1e4dbe6c7",
        ),
    ] {
        let archive = staging.join(format!("{name}.tar.bz2"));
        rt.block_on(download(
            &client,
            &format!("{RELEASES}/{release}/{name}.tar.bz2"),
            &archive,
            size,
            digest,
            |n| progress.advance(n, report),
        ))
        .with_context(|| format!("downloading {name}"))?;
        progress.stage("Extracting files", report);
        extract(&archive, staging).with_context(|| format!("extracting {name}"))?;
        fs::remove_file(archive)?;
    }

    progress.stage("Installing Piper", report);
    let ready = staging.join("ready");
    fs::create_dir(&ready)?;
    fs::rename(staging.join(VOICE), ready.join("model"))?;
    for library in LIBRARIES {
        fs::rename(
            staging.join(RUNTIME.0).join("lib").join(library),
            ready.join(library),
        )?;
    }
    #[cfg(windows)]
    let worker = include_bytes!(concat!(env!("OUT_DIR"), "/nexus-piper.exe"));
    #[cfg(target_os = "linux")]
    let worker = include_bytes!(concat!(env!("OUT_DIR"), "/nexus-piper"));
    let helper = ready.join(HELPER);
    fs::write(&helper, worker)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755))?;
    }
    fs::write(
        ready.join("LICENSE-sherpa-onnx.txt"),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/dev/piper-vendor/LICENSE-sherpa-onnx.txt"
        )),
    )?;
    fs::write(
        ready.join("ONNXRuntime-LICENSE"),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/dev/piper-vendor/ONNXRuntime-LICENSE"
        )),
    )?;
    fs::write(
        ready.join("ONNXRuntime-ThirdPartyNotices.txt"),
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/dev/piper-vendor/ONNXRuntime-ThirdPartyNotices.txt"
        )),
    )?;
    ensure!(complete(&ready), "the extracted Piper files are incomplete");
    remove_folder(dest)?;
    fs::rename(ready, dest).context("activating the Piper installation")?;
    Ok(())
}

#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
fn extract(archive: &Path, dest: &Path) -> Result<()> {
    tar::Archive::new(bzip2::read::BzDecoder::new(fs::File::open(archive)?)).unpack(dest)?;
    Ok(())
}

#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
pub(crate) async fn download(
    client: &reqwest::Client,
    url: &str,
    path: &std::path::Path,
    size: u64,
    digest: &str,
    mut received_chunk: impl FnMut(u64),
) -> Result<()> {
    use anyhow::ensure;
    use sha2::{Digest, Sha256};
    use std::{fs::File, io::Write};

    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut file = File::create_new(path)?;
    let mut sha = Sha256::new();
    let mut received = 0;
    while let Some(data) = response.chunk().await? {
        received += data.len() as u64;
        ensure!(received <= size, "archive exceeds the expected size");
        sha.update(&data);
        file.write_all(&data)?;
        received_chunk(data.len() as u64);
    }
    ensure!(
        received == size && format!("{:x}", sha.finalize()) == digest,
        "archive failed integrity verification"
    );
    file.flush()?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
    pub stage: &'static str,
}

impl Progress {
    pub fn new(total: u64) -> Self {
        Self { received: 0, total, stage: "Connecting" }
    }

    #[cfg(voice_commands)]
    pub fn advance(&mut self, size: u64, report: &mut impl FnMut(Self)) {
        // Throttle updates to ~4 per MB. Each callback runs on the installer thread.
        let previous = self.received;
        self.received += size;
        if previous / 262144 != self.received / 262144 || self.received == self.total || self.stage != "Downloading" {
            self.stage("Downloading", report);
        }
    }

    #[cfg(voice_commands)]
    pub fn stage(&mut self, stage: &'static str, report: &mut impl FnMut(Self)) {
        self.stage = stage;
        report(*self);
    }
}

#[cfg(all(test, voice_commands))]
mod tests {
    use super::*;

    #[test]
    fn extract_unpacks_tar_bz2_without_external_tools() -> Result<()> {
        let root = std::env::temp_dir().join(format!("nexus-piper-extract-test-{}", std::process::id()));
        remove_folder(&root)?;
        fs::create_dir_all(&root)?;
        let archive = root.join("sample.tar.bz2");
        {
            let file = fs::File::create(&archive)?;
            let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::fast());
            let mut builder = tar::Builder::new(encoder);
            let payload = b"sherpa-onnx test payload";
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, "pkg/lib/runtime.dll", &payload[..])?;
            builder.into_inner()?.finish()?;
        }
        let dest = root.join("out");
        fs::create_dir(&dest)?;
        extract(&archive, &dest)?;
        assert_eq!(fs::read(dest.join("pkg/lib/runtime.dll"))?, b"sherpa-onnx test payload");
        remove_folder(&root)?;
        Ok(())
    }
}
