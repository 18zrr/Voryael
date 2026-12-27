//! Process-owned byte streams and event counters. A blocking call parks the
//! register file, never the broker. Revisit only after an event or timeout.
use super::*;
use core::cmp::min;
#[path = "select.rs"]
mod select;

pub(super) const CAPACITY: usize = 4096;
const MAX_IOV: usize = 16;
const MAX_TRANSFER: usize = 65536;
const WOULD_BLOCK: i64 = i64::MIN;

// Keep a full PIPE_BUF transfer contiguous and cache-line aligned after a
// drain. Partial reads retain the offset of every byte still in the ring.
#[repr(align(64))]
struct Storage([u8; CAPACITY]);

pub(super) struct Pipe {
    bytes: alloc::boxed::Box<Storage>,
    start: usize,
    len: usize,
    pub(super) reader: Option<usize>,
    pub(super) writer: Option<usize>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Buffer {
    addr: u64,
    len: usize,
}

impl Buffer {
    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.len != 0 && self.addr < end && self.addr.saturating_add(self.len as u64) > start
    }
}

struct Watch {
    fd: i32,
    events: u16,
    revents: u16,
    generation: Option<u64>,
}

enum Request {
    Transfer { generation: u64, write: bool, bufs: Vec<Buffer> },
    Poll { dest: Buffer, watches: Vec<Watch> },
    Select(select::Selection),
    Events { dest: Buffer, generation: u64 },
}

/// Keep immutable descriptor identities and user ranges, never a borrow
/// of the supervisor alias. A peer can change both iovecs and pollfds
/// during a sleep. Only the original ranges may be touched on completion.
pub(in crate::native) struct Pending {
    serial: u64,
    until: u64,
    request: Request,
}

impl Pending {
    pub(in crate::native) fn ready(&self, files: &Table, now: u64) -> bool {
        files.serial != self.serial || now >= self.until
    }

    pub(in crate::native) fn timed(&self) -> bool { self.until != u64::MAX }

    pub(in crate::native) fn interrupt(&self, s: &mut Space) {
        if let Request::Select(sel) = &self.request { sel.remainder(s, self.until); }
    }

    pub(in crate::native) fn revoked(&self, start: u64, end: u64, unreadable: bool) -> bool {
        match &self.request {
            Request::Transfer { write, bufs, .. } => (unreadable || !write) &&
                bufs.iter().any(|b| b.overlaps(start, end)),
            Request::Poll { dest, .. } | Request::Events { dest, .. } => dest.overlaps(start, end),
            Request::Select(sel) => sel.overlaps(start, end),
        }
    }
}

// Preflight *all* fragments, including aliases of the iovec array itself,
// before changing a stream offset, consuming an event or writing one byte.
fn validate(s: &mut Space, bufs: &[Buffer], mut count: usize, output: bool) -> Result<(), i64> {
    for b in bufs {
        if count == 0 { break; }
        let n = min(count, b.len);
        if !s.valid(b.addr, n, output) { return Err(-14); }
        if output { s.prime_output(b.addr, n).map_err(|_| -12i64)?; }
        count -= n;
    }
    debug_assert_eq!(count, 0);
    Ok(())
}

impl Pipe {
    #[inline(always)]
    fn transfer(&mut self, s: &mut Space, bufs: &[Buffer], n: usize, write: bool) -> i64 {
        if n == 0 { return 0; }
        let count = if write {
            if self.reader.is_none() { return -32; }
            let room = CAPACITY - self.len;
            // POSIX PIPE_BUF applies to the whole writev, even at wraparound.
            if room == 0 || (n <= CAPACITY && room < n) { return WOULD_BLOCK; }
            min(n, room)
        } else {
            if self.len == 0 && self.writer.is_some() { return WOULD_BLOCK; }
            min(n, self.len)
        };
        // A single range can be checked and borrowed in one operation,
        // including both ends of a wrapped ring. Vectors still require a
        // full preflight before any user bytes or pipe state can change.
        if bufs.len() > 1 {
            if let Err(e) = validate(s, bufs, count, !write) { return e; }
        }
        let mut left = count;
        let mut pos = if write { (self.start + self.len) % CAPACITY } else { self.start };
        for b in bufs {
            if left == 0 { break; }
            let len = min(b.len, left);
            let first = min(CAPACITY - pos, len);
            if write {
                let Some(src) = s.data(b.addr, len) else { return -14 };
                self.bytes.0[pos..pos+first].copy_from_slice(&src[..first]);
                if len > first { self.bytes.0[..len-first].copy_from_slice(&src[first..]); }
            } else {
                let dst = match s.output(b.addr, len) {
                    Ok(dst) => dst,
                    Err(e) => return e,
                };
                dst[..first].copy_from_slice(&self.bytes.0[pos..pos+first]);
                if len > first { dst[first..].copy_from_slice(&self.bytes.0[..len-first]); }
            }
            left -= len;
            pos = (pos + len) % CAPACITY;
        }
        if write {
            self.len += count;
        } else {
            self.len -= count;
            self.start = if self.len == 0 { 0 } else { pos };
        }
        count as i64
    }
}

/// Scatter a counter only after the entire eight-byte result is writable.
/// A failed read must leave both the descriptor and earlier vectors intact.
pub(super) fn write_count(s: &mut Space, bufs: &[Buffer], value: u64) -> Result<(), i64> {
    let bytes = value.to_ne_bytes();
    if bufs.len() == 1 {
        s.output(bufs[0].addr, 8)?.copy_from_slice(&bytes);
        return Ok(());
    }
    validate(s, bufs, 8, true)?;
    let mut left = &bytes[..];
    for b in bufs {
        if left.is_empty() { break; }
        let (part, rest) = left.split_at(b.len.min(left.len()));
        s.output(b.addr, part.len())?.copy_from_slice(part);
        left = rest;
    }
    Ok(())
}

fn counter(s: &mut Space, bufs: &[Buffer], n: usize, write: bool, value: &mut u64, semaphore: bool) -> i64 {
    if n < 8 { return -22; }
    if write {
        let Some(first) = bufs.iter().find(|b| b.len != 0) else { return -22 };
        if first.len < 8 { return -22; }
        let Some(bytes) = s.data(first.addr, 8) else { return -14 };
        let v = u64::from_ne_bytes(bytes.try_into().unwrap());
        if v == u64::MAX { return -22; }
        if v >= u64::MAX - *value { return WOULD_BLOCK; }
        *value += v;
    } else {
        if *value == 0 { return WOULD_BLOCK; }
        let v = if semaphore { 1 } else { *value };
        if let Err(e) = write_count(s, bufs, v) { return e; }
        *value -= v;
    }
    8
}

impl Table {
    pub(super) fn pipe(&mut self, s: &mut Space, f: &InterruptFrame) -> Result<i64, i64> {
        let flags = if f.rax == 22 { 0 } else { f.rsi };
        if flags & !(NONBLOCK | CLOEXEC) != 0 { return Err(-22); }
        if !s.valid(f.rdi, 8, true) { return Err(-14); }
        let bytes = crate::allocator::try_box_with(-12i64, || Ok(Storage([0; CAPACITY])))?;
        let index = vacant(&mut self.pipes, self.next_pipe, self.limit)?;
        let rd = self.add(Object::Pipe { index, write: false }, flags)? as u64;
        let reader = self.entry(rd).unwrap().index;
        self.pipes[index] = Some(Pipe { bytes, start: 0, len: 0, reader: Some(reader), writer: None });
        self.next_pipe = index + 1;
        let wr = match self.add(Object::Pipe { index, write: true }, flags) {
            Ok(n) => n as u64,
            Err(e) => { self.close(rd); return Err(e); }
        };
        self.pipes[index].as_mut().unwrap().writer = Some(self.entry(wr).unwrap().index);
        if s.write(f.rdi, &(rd | (wr << 32)).to_ne_bytes()).is_err() {
            self.close(rd);
            self.close(wr);
            return Err(-14);
        }
        Ok(0)
    }

    pub(super) fn event(&mut self, f: &InterruptFrame) -> Result<i64, i64> {
        let flags = if f.rax == 284 { 0 } else { f.rsi };
        if flags & !(NONBLOCK | CLOEXEC | 1) != 0 { return Err(-22); }
        self.add(Object::Event { count: f.rdi as u32 as u64, semaphore: flags & 1 != 0 }, flags)
            .map(|n| n as i64)
    }

    pub(super) fn ioctl(&mut self, s: &mut Space, f: &InterruptFrame) -> i64 {
        let Some(entry) = self.entry(f.rdi) else { return -9 };
        match f.rsi {
            0x5450 | 0x5451 => {
                self.slots[f.rdi as usize].as_mut().unwrap().cloexec = f.rsi == 0x5451;
                return 0;
            }
            0x5421 => {
                let Some(bytes) = s.data(f.rdx, 4) else { return -14 };
                let nonblock = i32::from_ne_bytes(bytes.try_into().unwrap()) != 0;
                self.objects[entry.index].as_mut().unwrap().nonblock = nonblock;
                self.serial += 1;
                return 0;
            }
            _ => {}
        }
        let count = match (&self.objects[entry.index].as_ref().unwrap().object, f.rsi) {
            (Object::Pipe { index, .. }, 0x541b) => self.pipes[*index].as_ref().unwrap().len,
            _ => return -25,
        };
        if s.write(f.rdx, &(count as i32).to_ne_bytes()).is_err() { -14 } else { 0 }
    }

    fn events(&self, fd: i32, requested: u16) -> u16 {
        if fd < 0 { return 0; }
        let Some(entry) = self.entry(fd as u64) else { return 32 };
        self.readiness(entry.index, requested)
    }

    pub(super) fn readiness(&self, index: usize, requested: u16) -> u16 {
        match self.objects[index].as_ref().unwrap().object {
            Object::Input | Object::Archive(_) => requested & 1,
            Object::Temporary(_) => requested & 5,
            Object::Console => requested & 4,
            Object::Pipe { index, write } => {
                let p = self.pipes[index].as_ref().unwrap();
                if write {
                    (if p.reader.is_none() { 8 } else { 0 })
                        | if p.len < CAPACITY { requested & (4 | 256) } else { 0 }
                } else {
                    (if p.len != 0 { requested & (1 | 64) } else { 0 })
                        | if p.writer.is_none() { 16 } else { 0 }
                }
            }
            Object::Poller(ref p) => if p.ready() { requested & (1 | 64) } else { 0 },
            Object::Timer(t) => if t.ready() { requested & 1 } else { 0 },
            Object::Event { count, .. } => {
                (if count != 0 { requested & 1 } else { 0 })
                    | if count < u64::MAX - 1 { requested & 4 } else { 0 }
            }
        }
    }

    fn poll(&self, s: &mut Space, f: &InterruptFrame, previous: Option<Pending>) -> Result<i64, Pending> {
        if previous.is_none() && f.rsi > self.soft_fds as u64 { return Ok(-22); }
        let now = timer::monotonic();
        let until = match timeout(s, now, f.rdx, f.rax == 271, &previous) {
            Ok(t) => t, Err(e) => return Ok(e),
        };
        let n = f.rsi as usize * 8;
        if !s.valid(f.rdi, n, true) { return Ok(-14); }
        let mut watches = if let Some(prev) = previous {
            let Request::Poll { watches, .. } = prev.request else { return Ok(-22) };
            watches
        } else {
            let mut watches = Vec::new();
            if watches.try_reserve_exact(f.rsi as usize).is_err() { return Ok(-12); }
            let Some(input) = s.data(f.rdi, n) else { return Ok(-14) };
            for spec in input.chunks_exact(8) {
                let fd = i32::from_ne_bytes(spec[..4].try_into().unwrap());
                watches.push(Watch { fd, events: u16::from_ne_bytes(spec[4..6].try_into().unwrap()),
                    revents: 0, generation: self.entry(fd as u64).map(|e| e.generation) });
            }
            watches
        };
        let mut count = 0;
        for w in &mut watches {
            w.revents = if self.entry(w.fd as u64).map(|e| e.generation) != w.generation {
                32 // POLLNVAL, even after an atomic dup2 into the same slot
            } else { self.events(w.fd, w.events) };
            count += i64::from(w.revents != 0);
        }
        if count == 0 && now < until {
            return Err(Pending { serial: self.serial, until,
                request: Request::Poll { dest: Buffer { addr: f.rdi, len: n }, watches } });
        }
        if s.prime_output(f.rdi, n).is_err() { return Ok(-12); }
        for (i, w) in watches.iter().enumerate() {
            if s.write(f.rdi + (i * 8 + 6) as u64, &w.revents.to_ne_bytes()).is_err() { return Ok(-14); }
        }
        Ok(count)
    }

    // Both the broker and the exclusive lane use exactly the same endpoint
    // lifetime, nonblocking conversion and progress accounting.
    // Specialize the one-buffer path so the compiler can eliminate
    // vector preflight and iteration without a second copy implementation.
    #[inline(always)]
    fn stream(&mut self, entry: Entry, s: &mut Space, bufs: &[Buffer], n: usize, write: bool) -> Option<i64> {
        let desc = self.objects[entry.index].as_mut().unwrap();
        let nonblock = desc.nonblock;
        let result = match &mut desc.object {
            Object::Pipe { index, write: end } if *end == write => {
                self.pipes[*index].as_mut().unwrap().transfer(s, bufs, n, write)
            }
            Object::Event { count, semaphore } => {
                counter(s, bufs, n, write, count, *semaphore)
            }
            Object::Timer(t) if !write => {
                if n < 8 { -22 } else if !t.ready() { WOULD_BLOCK }
                else { self.read_timer(s, entry.index, bufs) }
            }
            Object::Timer(_) | Object::Poller(_) => -22,
            Object::Pipe { .. } => -9,
            _ => return None,
        };
        if result == WOULD_BLOCK && nonblock { return Some(-11); }
        if result > 0 {
            self.serial += 1;
            if !self.interests.is_empty() { self.stream_changed(entry.index, write); }
        }
        Some(result)
    }

    fn transfer(&mut self, entry: Entry, s: &mut Space, bufs: &[Buffer], n: usize, write: bool) -> i64 {
        if let Some(result) = self.stream(entry, s, bufs, n, write) { return result; }
        self.regular_transfer(entry, s, bufs, n, write, Position::default())
    }

    fn regular_transfer(&mut self, entry: Entry, s: &mut Space, bufs: &[Buffer], n: usize,
                        write: bool, position: Position) -> i64 {
        let at = position.offset;
        match &mut self.objects[entry.index].as_mut().unwrap().object {
            Object::Temporary(file) => {
                if self.temporary.directory(*file) { return -21; }
                let access = file.flags & 3;
                if (write && access == 0) || (!write && access == 1) { return -9; }
                if n == 0 { return 0; }
                let size = self.temporary.len(*file);
                let append = position.append.unwrap_or(file.flags & temporary::APPEND != 0);
                let mut pos = if write && append { size }
                    else { at.unwrap_or(file.pos) };
                let count = if write { n } else { n.min(size.saturating_sub(pos)) };
                if let Err(e) = validate(s, bufs, count, !write) { return e; }
                // A vector may itself name any mapping of this same inode.
                // Snapshot the complete transfer before writing either side;
                // never borrow a file frame and a mutable alias together.
                if self.temporary.has_mappings() {
                    let mut staged = Vec::new();
                    if staged.try_reserve_exact(count).is_err() { return -12; }
                    staged.resize(count, 0);
                    if !write { self.temporary.read(*file, pos, &mut staged); }
                    let mut cursor = 0;
                    for b in bufs {
                        if cursor == count { break; }
                        let end = cursor + b.len.min(count - cursor);
                        let part = &mut staged[cursor..end];
                        if write {
                            part.copy_from_slice(s.data(b.addr, part.len()).unwrap());
                        } else {
                            s.write(b.addr, part).unwrap();
                        }
                        cursor = end;
                    }
                    let Some(end) = pos.checked_add(count) else { return -22 };
                    if write {
                        if let Err(e) = self.temporary.prepare_write(*file, pos, end) { return e; }
                        self.temporary.write(*file, pos, &staged);
                    }
                    if at.is_none() { file.pos = end; }
                    return count as i64;
                }
                if write {
                    let Some(end) = pos.checked_add(count) else { return -22 };
                    if let Err(e) = self.temporary.prepare_write(*file, pos, end) { return e; }
                }
                // The compatibility root is stopped, with no swapping or
                // peer mutation during a copy. All vectors are preflighted.
                let mut left = count;
                for b in bufs {
                    if left == 0 { break; }
                    let len = left.min(b.len);
                    if write {
                        self.temporary.write(*file, pos, s.data(b.addr, len).unwrap());
                    } else {
                        self.temporary.read(*file, pos, s.output(b.addr, len).unwrap());
                    }
                    left -= len;
                    pos += len;
                }
                if at.is_none() { file.pos = pos; }
                count as i64
            }
            Object::Archive(file) if !write => {
                let offset = at.unwrap_or(file.pos);
                let data = file.bytes.get(offset..).unwrap_or_default();
                let count = min(n, data.len());
                if let Err(e) = validate(s, bufs, count, true) { return e; }
                let mut pos = 0;
                for b in bufs {
                    if pos == count { break; }
                    let end = min(count, pos + b.len);
                    s.write(b.addr, &data[pos..end]).unwrap();
                    pos = end;
                }
                if at.is_none() { file.pos += count; }
                count as i64
            }
            Object::Archive(_) => -9,
            _ if at.is_some() => -29,
            Object::Input if !write => 0,
            Object::Console if write => {
                if let Err(e) = validate(s, bufs, n, false) { return e; }
                for b in bufs {
                    for &c in s.data(b.addr, b.len).unwrap() { log::putc(c); }
                }
                n as i64
            }
            _ => -9,
        }
    }

    /// Only a sole surviving thread running on the BSP may use this path.
    /// When another thread is parked its wakeup must go through the broker.
    pub(in crate::native) fn quick(&mut self, s: &mut Space, f: &InterruptFrame) -> Option<i64> {
        if !self.interests.is_empty() || !self.alarms.is_empty() { return None; }
        let entry = self.entry(f.rdi)?;
        let n = min(f.rdx as usize, MAX_TRANSFER);
        let result = self.stream(entry, s, &[Buffer { addr: f.rsi, len: n }], n, f.rax == 1)?;
        (result != WOULD_BLOCK).then_some(result)
    }

    pub(in crate::native) fn io(&mut self, s: &mut Space, f: &InterruptFrame,
                                previous: Option<Pending>) -> Result<i64, Pending> {
        if matches!(f.rax, 7 | 271) { return self.poll(s, f, previous); }
        if matches!(f.rax, 23 | 270) { return self.select(s, f, previous); }
        if matches!(f.rax, 232 | 281 | 441) {
            let Some(entry) = self.entry(f.rdi) else { return Ok(-9) };
            if let Some(prev) = &previous {
                let Request::Events { generation, .. } = prev.request else { return Ok(-22) };
                if generation != entry.generation { return Ok(-9); }
            }
            let now = timer::monotonic();
            let until = match timeout(s, now, f.r10, f.rax == 441, &previous) {
                Ok(t) => t, Err(e) => return Ok(e),
            };
            let count = f.rdx as i32;
            if count <= 0 || count > i32::MAX / 12 { return Ok(-22); }
            let n = self.epoll_wait(entry.index, s, f.rsi, count as usize);
            if n != 0 || now >= until { return Ok(n); }
            // Future registrations can increase this batch while we sleep.
            // Bound it by the launch-wide interest quota and require the
            // whole possible destination to be writable *now*. A mapping
            // created after the call cannot retroactively grant access.
            let len = (count as usize).min(self.limit) * 12;
            if !s.valid(f.rsi, len, true) { return Ok(-14); }
            return Err(Pending { serial: self.serial, until, request: Request::Events {
                dest: Buffer { addr: f.rsi, len }, generation: entry.generation,
            } });
        }
        let Some(entry) = self.entry(f.rdi) else { return Ok(-9) };
        if let Some(mut pending) = previous {
            let Request::Transfer { generation, bufs, write } = &pending.request else { return Ok(-22) };
            if *generation != entry.generation { return Ok(-9); }
            let total = bufs.iter().map(|b| b.len).sum();
            let n = self.transfer(entry, s, bufs, total, *write);
            if n != WOULD_BLOCK { return Ok(n); }
            pending.serial = self.serial;
            return Err(pending);
        }
        let write = matches!(f.rax, 1 | 18 | 20 | 296 | 328);
        let position = match Position::parse(f) {
            Ok(pos) => pos, Err(e) => return Ok(e),
        };
        let mut bufs = [Buffer::default(); MAX_IOV];
        let mut total = 0;
        let count = if matches!(f.rax, 19 | 20 | 295 | 296 | 327 | 328) {
            if f.rdx > MAX_IOV as u64 { return Ok(-22); }
            let Some(list) = s.data(f.rsi, f.rdx as usize * 16) else { return Ok(-14) };
            for (dst, spec) in bufs.iter_mut().zip(list.chunks_exact(16)) {
                dst.addr = u64::from_ne_bytes(spec[..8].try_into().unwrap());
                dst.len = usize::from_ne_bytes(spec[8..].try_into().unwrap());
                if dst.len > MAX_TRANSFER - total { return Ok(-22); }
                total += dst.len;
            }
            f.rdx as usize
        } else {
            total = min(f.rdx as usize, MAX_TRANSFER);
            bufs[0] = Buffer { addr: f.rsi, len: total };
            1
        };
        if position.offset.is_some() || position.append.is_some() {
            return Ok(self.regular_transfer(entry, s, &bufs[..count], total, write, position));
        }
        let result = self.transfer(entry, s, &bufs[..count], total, write);
        if result == WOULD_BLOCK {
            if bufs[..count].iter().any(|b| !s.valid(b.addr, b.len, !write)) { return Ok(-14); }
            let mut saved = Vec::new();
            if saved.try_reserve_exact(count).is_err() { return Ok(-12); }
            saved.extend_from_slice(&bufs[..count]);
            return Err(Pending { serial: self.serial, until: u64::MAX,
                request: Request::Transfer { generation: entry.generation, write, bufs: saved } });
        }
        Ok(result)
    }
}

#[derive(Default)]
struct Position {
    offset: Option<usize>,
    append: Option<bool>,
}

impl Position {
    /// x86-64 passes the complete position in r10; the split high word in
    /// r8 is unused. Only the v2 calls allow -1 to mean the shared cursor.
    fn parse(f: &InterruptFrame) -> Result<Self, i64> {
        let mut pos = Self::default();
        let v2 = matches!(f.rax, 327 | 328);
        if v2 {
            pos.append = match f.r9 as u32 {
                0 => None,
                0x10 if f.rax == 328 => Some(true),  // RWF_APPEND
                0x20 if f.rax == 328 => Some(false), // RWF_NOAPPEND
                0x30 => return Err(-22),
                _ => return Err(-95),
            };
        }
        if matches!(f.rax, 17 | 18 | 295 | 296) || v2 && f.r10 != u64::MAX {
            if f.r10 > i64::MAX as u64 { return Err(-22); }
            pos.offset = Some(f.r10 as usize);
        }
        Ok(pos)
    }
}

/// Snapshot relative timeouts once, even when a peer changes the timespec
/// during a wakeup that leaves the requested descriptors unready.
fn timeout(s: &mut Space, now: u64, value: u64, timespec: bool, old: &Option<Pending>) -> Result<u64, i64> {
    if let Some(p) = old { return Ok(p.until); }
    let delta = if timespec {
        if value == 0 { return Ok(u64::MAX); }
        timerfd::nanos(s.data(value, 16).ok_or(-14i64)?)?
    } else {
        let ms = value as i32;
        if ms < 0 { return Ok(u64::MAX); }
        ms as u64 * 1_000_000
    };
    Ok(now.saturating_add(delta).min(u64::MAX - 1))
}
