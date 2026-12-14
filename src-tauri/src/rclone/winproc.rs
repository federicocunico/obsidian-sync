//! Windows process control for the rclone sidecar (sync-engine spec: graceful stop on every
//! platform; a live sync process is never run twice; design D14).
//!
//! - rclone is started in its own process group with a hidden console. [`send_ctrl_break`]
//!   attaches to that console and sends CTRL_BREAK to the group; Go maps it to `os.Interrupt`,
//!   so bisync stops as on SIGINT and releases its lock.
//! - Every rclone process is put in one job object that kills its processes when the job's last
//!   handle closes, i.e. when the app exits for any reason, crashes included.

use std::os::windows::io::RawHandle;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HANDLE, TRUE};
use windows_sys::Win32::System::Console::{
    AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_BREAK_EVENT,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// `CREATE_NEW_PROCESS_GROUP`: the child leads its own group, the target of CTRL_BREAK.
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
/// `CREATE_NO_WINDOW`: a console without a window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A process can be attached to one console at a time: one interrupt at a time.
static CONSOLE: Mutex<()> = Mutex::new(());

/// Ask the process group led by `pid` to stop (CTRL_BREAK). `false` when it could not be sent;
/// the caller then force-stops after its grace period anyway.
pub fn send_ctrl_break(pid: u32) -> bool {
    let _guard = CONSOLE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: plain Win32 calls without pointers. The app has no console of its own (GUI
    // subsystem); a test process gives up its console, and its piped output stays valid.
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return false;
        }
        // We are attached to rclone's console: never stop ourselves.
        SetConsoleCtrlHandler(None, TRUE);
        let sent = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) != 0;
        FreeConsole();
        SetConsoleCtrlHandler(None, 0);
        sent
    }
}

use windows_sys::Win32::Foundation::CloseHandle;

/// A job object whose processes are killed when its last handle closes.
struct Job(HANDLE);
// SAFETY: a job handle is a kernel handle, usable from any thread.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    fn new() -> Option<Job> {
        // SAFETY: documented Win32 calls; `info` lives across the call that reads it.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let job = Job(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            (ok != 0).then_some(job)
        }
    }

    fn assign(&self, process: RawHandle) -> bool {
        // SAFETY: `process` is a live process handle owned by the caller.
        unsafe { AssignProcessToJobObject(self.0, process as HANDLE) != 0 }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// The app's job: a static, so its handle closes only when the process ends.
fn job() -> Option<&'static Job> {
    static JOB: OnceLock<Option<Job>> = OnceLock::new();
    JOB.get_or_init(Job::new).as_ref()
}

/// Tie a child process to the app's lifetime. `false` if that failed (the child still runs;
/// the pid file then covers a crash).
pub fn kill_with_app(process: RawHandle) -> bool {
    job().is_some_and(|j| j.assign(process))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use std::time::{Duration, Instant};

    /// Closing the job's last handle ends its processes (what happens when the app exits).
    #[test]
    fn closing_the_job_kills_its_children() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let job = Job::new().expect("job object");
        assert!(job.assign(child.as_raw_handle()));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        let t = Instant::now();
        while child.try_wait().unwrap().is_none() {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "child outlived its job"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
