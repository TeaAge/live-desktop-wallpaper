//! How the engine sleeps: `ppoll` on the X connection and one eventfd, until something happens
//! or the next deadline. Nothing polls.

use std::ffi::{c_int, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

extern "C" {
    fn eventfd(initval: u32, flags: c_int) -> c_int;
    fn ppoll(fds: *mut PollFd, n: u64, timeout: *const Timespec, sigmask: *const c_void) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn signal(sig: c_int, handler: usize) -> usize;
}

const EFD_NONBLOCK: c_int = 0o4000;
const EFD_CLOEXEC: c_int = 0o2000000;
const POLLIN: i16 = 1;

/// Wakes the engine from any thread. Clones are the same waker.
#[derive(Clone)]
pub struct Waker(Arc<OwnedFd>);

impl Waker {
    pub fn new() -> Result<Waker, String> {
        // SAFETY: a plain system call; the descriptor is owned by the `OwnedFd`.
        unsafe {
            let fd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
            if fd < 0 {
                return Err(format!("eventfd: {}", std::io::Error::last_os_error()));
            }
            Ok(Waker(Arc::new(OwnedFd::from_raw_fd(fd))))
        }
    }

    pub fn wake(&self) {
        write_one(self.0.as_raw_fd());
    }

    /// Forget the wake-ups so far. Call before looking at what they announced.
    pub fn clear(&self) {
        let mut value = 0u64;
        // SAFETY: eight bytes into an eight byte buffer; the descriptor does not block.
        unsafe { read(self.0.as_raw_fd(), std::ptr::from_mut(&mut value).cast(), 8) };
    }

    pub fn fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

fn write_one(fd: RawFd) {
    let value = 1u64;
    // SAFETY: eight bytes from an eight byte value. `write` may be called from a signal handler.
    unsafe { write(fd, std::ptr::from_ref(&value).cast(), 8) };
}

/// Sleep until one of `fds` is readable, a signal arrives or `timeout` passes (None: for ever).
pub fn wait(fds: &[RawFd], timeout: Option<Duration>) {
    let mut list: Vec<PollFd> = fds.iter().map(|&fd| PollFd { fd, events: POLLIN, revents: 0 }).collect();
    let ts = timeout.map(|t| Timespec { sec: t.as_secs().min(86_400) as i64, nsec: t.subsec_nanos() as i64 });
    let ts = ts.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: `list` and `ts` live across the call and match their C layouts.
    unsafe { ppoll(list.as_mut_ptr(), list.len() as u64, ts, std::ptr::null()) };
}

/// Set by Ctrl+C and `kill`.
pub static STOP: AtomicBool = AtomicBool::new(false);
/// Set by SIGUSR1: a second start of the cat calls her over.
pub static CALLED: AtomicBool = AtomicBool::new(false);
/// Set by SIGUSR2: her hotkey, pressed where only the desktop sees keys (GNOME on Wayland).
pub static TOGGLED: AtomicBool = AtomicBool::new(false);
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);

pub const SIGUSR1: c_int = 10;
pub const SIGUSR2: c_int = 12;

extern "C" fn on_signal(signal: c_int) {
    match signal {
        SIGUSR1 => CALLED.store(true, Ordering::Relaxed),
        SIGUSR2 => TOGGLED.store(true, Ordering::Relaxed),
        _ => STOP.store(true, Ordering::Relaxed),
    }
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        write_one(fd);
    }
}

/// End cleanly on SIGINT and SIGTERM.
pub fn catch_signals() {
    // SAFETY: the handler only touches atomics and calls `write`.
    unsafe {
        signal(2, on_signal as *const () as usize);
        signal(15, on_signal as *const () as usize);
    }
}

/// Also take SIGUSR1 and SIGUSR2 (see [`CALLED`] and [`TOGGLED`]), which would end the process.
pub fn catch_user_signals() {
    // SAFETY: as in `catch_signals`.
    unsafe {
        signal(SIGUSR1, on_signal as *const () as usize);
        signal(SIGUSR2, on_signal as *const () as usize);
    }
}

/// Signals also wake `waker`, which must live as long as the program waits.
pub fn wake_on_signal(waker: &Waker) {
    SIGNAL_FD.store(waker.fd(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_waker_ends_the_wait_and_clearing_rearms_it() {
        let w = Waker::new().unwrap();
        let t = Instant::now();
        wait(&[w.fd()], Some(Duration::from_millis(30)));
        assert!(t.elapsed() >= Duration::from_millis(29));
        let other = w.clone();
        std::thread::spawn(move || other.wake()).join().unwrap();
        let t = Instant::now();
        wait(&[w.fd()], None);
        w.clear();
        assert!(t.elapsed() < Duration::from_secs(5));
        let t = Instant::now();
        wait(&[w.fd()], Some(Duration::from_millis(20)));
        assert!(t.elapsed() >= Duration::from_millis(19));
    }
}
