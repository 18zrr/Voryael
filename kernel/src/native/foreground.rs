//! Installed CPL3 jobs. Each child has private pages; the BSP broker alone
//! owns the byte pipes, terminal endpoints and explicit document selections.
use super::{Context, Service, PAGE, SLICE};
use crate::{
    diagnostics,
    keyboard::{self, Key},
};
use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use crate::process::{Lease, ProcessState};
use crate::updater::SystemApps;
#[path = "foreground_io.rs"]
mod foreground_io;
#[path = "background.rs"]
mod background;
use foreground_io::{Endpoint, Failure, Pipe, CHUNK};

const LIMIT: usize = 256 * 1024;
const WAIT: i64 = i64::MIN; // broker-only; never returned to a program
const AGAIN: i64 = i64::MIN + 1; // a nested command still has runnable work
// Persistent receipt bit positions: append new packages at the end.
pub(crate) const TOOLS: &[&str] = &[
    "terminal", "echo", "upper", "code", "photos", "lua", "python", "wasm", "sample",
];
pub(super) const ARCHIVE: &[u8] = include!(concat!(env!("OUT_DIR"), "/installed-apps.rs"));
type Result<T> = core::result::Result<T, &'static str>;

fn file(path: &str, max: usize) -> Result<Vec<u8>> {
    crate::fs::at(path, false, |fs, name| {
        let f = fs.open(name)?;
        if f.is_directory || f.size > max as u64 {
            return Err(voryael_storage::FsError::InvalidPath);
        }
        fs.read(&f)
    })
    .map_err(|_| "file unavailable or too large")
}
fn executable(name: &str, apps: &mut SystemApps) -> Result<Service> {
    if let Some(i) = TOOLS.iter().position(|&s| s == name) {
        if !apps.enabled(i)? {
            return Err("system package is removed");
        }
        let member =
            super::super::archive::named(ARCHIVE, name).ok_or("app not bundled")?;
        return Service::from_bytes(member.bytes);
    }
    if !name.starts_with("/packages/") {
        return Err("unknown foreground application");
    }
    let bytes = crate::fs::at(name, false, |fs, path| {
        if fs.name() != "signed-packages" {
            return Err(voryael_storage::FsError::PermissionDenied);
        }
        let f = fs.open(path)?;
        fs.read(&f)
    })
    .map_err(|_| "package executable unavailable")?;
    Service::from_bytes(&bytes)
}

fn transfer(p: &Service, addr: usize, data: &mut [u8], out: bool) -> core::result::Result<(), i64> {
    addr.checked_add(data.len()).ok_or(-14i64)?;
    for (i, c) in data.chunks_mut(PAGE).enumerate() {
        p.pages.transfer(addr + i * PAGE, c, out)?;
    }
    Ok(())
}
fn read_bytes(p: &Service, addr: usize, n: usize, offset: usize, bytes: &[u8]) -> i64 {
    if n > CHUNK {
        return -22;
    }
    let tail = bytes.get(offset..).unwrap_or_default();
    let bytes = &tail[..tail.len().min(n)];
    let mut block = [0; CHUNK];
    block[..bytes.len()].copy_from_slice(bytes);
    transfer(p, addr, &mut block[..bytes.len()], true).map_or_else(|e| e, |_| bytes.len() as i64)
}
fn key(e: keyboard::KeyEvent) -> i64 {
    match e.key {
        Key::Char(c) if e.ctrl => i64::from(c.to_ascii_uppercase() & 31),
        Key::Char(c) => i64::from(c),
        Key::Escape => 27,
        Key::Enter => 13,
        Key::Tab => 9,
        Key::Backspace => 8,
        Key::Left => 256,
        Key::Right => 257,
        Key::Up => 258,
        Key::Down => 259,
        Key::Home => 260,
        Key::End => 261,
        Key::Delete => 262,
        Key::F(n) => 300 + i64::from(n),
        _ => 0,
    }
}

struct Document {
    bytes: Vec<u8>,
    destination: Option<crate::fs::Destination>,
}
impl Document {
    fn select(path: &str, writable: bool) -> Result<Self> {
        if !writable {
            return Ok(Self { bytes: file(path, 65536)?, destination: None });
        }
        let (destination, bytes) = crate::fs::Destination::select(path, true)
            .map_err(|_| "document unavailable or too large")?;
        Ok(Self { bytes, destination: Some(destination) })
    }
    fn replace(&mut self, bytes: Vec<u8>) -> i64 {
        let Some(destination) = &mut self.destination else { return -13 };
        if destination.save(Some(&self.bytes), &bytes).is_err() { return -13; }
        self.bytes = bytes;
        0
    }
}
#[derive(Default)]
struct Grants {
    docs: Vec<Document>,
    window: bool,
    tcp: Option<core::net::SocketAddrV4>,
}
impl Grants {
    fn parse(mut stage: &str) -> Result<(Self, &str)> {
        let mut grants = Self::default();
        while stage.starts_with("--") {
            let (flag, rest) = stage
                .split_once(char::is_whitespace)
                .ok_or("missing app after grant")?;
            if flag == "--window" {
                grants.window = true;
            } else if let Some(addr) = flag.strip_prefix("--tcp=") {
                let addr: core::net::SocketAddrV4 =
                    addr.parse().map_err(|_| "expected --tcp=IPv4:port")?;
                if addr.port() == 0 {
                    return Err("expected nonzero TCP port");
                }
                grants.tcp = Some(addr);
            } else if let Some(path) = flag
                .strip_prefix("--read=")
                .or_else(|| flag.strip_prefix("--edit="))
            {
                if grants.docs.len() == 4 {
                    return Err("four documents maximum");
                }
                grants.docs.try_reserve(1).map_err(|_| "no document memory")?;
                grants
                    .docs
                    .push(Document::select(path, flag.starts_with("--edit="))?);
            } else {
                return Err("unknown foreground grant");
            }
            stage = rest.trim_start();
        }
        Ok((grants, stage))
    }
}
struct Network {
    target: core::net::SocketAddrV4,
    streams: crate::net::streams::Streams,
}
impl Network {
    fn call(&mut self, p: &Service, ctx: &Context) -> i64 {
        let f = &ctx.user.regs;
        self.streams.poll();
        let fd = f.rdi;
        match f.rax {
            50 if fd == u64::from(u32::from(*self.target.ip()))
                && f.rsi == u64::from(self.target.port()) =>
            {
                self.streams
                    .connect(self.target.ip().octets(), self.target.port())
            }
            50 => -13,
            51 => self.streams.ready(fd),
            52 | 53 | 58 => {
                if f.rdx > CHUNK as u64 {
                    return -22;
                }
                let mut buf = [0; CHUNK];
                let buf = &mut buf[..f.rdx as usize];
                if f.rax == 52 {
                    if let Err(e) = transfer(p, f.rsi as usize, buf, false) {
                        return e;
                    }
                    return self.streams.send(fd, buf);
                }
                let n = self.streams.recv(fd, buf, true);
                if n <= 0 {
                    return n;
                }
                let bytes = &mut buf[..n as usize];
                if let Err(e) = transfer(p, f.rsi as usize, bytes, true) {
                    return e;
                }
                if f.rax == 58 {
                    n
                } else {
                    self.streams.recv(fd, bytes, false)
                }
            }
            54 => self.streams.close(fd),
            _ => -13,
        }
    }
}
struct Io {
    app_id:Option<u8>,
    staging: Vec<u8>,
    args: String,
    input: Vec<u8>,
    output: VecDeque<u8>,
    docs: Vec<Document>,
    network: Option<Network>,
    reader: Option<Endpoint>,
    writer: Option<Endpoint>,
    tty: bool,
    tty_key: Option<i64>,
    window: bool,
    launcher: bool,
    child: Option<Box<Job>>,
    written: usize,
    output_error: Option<&'static str>,
    lease: Lease,
}
impl Io {
    fn write(&mut self, p: &Service, addr: usize, n: usize) -> i64 {
        if n > CHUNK {
            return -22;
        }
        if n > LIMIT - self.written {
            self.output_error = Some("app output budget exhausted");
            return -28;
        }
        let mut bytes = [0; CHUNK];
        if let Err(e) = transfer(p, addr, &mut bytes[..n], false) {
            return e;
        }
        if let Some(endpoint) = &self.writer {
            let mut pipe = endpoint.lock();
            if pipe.reader_closed { return -32; }
            if n > CHUNK - pipe.queue.len() { return WAIT; }
            pipe.queue.extend(&bytes[..n]);
        } else {
            if self.output.try_reserve(n).is_err() {
                // A program may ignore the failed write and exit normally.
                // Never publish the resulting partial redirection.
                self.output_error = Some("no app output memory");
                return -12;
            }
            self.output.extend(&bytes[..n]);
        }
        self.written += n;
        n as i64
    }
    fn read(&mut self, p: &Service, addr: usize, n: usize, offset: usize) -> i64 {
        let Some(endpoint) = &self.reader else {
            return read_bytes(p, addr, n, offset, &self.input);
        };
        if n > CHUNK {
            return -22;
        }
        let mut pipe = endpoint.lock();
        if offset != pipe.offset {
            return -29;
        }
        if n != 0 && pipe.queue.is_empty() && !pipe.writer_closed {
            return WAIT;
        }
        let n = n.min(pipe.queue.len());
        let result = read_bytes(p, addr, n, 0, pipe.queue.make_contiguous());
        if result >= 0 {
            pipe.queue.drain(..n);
            pipe.offset += n;
        }
        result
    }
    fn start_command(&mut self, p: &Service, addr: usize, n: usize) -> i64 {
        if self.child.is_some() {
            return -16;
        }
        if !(1..=256).contains(&n) {
            return -22;
        }
        let mut buf = [0; 256];
        if let Err(e) = transfer(p, addr, &mut buf[..n], false) {
            return e;
        }
        let Ok(line) = core::str::from_utf8(&buf[..n]) else {
            return -22;
        };
        let job = Job::parse(line, self.lease.id(), false).unwrap_or_else(Job::failed);
        let Ok(child) = super::super::zen_threads::boxed(job) else { return -12 };
        self.child = Some(child);
        0
    }
    fn pump_command(&mut self, p: &Service, addr: usize, n: usize) -> i64 {
        let Some(job) = self.child.as_mut() else {
            return -9;
        };
        if n == 0 || n > CHUNK {
            return -22;
        }
        // Never run an unbounded nested broker loop inside an outer syscall.
        // Keep the Terminal context stopped at 81 until a result is available.
        if !job.done && job.stdout().is_none() {
            match job.turn() {
                Ok(true) => {}
                // A later pipeline stage can be displaying a modal document
                // while the first stage requests raw Terminal input. Finish
                // the visible key request before Terminal repaints over it.
                Ok(false) if job.keyboard_owner().is_some() => return WAIT,
                Ok(false) if job.processes.iter().any(Process::waiting_key) => return -11,
                Ok(false) => return WAIT,
                Err(e) => job.fail(e),
            }
        }
        if let Some(output) = job.stdout() {
            let result = read_bytes(p, addr, n, 0, output.make_contiguous());
            if result > 0 { output.drain(..result as usize); }
            return result;
        }
        if let Some(error) = &mut job.error {
            let result = error.read(n, |bytes| transfer(p, addr, bytes, true));
            if result != 0 { return result; }
        }
        if !job.done { return AGAIN; }
        self.child = None;
        0
    }
    fn call(&mut self, p: &Service, ctx: &Context) -> i64 {
        let f = &ctx.user.regs;
        let (a, b, c, d) = (
            f.rdi as usize,
            f.rsi as usize,
            f.rdx as usize,
            f.r10 as usize,
        );
        match f.rax {
            0 => 1,
            17 => self.lease.id() as i64,
            86 => self.lease.info().parent as i64,
            103 => self.lease.info().group as i64,
            104 => self.lease.info().session as i64,
            93 | 94 => super::super::identity(),
            95 | 96 => crate::timer::time(f.rdi, f.rax == 96)
                .map_or_else(|e| e, |ns| ns.min(i64::MAX as u64) as i64),
            38 => {
                if self.reader.is_some() {
                    -29
                } else {
                    self.input.len() as i64
                }
            }
            2 => self.write(p, a, b),
            7 => self.read(p, a, b, c),
            75 => read_bytes(p, a, b, c, self.args.as_bytes()),
            76 => self.docs.len() as i64,
            50..=54 | 58 if self.network.is_some() => self.network.as_mut().unwrap().call(p, ctx),
            77 => match self.docs.get(a) {
                Some(doc) => read_bytes(p, b, c, d, &doc.bytes),
                None => -13,
            },
            78 if self.docs.get(a).is_some_and(|doc| doc.destination.is_some()) && c <= 64 * 1024 => {
                let mut bytes = Vec::new();
                if bytes.try_reserve_exact(c).is_err() { return -12; }
                bytes.resize(c, 0);
                if let Err(e) = transfer(p, b, &mut bytes, false) {
                    return e;
                }
                self.docs[a].replace(bytes)
            }
            64 if self.window => 320 | (200 << 16) | (1i64 << 32),
            65 if self.window && (b, c) == (320, 200) => {
                let bytes = crate::wm::surface::BYTES;
                let staging = &mut self.staging;
                if staging.try_reserve_exact(bytes - staging.len()).is_err() { return -12; }
                staging.resize(bytes, 0);
                if let Err(e) = transfer(p, a, staging, false) {
                    return e;
                }
                crate::wm::show_app_surface(self.lease.id(), staging, self.app_id);
                0
            }
            // A grant can create a window. Only the owner of the last
            // complete commit can claim the next graphical key.
            79 if self.window && crate::wm::owns_app_surface(self.lease.id()) =>
                self.tty_key.take().unwrap_or(WAIT),
            80 if self.launcher => self.start_command(p, a, b),
            81 if self.launcher => self.pump_command(p, a, b),
            82 if self.launcher && a <= u16::MAX as usize => {
                if let Some(child) = self
                    .child
                    .as_mut()
                    .and_then(|job| job.processes.iter_mut().find(|p| p.waiting_key()))
                {
                    child.io.tty_key = Some(a as i64);
                    0
                } else {
                    -11
                }
            }
            83 if self.tty => self.tty_key.take().unwrap_or(WAIT),
            11..=14 | 16 | 30..=37 | 50..=74 | 78..=83 => -13,
            _ => -38,
        }
    }
}

struct Process {
    // Absent only while a background worker owns the entire user root.
    service: Option<Box<Service>>,
    // An application may narrow its CPU set within the operator's mask.
    allowed: u32,
    io: Io,
    blocked: bool,
    exited: bool,
    ticks: u32,
    calls: u32,
    result: Option<u64>,
}
impl Process {
    fn new(
        apps: &mut SystemApps,
        name: &str,
        args: &str,
        paths: &[&str],
        input: Vec<u8>,
        tty: bool,
        parent: u32,
        leader: Option<u32>,
        grants: Grants,
    ) -> Result<Self> {
        let service = crate::allocator::try_box_with("no service memory", || executable(name, apps))?;
        if name == "terminal" && tty {
            return Err("terminal already open");
        }
        let mut docs = grants.docs;
        if name == "code" {
            if !(1..=4).contains(&(paths.len() + docs.len())) {
                return Err("Code needs one to four existing documents");
            }
            docs.try_reserve_exact(paths.len()).map_err(|_| "no document memory")?;
            for &path in paths {
                docs.push(Document::select(path, true)?);
            }
        }
        let input = if matches!(name, "lua" | "python" | "wasm" | "photos") && !paths.is_empty() {
            if paths.len() != 1 {
                return Err("select one input file");
            }
            file(paths[0], LIMIT)?
        } else {
            input
        };
        let mut arguments = String::new();
        arguments.try_reserve_exact(args.len()).map_err(|_| "no argument memory")?;
        arguments.push_str(args);
        let label = TOOLS.iter().copied().find(|t| *t == name).unwrap_or("signed package");
        let lease = Lease::in_job(label, parent, super::super::identity(), leader)?;
        let pid = lease.id();
        diagnostics::record(format_args!("[app] launch pid={pid} {name}\n"), false);
        let io = Io {
            app_id:match name{"terminal"=>Some(0),"code"=>Some(7),"photos"=>Some(8),_=>None},
            staging: Vec::new(),
            args: arguments,
            input,
            output: VecDeque::new(),
            docs,
            reader: None,
            writer: None,
            tty,
            tty_key: None,
            network: grants.tcp.map(|target| Network {
                target,
                streams: Default::default(),
            }),
            window: grants.window || matches!(name, "code" | "terminal" | "photos"),
            launcher: name == "terminal",
            child: None,
            written: 0,
            output_error: None,
            lease,
        };
        Ok(Self {
            allowed: service.affinity,
            service: Some(service),
            io,
            blocked: false,
            exited: false,
            ticks: 0,
            calls: 0,
            result: None,
        })
    }
    fn waiting_key(&self) -> bool {
        self.blocked
            && self
                .service
                .as_ref()
                .and_then(|s| s.saved.as_ref())
                .is_some_and(|c| c.user.regs.rax == 83)
    }
    fn runnable(&self) -> Result<bool> {
        if self.exited || self.blocked { return Ok(false); }
        if self.calls >= 200_000 { return Err("app syscall budget exhausted"); }
        Ok(true)
    }
    fn complete(&mut self, status: Option<u64>) -> Result<bool> {
        if self.exited {
            return Ok(false);
        }
        let p = self.service.as_deref_mut().expect("retired application root");
        if let Some(result) = status {
            self.io.lease.account(1, p.elapsed, u64::from(p.migrated));
            if result != SLICE {
                return Err("app entry failed");
            }
            if p.saved.as_ref().unwrap().user.regs.vector == 256 { self.calls += 1; }
        }
        let ctx = p.saved.as_ref().unwrap();
        match ctx.user.regs.vector {
            243 => {}
            32 | 242 => {
                self.ticks += 1;
                if self.ticks >= 500 {
                    return Err("app CPU budget exhausted");
                }
            }
            256 if matches!(ctx.user.regs.rax, 97..=99) => {
                let argument = ctx.user.regs.rdi;
                let result = if ctx.user.regs.rax == 98 && argument & !u64::from(self.allowed) != 0 {
                    -22
                } else {
                    p.placement(ctx.user.regs.rax, argument)
                };
                p.saved.as_mut().unwrap().user.regs.rax = result as u64;
            }
            256 if ctx.user.regs.rax == 1 => {
                if let Some(e) = self.io.output_error { return Err(e); }
                if ctx.user.regs.rdi != 0 {
                    return Err("app returned failure");
                }
                self.exited = true;
                self.io.lease.exit();
                if let Some(r) = &self.io.reader {
                    r.lock().reader_closed = true;
                }
                if let Some(w) = &self.io.writer {
                    w.lock().writer_closed = true;
                }
            }
            256 => {
                let result = self.io.call(p, ctx);
                let blocked = matches!(result, WAIT | AGAIN);
                if self.blocked != blocked {
                    self.blocked = blocked;
                    self.io.lease.state(if self.blocked { ProcessState::Waiting } else { ProcessState::Running });
                }
                if result == AGAIN { return Ok(true); }
                if !self.blocked {
                    p.saved.as_mut().unwrap().user.regs.rax = result as u64;
                }
            }
            _ => {
                diagnostics::record(format_args!(
                    "[app] fault pid={} vector={}\n",
                    self.io.lease.id(), ctx.user.regs.vector
                ), false);
                return Err("app fault");
            }
        }
        Ok(!self.blocked)
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.io.window {
            crate::wm::dismiss_app_surface(self.io.lease.id());
        }
    }
}

struct Job {
    processes: Vec<Process>,
    dest: Option<crate::fs::Destination>,
    error: Option<Failure>,
    done: bool,
}
impl Job {
    fn parse(line: &str, parent: u32, background: bool) -> Result<Self> {
        let tty = parent != 0;
        let (pipeline, dest) = line
            .split_once('>')
            .map_or((line, None), |(p, d)| (p, Some(d.trim())));
        if dest.is_some_and(|s| {
            s.is_empty() || s.split_whitespace().count() != 1 || s.contains(['|', '<', '>'])
        }) {
            return Err("invalid output redirection");
        }
        let dest = dest.map(|path| crate::fs::Destination::select(path, false)
            .map(|(target, _)| target).map_err(|_| "save refused")).transpose()?;
        let mut processes: Vec<Process> = Vec::new();
        let mut apps = SystemApps::default();
        let limit = crate::process::limits().stages;
        for stage in pipeline.split('|') {
            if processes.len() >= limit { return Err("pipeline stage limit"); }
            processes.try_reserve(1).map_err(|_| "no memory for pipeline")?;
            let (stage, source) = stage
                .split_once('<')
                .map_or((stage, None), |(s, f)| (s, Some(f.trim())));
            let input = if let Some(src) = source {
                if !processes.is_empty() || src.is_empty() || src.contains('<') {
                    return Err("invalid input redirection");
                }
                file(src, LIMIT)?
            } else {
                Vec::new()
            };
            let (grants, stage) = Grants::parse(stage.trim())?;
            let (name, args) = stage.split_once(char::is_whitespace).unwrap_or((stage, ""));
            if background && (grants.window || matches!(name, "terminal" | "code" | "photos")) {
                return Err("background jobs cannot own a window");
            }
            let mut paths = Vec::new();
            paths.try_reserve_exact(args.split_whitespace().count()).map_err(|_| "no argument memory")?;
            paths.extend(args.split_whitespace());
            if matches!(name, "lua" | "python" | "wasm" | "photos")
                && !paths.is_empty()
                && (source.is_some() || !processes.is_empty())
            {
                return Err("select only one input source");
            }
            if name == "terminal"
                && (tty || pipeline.contains('|') || source.is_some() || dest.is_some())
            {
                return Err("terminal requires a fresh foreground job");
            }
            let mut child = Process::new(
                &mut apps,
                name,
                args,
                &paths,
                input,
                tty && processes.is_empty() && source.is_none(),
                parent,
                processes.first().map(|p| p.io.lease.id()),
                grants,
            )?;
            // There is one modal plane. A second graphical reader could
            // hide the first while it is parked on a keyboard syscall.
            if child.io.window && processes.iter().any(|p| p.io.window) {
                return Err("only one window per pipeline");
            }
            if let Some(prev) = processes.last_mut() {
                let (writer, reader) = Pipe::pair()?;
                prev.io.writer = Some(writer);
                child.io.reader = Some(reader);
            }
            processes.push(child);
        }
        Ok(Self {
            processes,
            dest,
            error: None,
            done: false,
        })
    }
    fn failed(e: &'static str) -> Self {
        Self {
            processes: Vec::new(),
            dest: None,
            error: Some(Failure::new(e)),
            done: true,
        }
    }
    // Keep a single buffer for the last stage. A redirected result stays
    // private to its destination, even when the job fails.
    fn stdout(&mut self) -> Option<&mut VecDeque<u8>> {
        if self.dest.is_some() { return None; }
        let bytes = &mut self.processes.last_mut()?.io.output;
        (!bytes.is_empty()).then_some(bytes)
    }
    fn keyboard_owner(&mut self) -> Option<&mut Io> {
        for process in &mut self.processes {
            if !process.blocked { continue; }
            match process.service.as_ref().unwrap().saved.as_ref().unwrap().user.regs.rax {
                79 => return Some(&mut process.io),
                81 => return process.io.child.as_mut()?.keyboard_owner(),
                _ => {}
            }
        }
        None
    }
    fn turn(&mut self) -> Result<bool> {
        for batch in self.processes.chunks_mut(crate::cpu::LIMIT) {
            let mut actors = [const { None }; crate::cpu::LIMIT];
            for (slot, child) in actors.iter_mut().zip(&mut *batch) {
                if child.runnable()? { *slot = child.service.as_deref_mut(); }
            }
            let (results, _) = Service::batch(actors);
            for (child, result) in batch.iter_mut().zip(results) { child.result = result; }
        }
        self.settle()
    }

    fn settle(&mut self) -> Result<bool> {
        let mut progress = false;
        // All roots are inactive. Pipe callbacks run strictly in stage order.
        for child in &mut self.processes {
            let result = child.result.take();
            if result.is_some() || child.blocked {
                progress |= child.complete(result)?;
            } else if !child.exited {
                // Other runnable stages may be waiting for an eligible CPU.
                progress = true;
            }
        }
        let finished = self.processes.iter().all(|p| p.exited);
        if let Some(dest) = &mut self.dest {
            if finished {
                let output = &mut self.processes.last_mut().unwrap().io.output;
                dest.save(None, output.make_contiguous()).map_err(|_| "save refused")?;
            }
        }
        self.done = finished;
        if !finished && !progress && !self.processes.iter().any(Process::waiting_key)
            && self.keyboard_owner().is_none() {
            return Err("pipe stalled");
        }
        Ok(progress)
    }
    fn fail(&mut self, e: &'static str) {
        self.error = Some(Failure::new(e));
        self.done = true;
    }
}

fn print_output(output: &mut VecDeque<u8>) {
    for chunk in output.make_contiguous().utf8_chunks() {
        diagnostics::puts(chunk.valid());
        if !chunk.invalid().is_empty() { diagnostics::puts("\u{fffd}"); }
    }
}

/// Unique completion for the installed shell's run command.
pub(crate) fn complete(prefix: &str) -> Option<&'static str> {
    let mut matches = TOOLS.iter().copied().filter(|s| s.starts_with(prefix));
    let name = matches.next()?;
    matches.next().is_none().then_some(name)
}
/// Owned solely by the desktop task. Never hold a compositor or input lock
/// across user execution. Only a command entered at the shell owes a prompt.
#[derive(Default)]
pub(crate) struct Foreground {
    job: Option<Job>,
    prompt: bool,
    waiting: bool,
    waiting_group: Option<u32>,
    background: background::Jobs,
}

impl Foreground {
    pub(crate) fn active(&self) -> bool { self.job.is_some() || self.waiting_group.is_some() }

    /// A turn can end at its timer or round limit with work still ready.
    /// Input waits and `wait GROUP` instead depend on a separate wakeup.
    pub(crate) fn runnable(&self) -> bool { self.job.is_some() && !self.waiting }

    pub(crate) fn launch(&mut self, line: &str, prompt: bool) -> Result<()> {
        if self.active() { return Err("foreground busy"); }
        self.job = Some(Job::parse(line, 0, false)?);
        self.prompt = prompt;
        self.waiting = false;
        Ok(())
    }

    /// An Explorer-selected path is data. Never reparse it as a command.
    pub(crate) fn document(&mut self, name: &str, path: &str) -> Result<()> {
        if self.active() { return Err("foreground busy"); }
        let mut processes = Vec::new();
        processes.try_reserve_exact(1).map_err(|_| "no memory for application")?;
        processes.push(Process::new(
            &mut SystemApps::default(), name, path, &[path], Vec::new(), false, 0, None, Grants::default(),
        )?);
        self.job = Some(Job {
            processes, dest: None, error: None, done: false,
        });
        self.prompt = false;
        self.waiting = false;
        Ok(())
    }

    /// Execute at most 64 rounds and stop at the next timer boundary. A
    /// sleeping job needs no broker or application work until input arrives.
    pub(crate) fn tick(&mut self, lock_session: impl FnOnce()) {
        if let Some(group) = self.waiting_group {
            self.tick_wait(group, lock_session);
            return;
        }
        let Some(job) = self.job.as_mut() else { return };
        let start = crate::timer::ticks();
        let mut lock = false;
        for _ in 0..64 {
            let owner = job.keyboard_owner();
            if let Some(e) = keyboard::foreground_event(owner.is_some()) {
                if e.super_key && matches!(e.key, Key::Char(b'l' | b'L')) {
                    lock = true;
                    break;
                }
                if e.ctrl && e.alt && e.key == Key::Escape {
                    job.fail("foreground cancelled");
                    keyboard::flush();
                    break;
                }
                owner.unwrap().tty_key = Some(key(e));
                self.waiting = false;
            } else if self.waiting { return; }
            match job.turn() {
                Ok(_) if job.done => break,
                Ok(progress) => self.waiting = !progress,
                Err(e) => { job.fail(e); break; }
            }
            if crate::timer::ticks() != start { return; }
        }
        if !lock && !job.done { return; }
        if !lock {
            if let Some(output) = job.stdout() { print_output(output); }
            if let Some(e) = &job.error { diagnostics::println(e.message); }
        }
        // Drop documents, descendants, endpoints and surfaces before a
        // different session could obtain control of the desktop.
        self.job = None;
        if lock { self.end_jobs(); lock_session(); }
        if self.prompt { diagnostics::puts("voryael> "); }
    }
}
