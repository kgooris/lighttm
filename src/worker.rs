//! Background sampling thread. Performance counters and disk queries can block
//! for a long time when a Windows component hangs (for example the disk
//! performance provider), so they never run on the UI thread. The worker posts
//! `msg` to the window whenever a new snapshot is ready.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::sampler::{Sampler, Snapshot};
use crate::sysinfo::{self, DiskInfo};

pub struct Update {
    pub snap: Snapshot,
    pub disks: HashMap<u32, DiskInfo>,
}

struct Shared {
    latest: Mutex<Option<Update>>,
    /// Refresh interval in ms; 0 = paused.
    interval_ms: AtomicU32,
    refresh_now: AtomicBool,
    stop: AtomicBool,
}

pub struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(hwnd: HWND, msg: u32, interval_ms: u32) -> Worker {
        let shared = Arc::new(Shared {
            latest: Mutex::new(None),
            interval_ms: AtomicU32::new(interval_ms),
            refresh_now: AtomicBool::new(true),
            stop: AtomicBool::new(false),
        });
        let s = shared.clone();
        let hwnd_bits = hwnd as usize;
        let thread = std::thread::spawn(move || {
            let mut sampler = Sampler::new();
            let mut disks: HashMap<u32, DiskInfo> = HashMap::new();
            let mut last = Instant::now() - Duration::from_secs(3600);
            while !s.stop.load(Ordering::Relaxed) {
                let interval = s.interval_ms.load(Ordering::Relaxed);
                let due = interval > 0 && last.elapsed() >= Duration::from_millis(interval as u64);
                if !(due || s.refresh_now.swap(false, Ordering::Relaxed)) {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                last = Instant::now();
                let snap = sampler.sample();
                for d in &snap.sys.disks {
                    disks.entry(d.number).or_insert_with(|| sysinfo::disk_info(d.number));
                }
                if let Ok(mut l) = s.latest.lock() {
                    *l = Some(Update { snap, disks: disks.clone() });
                }
                unsafe { PostMessageW(hwnd_bits as HWND, msg, 0, 0) };
            }
            // Dropping the sampler here also stops the ETW session.
        });
        Worker { shared, thread: Some(thread) }
    }

    pub fn take(&self) -> Option<Update> {
        self.shared.latest.lock().ok().and_then(|mut l| l.take())
    }

    pub fn set_interval(&self, ms: u32) {
        self.shared.interval_ms.store(ms, Ordering::Relaxed);
    }

    pub fn refresh_now(&self) {
        self.shared.refresh_now.store(true, Ordering::Relaxed);
    }

    /// Asks the thread to finish; waits briefly. A thread stuck inside a hung
    /// Windows call is abandoned (the process exit ends it).
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !t.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starting the worker must never block the caller, even if a data source hangs.
    #[test]
    fn start_does_not_block() {
        let t0 = Instant::now();
        let mut w = Worker::start(core::ptr::null_mut(), 0, 1000);
        assert!(t0.elapsed() < Duration::from_millis(500), "start blocked for {:?}", t0.elapsed());
        let mut got = None;
        while t0.elapsed() < Duration::from_secs(8) {
            if let Some(u) = w.take() {
                got = Some(u);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        match &got {
            Some(u) => println!("first snapshot after {:?}: {} processes", t0.elapsed(), u.snap.procs.len()),
            None => println!("no snapshot within 8 s (a Windows data source is hanging); caller stayed responsive"),
        }
        w.stop();
    }
}
