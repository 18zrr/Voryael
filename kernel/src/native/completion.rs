//! A process owns all submission IDs, snapshots and completed buffers.
//! Disk jobs receive only an owned mount lease and owned bytes; socket
//! progress is serialized with descriptor operations by the process broker.
use super::{profile::Request, Space};
use crate::{interrupt::InterruptFrame, net::streams::Streams, smp, sync::SpinLock, timer};
use alloc::vec::Vec;
use triomphe::Arc;
mod tickets;
use tickets::{Source, Tickets};

pub(super) enum Reply { Bytes(Vec<u8>), Written(usize) }

enum State {
    Queued(Request),
    Submitted(Request),
    Running,
    Socket { send: bool, data: Vec<u8> },
    Done(Result<Reply, i64>),
}

pub(super) struct Queue {
    tickets: Tickets<State>,
    tick: u64,
}

pub(super) fn snapshot(space: &mut Space, ptr: u64, count: usize) -> Result<Vec<u8>, i64> {
    let bytes = space.data(ptr, count).ok_or(-14i64)?;
    let mut data = Vec::new();
    data.try_reserve_exact(count).map_err(|_| -12i64)?;
    data.extend_from_slice(bytes);
    Ok(data)
}

fn service(state: &SpinLock<State>) {
    let request = {
        let mut slot = state.lock();
        if !matches!(*slot, State::Submitted(_)) { return; }
        let State::Submitted(request) = core::mem::replace(&mut *slot, State::Running)
            else { unreachable!() };
        request
    };
    let result = request.execute();
    *state.lock() = State::Done(result);
}

struct Disk(Arc<SpinLock<State>>);

impl smp::Deferred for Disk {
    fn inbox() -> &'static smp::Inbox<Self> {
        static SLOTS: smp::Inbox<Disk> = smp::Inbox::new();
        &SLOTS
    }
    fn execute(self) { service(&self.0); }
}

impl Queue {
    pub(super) fn new() -> Self {
        Self { tickets: Tickets::new(crate::process::limits().io), tick: timer::ticks() }
    }

    pub(super) fn len(&self) -> usize { self.tickets.entries.len() }

    pub(super) fn reserve(&mut self) -> Result<(), i64> {
        self.tickets.reserve()
    }

    pub(super) fn file(&mut self, fd: u64, work: Request) -> Result<i64, i64> {
        let first = !self.tickets.entries.iter().any(|t| matches!(t.source, Source::File(_)));
        let id = self.tickets.push(Source::File(fd), State::Queued(work))?;
        if first && smp::io_cpus() != 0 { self.disk(); }
        Ok(id)
    }

    pub(super) fn file_busy(&self, fd: u64) -> bool {
        self.tickets.entries.iter().any(|t| t.source == Source::File(fd) &&
            !matches!(*t.state.lock(), State::Done(_)))
    }

    /// Ordered per profile. No lock is held during submission, filesystem
    /// service or wakeup. A single-CPU boot drives one request per pass.
    pub(super) fn disk(&mut self) {
        let remote = smp::io_cpus() != 0;
        if remote && smp::available_mask() & smp::io_cpus() == 0 { return; }
        for ticket in &self.tickets.entries {
            if !matches!(ticket.source, Source::File(_)) { continue; }
            {
                // A second idle AP must not receive the same ticket while
                // the first is waking. Cancellation remains legal until claim.
                let mut state = ticket.state.lock();
                match &*state {
                    State::Done(_) => continue,
                    State::Queued(_) => {
                        let State::Queued(work) = core::mem::replace(&mut *state, State::Running)
                            else { unreachable!() };
                        *state = State::Submitted(work);
                    }
                    _ => return,
                }
            }
            if remote && smp::submit_io(Disk(ticket.state.clone())) { return; }
            // A single-CPU broker claims the same ticket in profile order.
            service(&ticket.state);
            return;
        }
    }

    pub(super) fn socket(&mut self, streams: &Streams, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        let send = f.rax == 111;
        let count = if send { f.rdx } else { f.rsi } as usize;
        if count == 0 || count > if send { 8192 } else { 4096 } { return Err(-22); }
        if streams.ready(f.rdi) < 0 { return Err(-9); }
        self.reserve()?;
        let data = if send {
            snapshot(space, f.rsi, count)?
        } else {
            let mut data = Vec::new();
            data.try_reserve_exact(count).map_err(|_| -12i64)?;
            data.resize(count, 0);
            data
        };
        self.tickets.push(Source::Socket(f.rdi), State::Socket { send, data })
    }

    /// Retire pending transfers before another connect can reuse this fd.
    /// Already delivered data belongs to its ticket, independent of the fd.
    pub(super) fn closed(&mut self, fd: u64) {
        for ticket in &self.tickets.entries {
            if ticket.source != Source::Socket(fd) { continue; }
            let mut state = ticket.state.lock();
            if matches!(*state, State::Socket { .. }) { *state = State::Done(Err(-9)); }
        }
    }

    /// A stalled receive cannot block sending on the same connection. Keep
    /// FIFO order within each direction, bound service to one per direction
    /// per socket, and leave the underlying ring polling with the NIC owner.
    pub(super) fn progress(&mut self, streams: Option<&Streams>, now: u64) {
        if self.tickets.entries.is_empty() { self.tick = now; return; }
        if now != self.tick {
            self.tick = now;
            self.disk();
        }
        let Some(streams) = streams else { return };
        // The socket number was validated at submission. A close retires
        // both directions before the slot can be reused.
        let mut seen = [0u8; crate::process::Limits::SOCKETS];
        for ticket in &self.tickets.entries {
            let Source::Socket(fd) = ticket.source else { continue };
            let mut slot = ticket.state.lock();
            let State::Socket { send, data } = &mut *slot else { continue };
            let direction = if *send { 2 } else { 1 };
            if seen[fd as usize] & direction != 0 { continue; }
            seen[fd as usize] |= direction;
            let n = if *send { streams.send(fd, data) } else { streams.recv(fd, data, false) };
            if n == -11 { continue; }
            let result = if n < 0 {
                Err(n)
            } else if *send {
                Ok(Reply::Written(n as usize))
            } else {
                data.truncate(n as usize);
                Ok(Reply::Bytes(core::mem::take(data)))
            };
            *slot = State::Done(result);
        }
    }

    /// Level-triggered until collection. Zero selects the oldest completed
    /// submission. A waiter never pins a user output address.
    pub(super) fn ready(&self, id: u64) -> i64 {
        let mut found = false;
        for ticket in &self.tickets.entries {
            if id != 0 && id != ticket.id { continue; }
            found = true;
            if matches!(*ticket.state.lock(), State::Done(_)) { return ticket.id as i64; }
        }
        if found { -11 } else { -9 }
    }

    pub(super) fn collect(&mut self, space: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        let i = self.tickets.entries.iter().position(|t| t.id == f.rdi).ok_or(-9i64)?;
        if f.rax == 92 && matches!(self.tickets.entries[i].source, Source::File(_)) { self.disk(); }
        let mut state = self.tickets.entries[i].state.lock();
        if f.rax == 91 {
            if !matches!(*state, State::Queued(_) | State::Submitted(_) | State::Socket { .. }) { return Err(-114); }
            *state = State::Done(Err(-125));
            return Ok(0);
        }
        // The broker is the sole collector. A worker cannot claim a Done
        // reply; release the lock before any COW, page-in or user copy.
        if !matches!(*state, State::Done(_)) { return Err(-11); }
        let State::Done(reply) = core::mem::replace(&mut *state, State::Running)
            else { unreachable!() };
        drop(state);
        let result = match reply {
            Err(code) => Err(code),
            Ok(Reply::Written(n)) => Ok(n as i64),
            Ok(Reply::Bytes(data)) => {
                let short = f.rdx < data.len() as u64;
                if short || space.write(f.rsi, &data).is_err() {
                    *self.tickets.entries[i].state.lock() = State::Done(Ok(Reply::Bytes(data)));
                    return Err(if short { -28 } else { -14 });
                }
                Ok(data.len() as i64)
            }
        };
        self.tickets.entries.remove(i);
        result
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // A claimed transaction owns its data and mount until completion.
        // No queued write may start after its process has been destroyed.
        for ticket in &self.tickets.entries {
            let mut slot = ticket.state.lock();
            if matches!(*slot, State::Queued(_) | State::Submitted(_)) { *slot = State::Done(Err(-125)); }
        }
    }
}
