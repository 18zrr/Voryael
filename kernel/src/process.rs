//! Process and thread management for Voryael kernel

/// Opt-in boot-module loader check. Stage each loadable page into ordinary
/// data memory. Never install a mapping or jump to module-supplied code.
pub fn check_boot_images() {
    use crate::diagnostics as log;
    use voryael_elf::{Image, PAGE};

    for index in 0..2 {
        let Some(file) = crate::limine::module_bytes(index) else {
            log::serial_puts("[elfcheck] missing module\n");
            return;
        };
        let image = match Image::parse(file) {
            Ok(image) => image,
            Err(reason) => {
                log::serial_puts("[elfcheck] rejected: ");
                log::serial_puts(reason);
                log::serial_puts("\n");
                return;
            }
        };
        // Bound work even for files declaring huge zero-filled segments.
        let bytes: u64 = image.segments().map(|s| s.range().end - s.range().start).sum();
        if bytes > 512 << 20 {
            log::serial_puts("[elfcheck] image exceeds 512 MiB probe budget\n");
            return;
        }
        let mut page = [0u8; PAGE];
        let mut sum = 0u64;
        for seg in image.segments() {
            for addr in seg.range().step_by(PAGE) {
                seg.load_page(addr, &mut page).unwrap();
                sum += page.iter().map(|&b| b as u64).sum::<u64>();
            }
        }
        log::serial_puts("[elfcheck] module=");
        log::serial_put_dec(index as u64);
        log::serial_puts(" pages=");
        log::serial_put_dec(bytes / PAGE as u64);
        log::serial_puts(" byte_sum=");
        log::serial_put_dec(sum);
        log::serial_puts(" interpreter=");
        log::serial_puts(image.interpreter.unwrap_or("(none)"));
        log::serial_puts("\n");
    }
    log::serial_puts("[elfcheck] complete (images not executed)\n");
}

#[path = "process_table.rs"]
mod table;
pub use table::{Limits, Process, ProcessManager, ProcessState};
#[cfg(feature = "native-run")]
pub(crate) use table::vacant;

static PROCESS_MANAGER: crate::sync::SpinLock<ProcessManager> =
    crate::sync::SpinLock::new(ProcessManager::new());

/// Initialize the process management system 
pub fn init_process_manager() {
    if let Some(limits) = Limits::parse(crate::limine::cmdline()) {
        PROCESS_MANAGER.lock().limits = limits;
    } else {
        crate::diagnostics::println("[process] invalid limits, using defaults");
    }
    crate::diagnostics::println("Process manager initialized");
}

pub(crate) fn limits() -> Limits { PROCESS_MANAGER.lock().limits }

/// Create a new process
pub fn create_new_process(name: &'static str) -> u32 {
    PROCESS_MANAGER.lock().create_process(name)
}

/// One lease per independent native address space. The launcher owns the
/// lease through waits, cancellation, partial pipeline construction and exit.
#[cfg(feature = "native-run")]
pub(crate) struct Lease(u32);

#[cfg(feature = "native-run")]
impl Lease {
    pub(crate) fn new(name: &'static str, parent: u32, uid: i64) -> Result<Self, &'static str> {
        Self::in_job(name, parent, uid, None)
    }
    pub(crate) fn in_job(name: &'static str, parent: u32, uid: i64,
                         leader: Option<u32>) -> Result<Self, &'static str> {
        let owner = u16::try_from(uid).ok().filter(|v| *v != 0).ok_or("no user session")?;
        PROCESS_MANAGER.lock().register(name, parent, owner, leader).map(Self).ok_or("cannot register process")
    }
    pub(crate) fn id(&self) -> u32 { self.0 }
    pub(crate) fn fork(&self) -> Result<Self, i64> {
        PROCESS_MANAGER.lock().fork(self.0).map(Self).ok_or(-11)
    }
    pub(crate) fn exit(&self) { PROCESS_MANAGER.lock().exit(self.0); }
    pub(crate) fn info(&self) -> Process {
        *PROCESS_MANAGER.lock().get_process(self.0).expect("live process")
    }
    pub(crate) fn state(&self, state: ProcessState) {
        PROCESS_MANAGER.lock().get_mut(self.0).expect("live process").state = state;
    }
    pub(crate) fn account(&self, threads: usize, runtime_tsc: u64, migrations: u64) {
        let mut table = PROCESS_MANAGER.lock();
        let p = table.get_mut(self.0).expect("live process");
        p.threads = threads;
        p.runtime_tsc = p.runtime_tsc.saturating_add(runtime_tsc);
        p.migrations = p.migrations.saturating_add(migrations);
    }
}

#[cfg(feature = "native-run")]
impl Drop for Lease {
    fn drop(&mut self) {
        assert!(PROCESS_MANAGER.lock().terminate_process(self.0));
    }
}

pub(crate) fn report() {
    // The BSP brokers lifecycle changes. Copy one row at a time and
    // release the registry lock before entering the console.
    let count = PROCESS_MANAGER.lock().processes.len();
    crate::diagnostics::record(format_args!("[process] active={count}\n"), true);
    for i in 0..count {
        let Some(p) = PROCESS_MANAGER.lock().processes.get(i).copied() else { break };
        crate::diagnostics::record(format_args!(
            "[process] pid={} parent={} uid={} {:?} {} group={} session={} threads={} runtime_tsc={} migrations={}\n",
            p.id, p.parent, p.uid, p.state, p.name, p.group, p.session, p.threads, p.runtime_tsc, p.migrations), true);
    }
}
