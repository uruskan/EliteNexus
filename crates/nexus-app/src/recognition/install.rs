use crate::tts::piper_install::{Progress, download};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STAGING: &str = "voice-recognition-download";
#[cfg(windows)]
const VOSK_RUNTIME: &str = "vosk-win64-0.3.45";
#[cfg(target_os = "linux")]
const VOSK_RUNTIME: &str = "vosk-linux-x86_64-0.3.45";
#[cfg(windows)]
const RUNTIME_SHA: &str = "f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b";
#[cfg(target_os = "linux")]
const RUNTIME_SHA: &str = "bbdc8ed85c43979f6443142889770ea95cbfbc56cffb5c5dcd73afa875c5fbb2";
const VOSK_MODEL: &str = "vosk-model-small-en-us-0.15";
const VOSK_RUNTIME_BYTES: u64 = if cfg!(windows) { 14_882_445 } else { 7_185_065 };
const VOSK_MODEL_BYTES: u64 = 41_205_931;
#[cfg(target_os = "linux")]
const VOSK_LIBS: [&str; 1] = ["libvosk.so"];
#[cfg(windows)]
const VOSK_LIBS: [&str; 4] = [
    "libvosk.dll",
    "libgcc_s_seh-1.dll",
    "libstdc++-6.dll",
    "libwinpthread-1.dll",
];
const VOSK_FILES: [&str; 13] = [
    "am/final.mdl",
    "conf/mfcc.conf",
    "conf/model.conf",
    "graph/HCLr.fst",
    "graph/Gr.fst",
    "graph/disambig_tid.int",
    "graph/phones/word_boundary.int",
    "ivector/final.dubm",
    "ivector/final.ie",
    "ivector/final.mat",
    "ivector/global_cmvn.stats",
    "ivector/online_cmvn.conf",
    "ivector/splice.conf",
];

const TOTAL: u64 = VOSK_RUNTIME_BYTES + VOSK_MODEL_BYTES;

pub fn download_mb() -> f64 {
    TOTAL as f64 / 1_000_000.0
}

pub(super) fn folder(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "voice-recognition-vosk-en-us-small-v1"
    } else {
        "voice-recognition-vosk-en-us-small-linux-v1"
    })
}

pub(super) fn installed(root: &Path) -> bool {
    complete(&folder(root))
}

fn complete(dest: &Path) -> bool {
    let valid = |path: PathBuf| path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
    VOSK_LIBS.iter().all(|name| valid(dest.join(name)))
        && VOSK_FILES.iter().all(|name| valid(dest.join("model").join(name)))
}

pub(super) fn worker(folder: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    let (name, bytes) = (
        "nexus-vosk-v3.exe",
        include_bytes!(concat!(env!("OUT_DIR"), "/nexus-vosk.exe")),
    );
    #[cfg(target_os = "linux")]
    let (name, bytes) = ("nexus-vosk-v3", include_bytes!(concat!(env!("OUT_DIR"), "/nexus-vosk")));
    let path = folder.join(name);
    if !fs::read(&path).is_ok_and(|existing| existing == bytes.as_slice()) {
        let stage = path.with_extension("tmp");
        fs::write(&stage, bytes)?;
        fs::rename(stage, &path)?;
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(path)
}

pub(super) fn present(root: &Path) -> bool {
    folder(root).is_dir() || root.join(STAGING).is_dir()
}

pub(super) fn lock(root: &Path) -> Result<fs::File> {
    fs::create_dir_all(root)?;
    Ok(fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("voice-recognition.lock"))?)
}

fn remove_folder(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => Ok(result?),
    }
}

pub(super) fn remove(root: &Path) -> Result<()> {
    let lock = lock(root)?;
    lock.try_lock()
        .context("Voice Recognition is in use in another instance")?;
    remove_folder(&root.join(STAGING))?;
    remove_folder(&folder(root))
}

#[cfg(windows)]
fn extract(archive: &Path, dest: &Path) -> Result<()> {
    use std::{os::windows::process::CommandExt, process::Command};

    let system_root =
        std::env::var_os("SystemRoot").context("finding the Windows system folder")?;
    let tar = PathBuf::from(system_root).join("System32/tar.exe");
    ensure!(
        tar.is_absolute() && tar.is_file(),
        "Windows tar.exe is unavailable"
    );
    let result = Command::new(tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .creation_flags(0x0800_4000) // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        .output()
        .context("running Windows tar.exe")?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn extract(archive: &Path, dest: &Path) -> Result<()> {
    let output = std::process::Command::new("unzip")
        .arg("-qo")
        .arg(archive)
        .arg("-d")
        .arg(dest)
        .output()
        .context("Vosk installation requires unzip")?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Ok(())
}

pub(super) fn install(root: &Path, mut report: impl FnMut(Progress)) -> Result<()> {
    use std::time::Duration;

    let lock = lock(root)?;
    lock.try_lock()
        .context("Voice Recognition is in use in another instance")?;
    if installed(root) {
        return Ok(());
    }
    let staging = root.join(STAGING);
    remove_folder(&staging)?;
    fs::create_dir(&staging)?;
    let result = (|| {
        let ready = staging.join("ready");
        fs::create_dir_all(ready.join("model"))?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .timeout(Duration::from_secs(3600))
            .build()?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;

        let mut progress = Progress::new(TOTAL);
        progress.stage("Connecting", &mut report);
        let runtime = staging.join("vosk-runtime.zip");
        let model_archive = staging.join("vosk-model.zip");
        rt.block_on(download(
            &client,
            &format!("https://github.com/alphacep/vosk-api/releases/download/v0.3.45/{VOSK_RUNTIME}.zip"),
            &runtime,
            VOSK_RUNTIME_BYTES,
            RUNTIME_SHA,
            |n| progress.advance(n, &mut report),
        ))
        .context("downloading Vosk runtime")?;
        rt.block_on(download(
            &client,
            &format!("https://alphacephei.com/vosk/models/{VOSK_MODEL}.zip"),
            &model_archive,
            VOSK_MODEL_BYTES,
            "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
            |n| progress.advance(n, &mut report),
        ))
        .context("downloading Vosk model")?;
        progress.stage("Extracting files", &mut report);
        extract(&runtime, &staging).context("extracting Vosk runtime")?;
        extract(&model_archive, &staging).context("extracting Vosk model")?;
        for name in VOSK_LIBS {
            fs::rename(staging.join(VOSK_RUNTIME).join(name), ready.join(name))?;
        }
        fs::remove_dir(ready.join("model"))?;
        fs::rename(staging.join(VOSK_MODEL), ready.join("model"))?;
        fs::write(
            ready.join("Vosk-LICENSE.txt"),
            include_str!("../../../../tools/dev/recognition-vendor/Vosk-LICENSE.txt"),
        )?;
        progress.stage("Installing Vosk", &mut report);
        ensure!(complete(&ready), "Vosk installation is incomplete");
        worker(&ready)?;
        let dest = folder(root);
        remove_folder(&dest)?;
        fs::rename(ready, dest)?;
        Ok(())
    })();
    let cleanup = remove_folder(&staging);
    result.and(cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_respects_an_open_session_and_preserves_settings() -> Result<()> {
        let root = std::env::temp_dir().join(format!("nexus-vosk-test-{}", std::process::id()));
        fs::create_dir(&root)?;
        fs::create_dir(folder(&root))?;
        fs::create_dir(root.join(STAGING))?;
        fs::write(root.join("settings.json"), b"keep")?;
        let guard = lock(&root)?;
        guard.try_lock_shared()?;
        assert!(remove(&root).is_err());
        assert!(present(&root));
        drop(guard);
        remove(&root)?;
        assert!(!present(&root));
        assert_eq!(fs::read(root.join("settings.json"))?, b"keep");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    #[ignore = "downloads the Vosk package into a new temporary directory"]
    fn vosk_package_roundtrip() -> Result<()> {
        let root = std::env::temp_dir().join(format!("nexus-vosk-download-{}", std::process::id()));
        fs::create_dir(&root)?;
        let mut received = 0;
        install(&root, |p| {
            assert!(p.received >= received && p.received <= p.total);
            received = p.received;
        })?;
        assert_eq!(received, TOTAL);
        assert!(installed(&root));
        install(&root, |_| panic!("unexpected second download"))?;
        remove(&root)?;
        assert!(!present(&root));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
