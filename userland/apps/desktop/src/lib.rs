//! Single-threaded CPL3 programs; only code referenced by an entry is linked.
#![no_std]
extern crate alloc;
use alloc::{format, vec::Vec};
use core::{
    alloc::{GlobalAlloc, Layout},
    cell::UnsafeCell,
    ptr::NonNull,
};
use linked_list_allocator::Heap;
use voryael_sdk as sdk;
mod editor;
mod photo;
mod screen;
mod terminal;

struct Allocator(UnsafeCell<Heap>);
// This ABI profile cannot create threads or receive asynchronous callbacks.
unsafe impl Sync for Allocator {}
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        const SIZE: usize = 1024 * 1024;
        static mut ARENA: [u8; SIZE] = [0; SIZE];
        let heap = &mut *self.0.get();
        if heap.size() == 0 {
            heap.init(core::ptr::addr_of_mut!(ARENA).cast(), SIZE)
        }
        heap.allocate_first_fit(l)
            .map_or(core::ptr::null_mut(), NonNull::as_ptr)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        (*self.0.get()).deallocate(NonNull::new_unchecked(p), l)
    }
}
#[global_allocator]
static ALLOC: Allocator = Allocator(UnsafeCell::new(Heap::empty()));
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sdk::write(b"app resource or runtime error\n");
    sdk::exit(1)
}

fn input(doc: Option<usize>, limit: usize) -> Result<Vec<u8>, ()> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = sdk::read(doc, bytes.len(), &mut chunk).map_err(|_| ())?;
        if n == 0 {
            return Ok(bytes);
        }
        if n > chunk.len() || n > limit - bytes.len() {
            return Err(());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
}
#[no_mangle]
pub extern "C" fn wasm_main() -> i32 {
    use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};
    let Ok(bytes) = input(None, 32768) else {
        return 1;
    };
    let mut config = Config::default();
    config.consume_fuel(true);
    config
        .set_max_recursion_depth(64)
        .set_min_stack_height(1024)
        .set_max_stack_height(16384);
    let engine = Engine::new(&config);
    let result = (|| {
        let module = Module::new(&engine, &bytes)?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(65536)
            .table_elements(128)
            .memories(1)
            .tables(1)
            .instances(1)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|s| s);
        store.set_fuel(50000)?;
        // Imports use only stdout or a launcher-selected document.
        let mut linker = Linker::new(&engine);
        linker.func_wrap("voryael", "print_i32", |n: i32| -> i32 {
            if sdk::write(format!("{n}\n").as_bytes()) {
                0
            } else {
                -1
            }
        })?;
        linker.func_wrap("voryael", "doc_byte", |doc: i32, offset: i32| -> i32 {
            let mut byte = [0];
            match sdk::read(Some(doc as usize), offset as usize, &mut byte) {
                Ok(1) => i32::from(byte[0]),
                Ok(_) => -1,
                Err(e) => e as i32,
            }
        })?;
        let instance = linker.instantiate_and_start(&mut store, &module)?;
        instance
            .get_typed_func::<(), i32>(&store, "main")?
            .call(&mut store, ())
    })();
    match result {
        Ok(n) => {
            sdk::write(format!("{n}\n").as_bytes());
            0
        }
        Err(e) => {
            sdk::write(format!("wasm: {e}\n").as_bytes());
            1
        }
    }
}
