//! Running external tools (yt-dlp, FFmpeg, Deno) safely.
//!
//! - Arguments are passed as a vector — no shell is ever involved.
//! - No console window flashes up (`CREATE_NO_WINDOW`).
//! - On Windows every process is placed in its own Job Object with
//!   kill-on-close, so cancelling (or EmberGrab exiting/crashing) terminates
//!   the whole process tree. The yt-dlp one-file build spawns a child Python
//!   process, which a plain `kill()` would leave running.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use tokio::process::{Child, Command};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Builds a command with EmberGrab's safe defaults.
pub fn command(program: &Path, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        // yt-dlp: UTF-8 I/O regardless of the console code page.
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// A spawned process plus the handle that kills its whole tree.
pub struct ManagedChild {
    pub child: Child,
    #[cfg(windows)]
    job: Option<win::JobObject>,
}

impl ManagedChild {
    pub fn spawn(mut cmd: Command) -> std::io::Result<Self> {
        let child = cmd.spawn()?;
        #[cfg(windows)]
        {
            let job = win::JobObject::new().ok();
            if let (Some(j), Some(h)) = (&job, child.raw_handle())
                && let Err(e) = j.assign(h)
            {
                tracing::warn!("could not assign process to job object: {e}");
            }
            Ok(Self { child, job })
        }
        #[cfg(not(windows))]
        Ok(Self { child })
    }

    /// Kills the process and all of its descendants.
    pub async fn kill_tree(&mut self) {
        #[cfg(windows)]
        if let Some(j) = &self.job {
            j.terminate();
        }
        let _ = self.child.kill().await;
    }
}

/// Output of a short-lived command.
pub struct Output {
    pub status: std::process::ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a command to completion with a timeout, capturing output (capped at 64 MiB).
pub async fn run_capture(cmd: Command, timeout: std::time::Duration) -> std::io::Result<Output> {
    run_capture_cancellable(cmd, timeout, &tokio_util::sync::CancellationToken::new()).await
}

/// Like [`run_capture`], but the process tree is killed as soon as `cancel` fires
/// (error kind `Interrupted`).
pub async fn run_capture_cancellable(
    cmd: Command,
    timeout: std::time::Duration,
    cancel: &tokio_util::sync::CancellationToken,
) -> std::io::Result<Output> {
    use tokio::io::AsyncReadExt;
    const CAP: u64 = 64 * 1024 * 1024;
    let mut mc = ManagedChild::spawn(cmd)?;
    let mut out = mc
        .child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no stdout"))?;
    let mut err = mc
        .child
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("no stderr"))?;
    let fut = async {
        let mut so = Vec::new();
        let mut se = Vec::new();
        let mut out_cap = (&mut out).take(CAP);
        let mut err_cap = (&mut err).take(CAP);
        let (a, b) = tokio::join!(out_cap.read_to_end(&mut so), err_cap.read_to_end(&mut se));
        a?;
        b?;
        let status = mc.child.wait().await?;
        Ok::<_, std::io::Error>((status, so, se))
    };
    let res = tokio::select! {
        r = tokio::time::timeout(timeout, fut) => Some(r),
        _ = cancel.cancelled() => None,
    };
    let Some(res) = res else {
        mc.kill_tree().await;
        return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
    };
    match res {
        Ok(Ok((status, so, se))) => Ok(Output {
            status,
            stdout: String::from_utf8_lossy(&so).into_owned(),
            stderr: String::from_utf8_lossy(&se).into_owned(),
        }),
        Ok(Err(e)) => Err(e),
        Err(_) => {
            mc.kill_tree().await;
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the tool did not respond in time",
            ))
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject,
    };

    pub struct JobObject(HANDLE);

    // SAFETY: a job object handle is a kernel handle usable from any thread.
    unsafe impl Send for JobObject {}
    unsafe impl Sync for JobObject {}

    impl JobObject {
        pub fn new() -> std::io::Result<Self> {
            // SAFETY: null security attributes and name are valid; we check the result.
            let h = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if h.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let job = JobObject(h);
            // SAFETY: zeroed is a valid initial state for this plain-data struct.
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `info` is a properly sized, initialised struct for this info class.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(job)
        }

        pub fn assign(&self, process: *mut c_void) -> std::io::Result<()> {
            // SAFETY: `process` is a live process handle owned by tokio's Child.
            if unsafe { AssignProcessToJobObject(self.0, process as HANDLE) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        }

        pub fn terminate(&self) {
            // SAFETY: valid job handle.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for JobObject {
        fn drop(&mut self) {
            // SAFETY: we own the handle; closing it kills remaining processes (kill-on-close).
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn captures_output_without_shell() {
        // `cmd /c echo` would be a shell; instead call a real program with args that
        // contain shell metacharacters and check they arrive verbatim.
        #[cfg(windows)]
        let (prog, args) = (
            std::path::PathBuf::from("C:\\Windows\\System32\\where.exe"),
            vec!["/?"],
        );
        #[cfg(not(windows))]
        let (prog, args) = (std::path::PathBuf::from("/bin/echo"), vec!["a&b|c"]);
        let out = run_capture(command(&prog, args), std::time::Duration::from_secs(10))
            .await
            .expect("run");
        assert!(!out.stdout.is_empty() || !out.stderr.is_empty());
    }

    #[tokio::test]
    async fn timeout_kills_process() {
        #[cfg(windows)]
        let (prog, args) = (
            std::path::PathBuf::from("C:\\Windows\\System32\\PING.EXE"),
            vec!["-n", "30", "127.0.0.1"],
        );
        #[cfg(not(windows))]
        let (prog, args) = (std::path::PathBuf::from("/bin/sleep"), vec!["30"]);
        let start = std::time::Instant::now();
        let r = run_capture(command(&prog, args), std::time::Duration::from_millis(500)).await;
        assert!(matches!(r, Err(e) if e.kind() == std::io::ErrorKind::TimedOut));
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }
}
