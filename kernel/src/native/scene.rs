//! One private static PIE per installed desktop session. A layout request
//! has exactly two operations: read the snapshot and return the plan.
use super::{foreground::ARCHIVE, Lease, Service, SLICE};
use crate::{allocator, diagnostics, process::ProcessState};
use alloc::boxed::Box;
use voryael_ui::scene::{Plan, Request, BYTES};

pub(crate) struct Worker {
    service: Service,
    owner: Lease,
    sequence: u32,
    cache: Option<(Request, Plan)>,
}

impl Worker {
    fn start() -> Result<Box<Self>, &'static str> {
        let member = super::super::archive::named(ARCHIVE, "scene").ok_or("missing layout ELF")?;
        allocator::try_box_with("no layout memory", || {
            let service = Service::from_bytes(member.bytes)?;
            let owner = Lease::new("Voryael UI", 0, super::super::identity())?;
            Ok(Self { service, owner, sequence: 0, cache: None })
        })
    }

    fn exchange(&mut self, request: Request) -> Result<(), &'static str> {
        let sequence = self.sequence.checked_add(1).ok_or("layout sequence exhausted")?;
        let mut bytes = request.encode(sequence);
        let mut sent = false;
        self.owner.state(ProcessState::Running);
        // Even a spinning client can hold the desktop for only a bounded
        // number of PIT edges. No compositor lock survives entry to CPL3.
        for _ in 0..5 {
            let status = self.service.slice();
            self.owner.account(1, self.service.elapsed, u64::from(self.service.migrated));
            if status != SLICE { return Err("layout process fault"); }
            let f = &mut self.service.saved.as_mut().unwrap().user.regs;
            match f.vector {
                32 | 242 | 243 => continue,
                256 if f.rsi == BYTES as u64 && f.rax == if sent { 2 } else { 7 } => {}
                _ => return Err("layout protocol violation"),
            }
            if !sent && f.rdx != 0 { return Err("invalid snapshot offset"); }
            self.service.pages.transfer(f.rdi as usize, &mut bytes, !sent)
                .map_err(|_| "invalid layout buffer")?;
            f.rax = BYTES as u64;
            if sent {
                let plan = request.accept(sequence, &mut bytes).ok_or("invalid layout reply")?;
                self.sequence = sequence;
                self.cache = Some((request, plan));
                self.owner.state(ProcessState::Waiting);
                if sequence == 1 {
                    diagnostics::record(format_args!("[scene] CPL3 layout pid={} ready\n", self.owner.id()), false);
                }
                return Ok(());
            }
            sent = true;
        }
        Err("layout deadline")
    }
}

#[derive(Default)]
pub(crate) enum Client {
    #[default]
    New,
    Active(Box<Worker>),
    Offline,
}

impl Client {
    pub(crate) fn plan(&self) -> Option<&(Request, Plan)> {
        match self { Self::Active(worker) => worker.cache.as_ref(), _ => None }
    }

    pub(crate) fn update(self, request: Request) -> Self {
        let worker = match self {
            Self::Active(worker) => Ok(worker),
            Self::New => Worker::start(),
            Self::Offline => return Self::Offline,
        };
        match worker.and_then(|mut w| { w.exchange(request)?; Ok(w) }) {
            Ok(w) => Self::Active(w),
            Err(reason) => {
                diagnostics::record(format_args!("[scene] local layout: {reason}\n"), false);
                Self::Offline
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        diagnostics::record(format_args!("[scene] retired pid={} replies={}\n",
            self.owner.id(), self.sequence), false);
    }
}
