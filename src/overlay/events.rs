//! Waiting for the compositor's events on a connection that other event queues read too.

use super::Error;
use std::os::fd::{AsRawFd, RawFd};
use std::time::Duration;
use wayland_client::EventQueue;
use wayland_client::backend::WaylandError;

/// One pass: send the requests, wait up to `timeout` for events or for `wake` to become readable, run the
/// handlers.
pub fn pass<S: 'static>(
    queue: &mut EventQueue<S>,
    state: &mut S,
    wake: RawFd,
    timeout: Duration,
) -> Result<(), Error> {
    // The capturer reads the same connection, so events for this queue can be waiting with nothing left on the
    // socket. The caller acts on them before anything sleeps.
    let handled = queue.dispatch_pending(state).map_err(conn_err)?;
    let timeout = if handled > 0 { Duration::ZERO } else { timeout };
    match queue.flush() {
        Ok(()) => {}
        Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        Err(e) => return Err(Error::Connection(e.to_string())),
    }
    let Some(guard) = queue.prepare_read() else {
        return Ok(());
    };
    let mut fds = [
        libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: wake,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let millis = timeout.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32;
    let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, millis) };
    if ready > 0 && fds[0].revents != 0 {
        match guard.read() {
            Ok(_) => {}
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(Error::Connection(e.to_string())),
        }
    } else {
        drop(guard);
    }
    if fds[1].revents != 0 {
        // Wake-ups carry no data. Reading keeps poll from returning at once the next time.
        let mut buf = [0u8; 8];
        unsafe { libc::read(wake, buf.as_mut_ptr().cast(), 8) };
    }
    queue.dispatch_pending(state).map_err(conn_err)?;
    Ok(())
}

pub fn conn_err(e: wayland_client::DispatchError) -> Error {
    Error::Connection(e.to_string())
}
