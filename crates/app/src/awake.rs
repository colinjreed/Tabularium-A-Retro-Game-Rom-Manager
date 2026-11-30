//! Keep the computer from going to sleep while long work (an import, a
//! scrape, an export) is running, so it doesn't stall halfway. The screen can
//! still turn off, and closing a laptop's lid or choosing Sleep still works.

/// Holds the computer awake until dropped. Create it on the thread doing the
/// work: on Windows the request belongs to that thread.
pub struct KeepAwake {
    #[cfg(not(windows))]
    child: Option<std::process::Child>,
}

#[cfg(windows)]
mod win {
    pub const ES_CONTINUOUS: u32 = 0x8000_0000;
    pub const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    #[link(name = "kernel32")]
    extern "system" {
        pub fn SetThreadExecutionState(flags: u32) -> u32;
    }
}

impl KeepAwake {
    #[cfg(windows)]
    pub fn new(_why: &str) -> KeepAwake {
        // Safety: a plain Win32 call with constant flags.
        unsafe { win::SetThreadExecutionState(win::ES_CONTINUOUS | win::ES_SYSTEM_REQUIRED) };
        KeepAwake {}
    }

    #[cfg(not(windows))]
    pub fn new(why: &str) -> KeepAwake {
        use std::process::{Command, Stdio};
        let pid = std::process::id().to_string();
        // The helper also ends by itself if Tabularium quits or crashes.
        let mut cmd = if cfg!(target_os = "macos") {
            let mut c = Command::new("caffeinate");
            c.args(["-i", "-w", &pid]);
            c
        } else {
            let mut c = Command::new("systemd-inhibit");
            c.args([
                "--what=sleep:idle",
                "--who=Tabularium",
                &format!("--why={why}"),
                "--mode=block",
                "tail",
                &format!("--pid={pid}"),
                "-f",
                "/dev/null",
            ]);
            c
        };
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        KeepAwake { child }
    }
}

impl Drop for KeepAwake {
    #[cfg(windows)]
    fn drop(&mut self) {
        // Safety: as above; this clears the request.
        unsafe { win::SetThreadExecutionState(win::ES_CONTINUOUS) };
    }

    #[cfg(not(windows))]
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn holds_and_releases() {
        let a = super::KeepAwake::new("test");
        drop(a);
    }
}
