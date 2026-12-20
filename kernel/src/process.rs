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

/// Application state at the last broker handoff.
#[derive(Debug, Clone, Copy)]
pub enum ProcessState {
    Running,
    Waiting,
    Terminated,
}

/// Snapshot only. Execution registers and address spaces live with their
/// owners, never behind the registry lock.
#[derive(Debug, Clone, Copy)]
pub struct Process {
    pub id: u32,
    pub name: &'static str,
    pub state: ProcessState,
    pub parent: u32,
    pub uid: u16,
    pub stack_pointer: usize,
    pub program_counter: usize,
}

impl Process {
    /// Create a new process
    pub fn new(id: u32, name: &'static str) -> Self {
        Process {
            id,
            name,
            state: ProcessState::Running,
            parent: 0,
            uid: 0,
            stack_pointer: 0,
            program_counter: 0,
        }
    }
}

/// Bounded process inventory. PID zero is reserved; a stale identifier must
/// not become valid again after the slot is recycled.
pub struct ProcessManager {
    processes: [Option<Process>; 32], // Max 32 processes
    next_id: u32,
}

impl ProcessManager {
    /// Create a new process manager  
    pub const fn new() -> Self {
        ProcessManager {
            processes: [None; 32],
            next_id: 1,
        }
    }

    /// Create a new process
    pub fn create_process(&mut self, name: &'static str) -> u32 {
        self.register(name, 0, 0).unwrap_or(0)
    }

    fn register(&mut self, name: &'static str, parent: u32, uid: u16) -> Option<u32> {
        if parent != 0 && self.get_process(parent)?.uid != uid { return None; }
        let slot = self.processes.iter_mut().find(|p| p.is_none())?;
        let id = self.next_id;
        if id > i32::MAX as u32 { return None; }
        self.next_id += 1;
        *slot = Some(Process { parent, uid, ..Process::new(id, name) });
        Some(id)
    }

    /// Get a process by ID  
    pub fn get_process(&self, id: u32) -> Option<&Process> {
        for process in &self.processes {
            if let Some(p) = process {
                if p.id == id {
                    return Some(p);
                }
            }
        }
        None
    }

    /// Terminate a process by ID
    pub fn terminate_process(&mut self, id: u32) -> bool {
        for i in 0..32 {
            if let Some(p) = &self.processes[i] {
                if p.id == id {
                    self.processes[i] = None;
                    return true;
                }
            }
        }
        false
    }
}

static PROCESS_MANAGER: crate::sync::SpinLock<ProcessManager> =
    crate::sync::SpinLock::new(ProcessManager::new());

/// Initialize the process management system 
pub fn init_process_manager() {
    crate::diagnostics::println("Process manager initialized");
}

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
        let owner = u16::try_from(uid).ok().filter(|v| *v != 0).ok_or("no user session")?;
        PROCESS_MANAGER.lock().register(name, parent, owner).map(Self).ok_or("cannot register process")
    }
    pub(crate) fn id(&self) -> u32 { self.0 }
    pub(crate) fn state(&self, state: ProcessState) {
        let mut table = PROCESS_MANAGER.lock();
        let p = table.processes.iter_mut().flatten().find(|p| p.id == self.0).unwrap();
        p.state = state;
    }
}

#[cfg(feature = "native-run")]
impl Drop for Lease {
    fn drop(&mut self) {
        assert!(PROCESS_MANAGER.lock().terminate_process(self.0));
    }
}

pub(crate) fn report() {
    let rows = PROCESS_MANAGER.lock().processes;
    crate::diagnostics::println(&alloc::format!("[process] active={}", rows.iter().flatten().count()));
    for p in rows.iter().flatten() {
        crate::diagnostics::println(&alloc::format!(
            "[process] pid={} parent={} uid={} {:?} {}", p.id, p.parent, p.uid, p.state, p.name));
    }
}
