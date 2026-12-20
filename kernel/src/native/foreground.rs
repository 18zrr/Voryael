//! Foreground CPL3 jobs. Each child has private pages; the BSP broker alone
//! owns the byte pipes, terminal endpoints and explicit document selections.
use super::{Context, Service, PAGE, SLICE};
use crate::{
    diagnostics,
    keyboard::{self, Key},
};
use alloc::{boxed::Box, collections::VecDeque, format, rc::Rc, string::String, vec, vec::Vec};
use core::cell::RefCell;
use crate::process::{Lease, ProcessState};

const LIMIT: usize = 256 * 1024;
const CHUNK: usize = 4096;
const WAIT: i64 = i64::MIN; // broker-only; never returned to a program
const CANCEL: i64 = i64::MIN + 1;
// Persistent receipt bit positions: append new packages at the end.
pub(crate) const TOOLS: &[&str] = &[
    "terminal", "echo", "upper", "code", "photos", "lua", "python", "wasm", "sample",
];
const ARCHIVE: &[u8] = include!(concat!(env!("OUT_DIR"), "/installed-apps.rs"));
type Result<T> = core::result::Result<T, &'static str>;

fn file(path: &str, max: usize) -> Result<Vec<u8>> {
    crate::fs::at(path, false, |fs, name| {
        let f = fs.open(name)?;
        if f.is_directory || f.size > max as u64 {
            return Err(voryael_fs::FsError::InvalidPath);
        }
        fs.read(&f)
    })
    .map_err(|_| "file unavailable or too large")
}
fn executable(name: &str) -> Result<Service> {
    if let Some(i) = TOOLS.iter().position(|&s| s == name) {
        if !crate::updater::system_enabled(i)? {
            return Err("system package is removed");
        }
        let member =
            super::super::archive::find(ARCHIVE, &format!("/{name}")).ok_or("app not bundled")?;
        return Service::from_bytes(member.bytes);
    }
    if !name.starts_with("/packages/") {
        return Err("unknown foreground application");
    }
    let bytes = crate::fs::at(name, false, |fs, path| {
        if fs.name() != "signed-packages" {
            return Err(voryael_fs::FsError::PermissionDenied);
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
fn key() -> i64 {
    loop {
        crate::usb::poll();
        keyboard::poll();
        if let Some(e) = keyboard::take_event() {
            if !e.pressed {
                continue;
            }
            if e.ctrl && e.alt && e.key == Key::Escape {
                return CANCEL;
            }
            if e.super_key && e.key == Key::Char(b'l') {
                crate::wm::show_app_surface(&[],None);
                crate::setup::lock();
                return 27;
            }
            return match e.key {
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
            };
        }
        crate::task::yield_now();
    }
}

#[derive(Default)]
struct Pipe {
    queue: VecDeque<u8>,
    offset: usize,
    reader_closed: bool,
    writer_closed: bool,
}
type Endpoint = Rc<RefCell<Pipe>>;
struct Document {
    path: String,
    bytes: Vec<u8>,
    writable: bool,
    missing: bool,
}
impl Document {
    fn select(path: &str, writable: bool) -> Result<Self> {
        let selected = crate::fs::select_document(path, writable)
            .map_err(|_| "document unavailable or too large")?;
        Ok(Self {
            path: path.into(),
            missing: selected.is_none(),
            bytes: selected.unwrap_or_default(),
            writable,
        })
    }
    fn replace(&mut self, bytes: Vec<u8>) -> i64 {
        use crate::fs::{save_document, Previous};
        let previous = if self.missing {
            Previous::Missing
        } else {
            Previous::Snapshot(&self.bytes)
        };
        if save_document(&self.path, &bytes, previous).is_err() {
            return -13;
        }
        self.bytes = bytes;
        self.missing = false;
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
    overflow: bool,
    lease: Lease,
    parent: u32,
}
impl Io {
    fn write(&mut self, p: &Service, addr: usize, n: usize) -> i64 {
        if n > CHUNK {
            return -22;
        }
        if n > LIMIT - self.written {
            self.overflow = true;
            return -28;
        }
        if let Some(endpoint) = &self.writer {
            let pipe = endpoint.borrow();
            if pipe.reader_closed {
                return -32;
            }
            if n > CHUNK - pipe.queue.len() {
                return WAIT;
            }
        }
        let mut bytes = [0; CHUNK];
        if let Err(e) = transfer(p, addr, &mut bytes[..n], false) {
            return e;
        }
        if let Some(endpoint) = &self.writer {
            endpoint.borrow_mut().queue.extend(&bytes[..n]);
        } else {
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
        let mut pipe = endpoint.borrow_mut();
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
        self.child = Some(Box::new(Job::parse(line, self.lease.id()).unwrap_or_else(Job::failed)));
        0
    }
    fn pump_command(&mut self, p: &Service, addr: usize, n: usize) -> i64 {
        let Some(job) = self.child.as_mut() else {
            return -9;
        };
        if n == 0 || n > CHUNK {
            return -22;
        }
        loop {
            let output = job.output();
            if !output.is_empty() {
                let result = read_bytes(p, addr, n, 0, output.make_contiguous());
                if result > 0 {
                    output.drain(..result as usize);
                }
                return result;
            }
            if job.done {
                self.child = None;
                return 0;
            }
            match job.turn() {
                Ok(true) => {}
                Ok(false) => return -11, // foreground process is waiting for its terminal
                Err(e) => job.fail(e),
            }
        }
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
            86 => self.parent as i64,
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
            78 if self.docs.get(a).is_some_and(|doc| doc.writable) && c <= 64 * 1024 => {
                let mut bytes = vec![0; c];
                if let Err(e) = transfer(p, b, &mut bytes, false) {
                    return e;
                }
                self.docs[a].replace(bytes)
            }
            64 if self.window => 320 | (200 << 16) | (1i64 << 32),
            65 if self.window && (b, c) == (320, 200) => {
                let mut rgba = vec![0; 320 * 200 * 4];
                if let Err(e) = transfer(p, a, &mut rgba, false) {
                    return e;
                }
                crate::wm::show_app_surface(&rgba,self.app_id);
                0
            }
            79 if self.window => key(),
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
    service: Service,
    io: Io,
    blocked: bool,
    exited: bool,
    ticks: u32,
    calls: u32,
}
impl Process {
    fn new(
        name: &str,
        args: &str,
        paths: &[&str],
        input: Vec<u8>,
        tty: bool,
        parent: u32,
        grants: Grants,
    ) -> Result<Self> {
        let service = executable(name)?;
        if name == "terminal" && tty {
            return Err("terminal already open");
        }
        let mut docs = grants.docs;
        if name == "code" {
            if !(1..=4).contains(&(paths.len() + docs.len())) {
                return Err("Code needs one to four existing documents");
            }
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
        let label = TOOLS.iter().copied().find(|t| *t == name).unwrap_or("signed package");
        let lease = Lease::new(label, parent, super::super::identity())?;
        let pid = lease.id();
        diagnostics::serial_puts(&format!("[app] launch pid={pid} {name}\n"));
        let io = Io {
            app_id:match name{"terminal"=>Some(0),"code"=>Some(7),"photos"=>Some(8),_=>None},
            args: args.into(),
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
            overflow: false,
            lease,
            parent,
        };
        Ok(Self {
            service,
            io,
            blocked: false,
            exited: false,
            ticks: 0,
            calls: 0,
        })
    }
    fn waiting_key(&self) -> bool {
        self.blocked
            && self
                .service
                .saved
                .as_ref()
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
        let p = &mut self.service;
        if let Some(result) = status {
            if result != SLICE {
                return Err("app entry failed");
            }
            self.calls += 1;
        }
        let ctx = p.saved.as_ref().unwrap();
        match ctx.user.regs.vector {
            32 | 242 => {
                self.ticks += 1;
                if self.ticks >= 500 {
                    return Err("app CPU budget exhausted");
                }
            }
            256 if matches!(ctx.user.regs.rax, 97..=99) => {
                let result = p.placement(ctx.user.regs.rax, ctx.user.regs.rdi);
                p.saved.as_mut().unwrap().user.regs.rax = result as u64;
            }
            256 if ctx.user.regs.rax == 1 => {
                if self.io.overflow {
                    return Err("app output budget exhausted");
                }
                if ctx.user.regs.rdi != 0 {
                    return Err("app returned failure");
                }
                self.exited = true;
                self.io.lease.state(ProcessState::Terminated);
                if let Some(r) = &self.io.reader {
                    r.borrow_mut().reader_closed = true;
                }
                if let Some(w) = &self.io.writer {
                    w.borrow_mut().writer_closed = true;
                }
            }
            256 => {
                let result = self.io.call(p, ctx);
                if result == CANCEL {
                    return Err("foreground cancelled");
                }
                if self.blocked != (result == WAIT) {
                    self.blocked = result == WAIT;
                    self.io.lease.state(if self.blocked { ProcessState::Waiting } else { ProcessState::Running });
                }
                if !self.blocked {
                    p.saved.as_mut().unwrap().user.regs.rax = result as u64;
                }
            }
            _ => {
                diagnostics::serial_puts(&format!(
                    "[app] fault pid={} vector={} rip={:#x}\n",
                    self.io.lease.id(), ctx.user.regs.vector, ctx.user.regs.rip
                ));
                return Err("app fault");
            }
        }
        Ok(!self.blocked)
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.io.window {
            crate::wm::show_app_surface(&[],None);
        }
    }
}

struct Job {
    processes: Vec<Process>,
    dest: Option<String>,
    result: VecDeque<u8>,
    done: bool,
}
impl Job {
    fn parse(line: &str, parent: u32) -> Result<Self> {
        let tty = parent != 0;
        let (pipeline, dest) = line
            .split_once('>')
            .map_or((line, None), |(p, d)| (p, Some(d.trim())));
        if dest.is_some_and(|s| {
            s.is_empty() || s.split_whitespace().count() != 1 || s.contains(['|', '<', '>'])
        }) {
            return Err("invalid output redirection");
        }
        let mut processes: Vec<Process> = Vec::new();
        for stage in pipeline.split('|') {
            if processes.len() >= 4 {
                return Err("maximum four processes");
            }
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
            let paths: Vec<_> = args.split_whitespace().collect();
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
                name,
                args,
                &paths,
                input,
                tty && processes.is_empty() && source.is_none(),
                parent,
                grants,
            )?;
            if let Some(prev) = processes.last_mut() {
                let pipe = Rc::new(RefCell::new(Pipe::default()));
                prev.io.writer = Some(pipe.clone());
                child.io.reader = Some(pipe);
            }
            processes.push(child);
        }
        Ok(Self {
            processes,
            dest: dest.map(String::from),
            result: VecDeque::new(),
            done: false,
        })
    }
    fn failed(e: &str) -> Self {
        Self {
            processes: Vec::new(),
            dest: None,
            result: format!("{e}\n").bytes().collect(),
            done: true,
        }
    }
    fn output(&mut self) -> &mut VecDeque<u8> {
        &mut self.result
    }
    fn turn(&mut self) -> Result<bool> {
        let mut progress = false;
        let mut actors = [const { None }; 4];
        assert!(self.processes.len() <= actors.len());
        for (slot, child) in actors.iter_mut().zip(&mut self.processes) {
            if child.runnable()? { *slot = Some(&mut child.service); }
        }
        let (results, _) = Service::batch(actors);
        // All roots are inactive. Pipe callbacks run strictly in stage order.
        for (child, result) in self.processes.iter_mut().zip(results) {
            progress |= child.complete(result)?;
        }
        let finished = self.processes.iter().all(|p| p.exited);
        let output = &mut self.processes.last_mut().unwrap().io.output;
        if let Some(path) = &self.dest {
            if finished {
                crate::fs::save_document(path, output.make_contiguous(), crate::fs::Previous::Any)
                    .map_err(|_| "save refused")?;
            }
        } else {
            self.result.append(output);
        }
        self.done = finished;
        if !progress && !self.processes.iter().any(Process::waiting_key) {
            return Err("pipe stalled");
        }
        Ok(progress)
    }
    fn fail(&mut self, e: &str) {
        if let Some(last) = self.processes.last_mut() {
            self.result.append(&mut last.io.output);
        }
        self.result.extend(format!("{e}\n").bytes());
        self.done = true;
    }
    fn finish(mut self) -> Result<()> {
        while !self.done {
            if let Err(e) = self.turn() {
                if let Some(last) = self.processes.last_mut() {
                    self.result.append(&mut last.io.output);
                }
                diagnostics::puts(&String::from_utf8_lossy(self.result.make_contiguous()));
                return Err(e);
            }
        }
        diagnostics::puts(&String::from_utf8_lossy(self.result.make_contiguous()));
        Ok(())
    }
}

/// Unique completion for the installed shell's run command.
pub(crate) fn complete(prefix: &str) -> Option<&'static str> {
    let mut matches = TOOLS.iter().copied().filter(|s| s.starts_with(prefix));
    let name = matches.next()?;
    matches.next().is_none().then_some(name)
}
/// Open an Explorer-selected path as data (never reparse it as a command).
pub(crate) fn open_document(name: &str, path: &str) -> Result<()> {
    let process = Process::new(name, path, &[path], Vec::new(), false, 0, Grants::default())?;
    Job {
        processes: vec![process],
        dest: None,
        result: VecDeque::new(),
        done: false,
    }
    .finish()
}
/// Execute a user-entered foreground pipeline from the installed shell.
pub(crate) fn run(line: &str) -> Result<()> {
    Job::parse(line, 0)?.finish()
}
