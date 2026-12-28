//! Graceful shutdown on Unix termination signals (`SIGTERM`, `SIGINT`, `SIGHUP`).
//!
//! Uses a POSIX `sigaction` handler and a non-blocking self-pipe so the signal handler does only
//! async-signal-safe work (`AtomicBool` + 1-byte `write`). A watcher thread wakes `eframe` with
//! `ViewportCommand::Close` so `save()`, `on_exit()`, and `Drop` run normally.

#[cfg(unix)]
mod imp {
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::thread::JoinHandle;

    static REQUESTED: AtomicBool = AtomicBool::new(false);
    static WAKE_WR: AtomicI32 = AtomicI32::new(-1);
    static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);

    pub struct Guard {
        installed: Vec<libc::c_int>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            for &sig in &self.installed {
                restore_default(sig);
            }
            let wr = WAKE_WR.swap(-1, Ordering::AcqRel);
            if wr >= 0 {
                // SAFETY: `wr` was created by `make_pipe` and is closed exactly once here.
                unsafe {
                    libc::close(wr);
                }
            }
            *CTX.lock() = None;
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn errno_ptr() -> Option<*mut libc::c_int> {
        #[cfg(target_os = "linux")]
        // SAFETY: returns the calling thread's errno location.
        unsafe {
            Some(libc::__errno_location())
        }
        #[cfg(target_os = "macos")]
        // SAFETY: returns the calling thread's errno location.
        unsafe {
            Some(libc::__error())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            None
        }
    }

    extern "C" fn handle_signal(sig: libc::c_int) {
        REQUESTED.store(true, Ordering::SeqCst);
        let fd = WAKE_WR.load(Ordering::Acquire);
        if fd >= 0 {
            let err_ptr = errno_ptr();
            // SAFETY: preserving errno and writing one byte to a non-blocking pipe are async-signal-safe.
            unsafe {
                let saved = err_ptr.map(|p| *p);
                let byte = sig as u8;
                let _ = libc::write(fd, (&raw const byte).cast(), 1);
                if let (Some(p), Some(val)) = (err_ptr, saved) {
                    *p = val;
                }
            }
        }
    }

    fn make_pipe() -> Option<(libc::c_int, libc::c_int)> {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a writable 2-element array.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return None;
        }
        let (rd, wr) = (fds[0], fds[1]);
        // SAFETY: `rd` and `wr` are valid open pipe descriptors owned by this function.
        let ok = unsafe {
            let cloexec_ok = libc::fcntl(rd, libc::F_SETFD, libc::FD_CLOEXEC) == 0
                && libc::fcntl(wr, libc::F_SETFD, libc::FD_CLOEXEC) == 0;
            let flags = libc::fcntl(wr, libc::F_GETFL);
            cloexec_ok && flags >= 0 && libc::fcntl(wr, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
        };
        if !ok {
            // SAFETY: closing the newly created pipe descriptors on setup failure.
            unsafe {
                libc::close(rd);
                libc::close(wr);
            }
            return None;
        }
        Some((rd, wr))
    }

    fn install_signal(sig: libc::c_int, respect_ign: bool) -> bool {
        // SAFETY: zero-initialized `sigaction` is valid for `sigaction(2)` on Unix.
        unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(sig, std::ptr::null(), &mut old) != 0 {
                return false;
            }
            if respect_ign && old.sa_sigaction == libc::SIG_IGN {
                return false;
            }
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handle_signal as *const () as libc::sighandler_t;
            // `SA_RESETHAND`: a second signal uses the default action if shutdown is stuck.
            action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(sig, &action, std::ptr::null_mut()) == 0
        }
    }

    fn restore_default(sig: libc::c_int) {
        // SAFETY: zero-initialized `sigaction` with `SIG_DFL` restores default disposition.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = libc::SIG_DFL;
            libc::sigemptyset(&mut action.sa_mask);
            let _ = libc::sigaction(sig, &action, std::ptr::null_mut());
        }
    }

    fn request_close(ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        ctx.request_repaint();
    }

    pub fn install() -> Guard {
        let Some((rd, wr)) = make_pipe() else {
            return Guard { installed: Vec::new(), thread: None };
        };
        WAKE_WR.store(wr, Ordering::Release);
        let mut installed = Vec::new();
        for (sig, respect_ign) in [
            (libc::SIGTERM, false),
            (libc::SIGINT, true),
            (libc::SIGHUP, true),
        ] {
            if install_signal(sig, respect_ign) {
                installed.push(sig);
            }
        }
        if installed.is_empty() {
            WAKE_WR.store(-1, Ordering::Release);
            // SAFETY: no watcher thread was spawned; close both descriptors here.
            unsafe {
                libc::close(rd);
                libc::close(wr);
            }
            return Guard { installed, thread: None };
        }
        let spawned = std::thread::Builder::new().name("nexus-signal".into()).spawn(move || {
            let mut byte = 0u8;
            loop {
                // SAFETY: `rd` is owned exclusively by this thread and `byte` is writable.
                let n = unsafe { libc::read(rd, (&raw mut byte).cast(), 1) };
                if n > 0 {
                    tracing::info!(signal = byte, "termination signal received; closing");
                    if let Some(ctx) = CTX.lock().clone() {
                        request_close(&ctx);
                    }
                    break;
                }
                if n == 0 {
                    break;
                }
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::EINTR) {
                    break;
                }
            }
            // SAFETY: `rd` is owned exclusively by this thread.
            unsafe {
                libc::close(rd);
            }
        });
        match spawned {
            Ok(thread) => Guard { installed, thread: Some(thread) },
            Err(e) => {
                tracing::warn!(%e, "cannot start termination signal watcher");
                for &sig in &installed {
                    restore_default(sig);
                }
                WAKE_WR.store(-1, Ordering::Release);
                // SAFETY: watcher thread failed to start; close both descriptors here.
                unsafe {
                    libc::close(rd);
                    libc::close(wr);
                }
                Guard { installed: Vec::new(), thread: None }
            }
        }
    }

    pub fn attach(ctx: egui::Context) {
        *CTX.lock() = Some(ctx.clone());
        if requested() {
            request_close(&ctx);
        }
    }

    pub fn requested() -> bool {
        REQUESTED.load(Ordering::Acquire)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn handler_writes_pipe_preserves_errno_and_respects_sig_ign() {
            let (rd, wr) = make_pipe().expect("pipe");
            let prev_req = REQUESTED.swap(false, Ordering::SeqCst);
            let prev_wr = WAKE_WR.swap(wr, Ordering::SeqCst);

            let sentinel = libc::ENOENT;
            if let Some(p) = errno_ptr() {
                // SAFETY: sets thread-local errno to a known sentinel before invoking the handler.
                unsafe { *p = sentinel };
            }
            handle_signal(libc::SIGTERM);
            if let Some(p) = errno_ptr() {
                // SAFETY: reads thread-local errno after invoking the handler.
                assert_eq!(unsafe { *p }, sentinel, "signal handler must preserve errno");
            }
            assert!(requested());
            let mut byte = 0u8;
            // SAFETY: `rd` and `wr` are valid local test pipe descriptors.
            let n = unsafe { libc::read(rd, (&raw mut byte).cast(), 1) };
            assert_eq!(n, 1);
            assert_eq!(byte, libc::SIGTERM as u8);

            // Verify `respect_ign = true` leaves SIG_IGN untouched.
            // SAFETY: saves, ignores, tests, and restores SIGUSR1 within this unit test.
            unsafe {
                let mut prev: libc::sigaction = std::mem::zeroed();
                assert_eq!(libc::sigaction(libc::SIGUSR1, std::ptr::null(), &mut prev), 0);
                let mut ign: libc::sigaction = std::mem::zeroed();
                ign.sa_sigaction = libc::SIG_IGN;
                libc::sigemptyset(&mut ign.sa_mask);
                assert_eq!(libc::sigaction(libc::SIGUSR1, &ign, std::ptr::null_mut()), 0);
                assert!(!install_signal(libc::SIGUSR1, true));
                assert_eq!(libc::sigaction(libc::SIGUSR1, &prev, std::ptr::null_mut()), 0);
                libc::close(rd);
                libc::close(wr);
            }

            WAKE_WR.store(prev_wr, Ordering::SeqCst);
            REQUESTED.store(prev_req, Ordering::SeqCst);
        }
    }
}

#[cfg(not(unix))]
mod imp {
    pub struct Guard;

    pub fn install() -> Guard {
        Guard
    }

    pub fn attach(_ctx: egui::Context) {}

    pub fn requested() -> bool {
        false
    }
}

pub use imp::{attach, install, requested};
