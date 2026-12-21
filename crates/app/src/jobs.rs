//! Long-running work (import, scraping, export…) runs on a background thread
//! and reports progress to the UI through shared state.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tabularium_core::bios::ImportOutcome;
use tabularium_core::collection::ExportReport;
use tabularium_core::import::ImportReport;
use tabularium_core::progress::Reporter;
use tabularium_core::scrape::ScrapeReport;

pub enum JobOutput {
    Import {
        report: ImportReport,
        dry_run: bool,
    },
    Scrape(ScrapeReport),
    Trashed {
        moved: usize,
        /// Games left alone because they changed after the list was made.
        changed: usize,
        /// Games that couldn't be moved (the reasons are in the job's log).
        failed: usize,
    },
    /// The Trash emptied for good.
    EmptiedTrash(tabularium_core::library::EmptyTrash),
    Export {
        report: Box<ExportReport>,
        dest: PathBuf,
        dry_run: bool,
    },
    BiosImport(Vec<(PathBuf, ImportOutcome)>),
    /// An SD card's BIOS files checked for a firmware.
    BiosCard {
        dir: PathBuf,
        profile: String,
        statuses: Vec<tabularium_core::bios::ReqStatus>,
    },
    History(tabularium_core::playhistory::PlayReport),
    SavesBackedUp(tabularium_core::saves::BackupReport),
    SavesRestored(tabularium_core::saves::RestoreReport),
    Genres(tabularium_core::metadata::GenreReport),
    /// Disc games re-checksummed by their tracks.
    DiscsRechecked(usize),
    /// ScummVM IDs found, and games still without one.
    ScummvmIds(usize, usize),
    Rename {
        report: tabularium_core::rename::FixReport,
        applied: bool,
    },
    /// Check library: names that could be fixed, and games with missing files.
    Checked {
        report: tabularium_core::rename::FixReport,
        missing: usize,
    },
    /// Fix all: what was done and what's left to review.
    FixAll(Box<crate::pages::clean::FixAllReport>),
    /// Games whose files were found in the trash and put back.
    LostFiles(tabularium_core::library::LostFiles),
    /// Taken names merged or sent to the Trash.
    Resolved(tabularium_core::rename::ResolveReport),
    /// Compatibility lists applied (and the list just added, with its size).
    Compat {
        added: Option<(String, usize)>,
        report: tabularium_core::compat::ApplyReport,
    },
    /// RetroAchievements checked.
    Achievements(tabularium_core::retroachievements::CheckReport),
    /// Disc games made into CHDs.
    Chd(tabularium_core::chd::ConvertReport),
    Error(String),
}

#[derive(Default)]
pub struct JobState {
    pub done: usize,
    pub total: usize,
    /// Bytes handled and to handle, for work measured in bytes (card copies).
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
    pub log: Vec<String>,
    pub output: Option<JobOutput>,
    pub eta: Eta,
}

impl JobState {
    /// How far along the work is, 0 to 1: by bytes where known, else by count.
    fn fraction(&self) -> Option<f64> {
        if self.bytes_total > 0 {
            Some(self.bytes_done as f64 / self.bytes_total as f64)
        } else if self.total > 0 {
            Some(self.done as f64 / self.total as f64)
        } else {
            None
        }
    }
}

/// Time-remaining estimate from the recent pace, so it adapts when work
/// speeds up (files already on the card) or slows down (a big disc image).
#[derive(Default)]
pub struct Eta {
    /// (when, fraction done), oldest first, covering the last `WINDOW`.
    samples: VecDeque<(Instant, f64)>,
}

impl Eta {
    /// How far back the pace is measured.
    const WINDOW: Duration = Duration::from_secs(60);
    /// No estimate until the pace has been watched this long.
    const SETTLE: Duration = Duration::from_secs(5);

    pub fn record(&mut self, now: Instant, frac: f64) {
        // Going backwards means a new stage of the work started.
        if self.samples.back().is_some_and(|&(_, f)| frac < f) {
            self.samples.clear();
        }
        self.samples.push_back((now, frac));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= Self::WINDOW {
            self.samples.pop_front();
        }
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        let &(t0, f0) = self.samples.front()?;
        let &(_, f1) = self.samples.back()?;
        let span = now.duration_since(t0);
        if span < Self::SETTLE || f1 >= 1.0 || f1 <= f0 {
            return None;
        }
        let per_sec = (f1 - f0) / span.as_secs_f64();
        Some(Duration::from_secs_f64((1.0 - f1) / per_sec))
    }
}

/// "about 6 min left" and the like.
pub fn eta_text(left: Duration) -> String {
    let mins = left.as_secs().div_ceil(60);
    match mins {
        0 | 1 => "less than a minute left".into(),
        2..=59 => format!("about {mins} min left"),
        _ => {
            let (h, m) = (mins / 60, mins % 60);
            if m == 0 {
                format!("about {h} h left")
            } else {
                format!("about {h} h {m} min left")
            }
        }
    }
}

pub struct Job {
    pub title: String,
    pub state: Arc<Mutex<JobState>>,
    pub cancel: Arc<AtomicBool>,
}

struct JobReporter {
    state: Arc<Mutex<JobState>>,
    cancel: Arc<AtomicBool>,
    ctx: egui::Context,
}

impl Reporter for JobReporter {
    fn progress(&self, done: usize, total: usize, current: &str) {
        let mut s = self.state.lock().unwrap();
        if total != s.total {
            // A new stage with its own count.
            s.eta = Eta::default();
        }
        s.done = done;
        s.total = total;
        s.current = current.to_string();
        if let Some(f) = s.fraction() {
            s.eta.record(Instant::now(), f);
        }
        drop(s);
        self.ctx.request_repaint();
    }

    fn bytes(&self, done: u64, total: u64) {
        let mut s = self.state.lock().unwrap();
        if total != s.bytes_total {
            s.eta = Eta::default();
        }
        s.bytes_done = done;
        s.bytes_total = total;
        if let Some(f) = s.fraction() {
            s.eta.record(Instant::now(), f);
        }
        drop(s);
        self.ctx.request_repaint();
    }

    fn log(&self, line: String) {
        let mut s = self.state.lock().unwrap();
        s.log.push(line);
        let n = s.log.len();
        if n > 5000 {
            s.log.drain(..n - 5000);
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// What to tell the person when a job crashes, with the reason, which
/// otherwise only goes to a console that Windows builds don't have.
fn crash_message(title: &str, payload: &(dyn std::any::Any + Send)) -> String {
    let why = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned());
    match why {
        Some(w) => format!("{title} stopped because of a bug: {w}"),
        None => format!("{title} stopped because of a bug."),
    }
}

impl Job {
    /// Lines the job logged (problems with single files, mostly).
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().log)
    }

    pub fn spawn<F>(title: impl Into<String>, ctx: &egui::Context, work: F) -> Job
    where
        F: FnOnce(&dyn Reporter) -> JobOutput + Send + 'static,
    {
        let title = title.into();
        let why = title.clone();
        let state = Arc::new(Mutex::new(JobState::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let rep = JobReporter {
            state: state.clone(),
            cancel: cancel.clone(),
            ctx: ctx.clone(),
        };
        std::thread::spawn(move || {
            // Don't let the computer sleep partway through.
            let _awake = crate::awake::KeepAwake::new(&why);
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&rep)))
                .unwrap_or_else(|p| JobOutput::Error(crash_message(&why, p.as_ref())));
            rep.state.lock().unwrap().output = Some(out);
            rep.ctx.request_repaint();
        });
        Job {
            title,
            state,
            cancel,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.state.lock().unwrap().output.is_some()
    }

    pub fn take_output(&self) -> Option<JobOutput> {
        self.state.lock().unwrap().output.take()
    }

    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod eta_tests {
    use super::*;

    #[test]
    fn estimate_follows_the_recent_pace() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut e = Eta::default();
        e.record(t, 0.0);
        e.record(t + s(2), 0.02);
        // Too early to say.
        assert_eq!(e.remaining(t + s(2)), None);
        // 10% in 10 s: 90% to go takes 90 s.
        e.record(t + s(10), 0.10);
        assert_eq!(e.remaining(t + s(10)).map(|d| d.as_secs()), Some(90));
        // A minute later the old fast start has dropped out of the window
        // and the slower pace counts: 1% every 10 s from here.
        for i in 1..=7 {
            e.record(t + s(10 + 10 * i), 0.10 + 0.01 * i as f64);
        }
        let left = e.remaining(t + s(80)).unwrap().as_secs();
        assert!((820..=840).contains(&left), "{left}");
        // A new stage starts over.
        e.record(t + s(81), 0.0);
        assert_eq!(e.remaining(t + s(81)), None);
    }

    #[test]
    fn crashes_keep_their_reason() {
        let p = std::panic::catch_unwind(|| panic!("index out of range")).unwrap_err();
        assert_eq!(
            crash_message("Copying to the card", p.as_ref()),
            "Copying to the card stopped because of a bug: index out of range"
        );
        let n = 3;
        let p = std::panic::catch_unwind(|| panic!("bad {n}")).unwrap_err();
        assert!(crash_message("X", p.as_ref()).ends_with("bad 3"));
    }

    #[test]
    fn readable_times() {
        let s = Duration::from_secs;
        assert_eq!(eta_text(s(20)), "less than a minute left");
        assert_eq!(eta_text(s(330)), "about 6 min left");
        assert_eq!(eta_text(s(3600)), "about 1 h left");
        assert_eq!(eta_text(s(4800)), "about 1 h 20 min left");
    }
}
