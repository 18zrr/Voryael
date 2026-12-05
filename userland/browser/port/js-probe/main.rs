//! Evaluate a launch-granted UTF-8 script with Servo's interpreter and JS realm.
#![no_main]

mod syscall;
use mozjs::jsapi::OnNewGlobalHookOption;
use mozjs::jsval::UndefinedValue;
use mozjs::rooted;
use mozjs::rust::{evaluate_script, wrappers2::JS_NewGlobalObject, CompileOptionsWrapper,
                  JSEngine, RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS};

extern "C" {
    fn __libc_init_array();
    fn exit(status: i32) -> !;
}

fn script() -> Result<String, &'static str> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = unsafe { syscall::call(7, chunk.as_mut_ptr() as usize, chunk.len(), bytes.len()) };
        let data = usize::try_from(n).ok().and_then(|n| chunk.get(..n)).ok_or("script read failed")?;
        if data.is_empty() { break; }
        if bytes.len() + data.len() > 64 * 1024 { return Err("script exceeds 64 KiB"); }
        bytes.extend_from_slice(data);
    }
    String::from_utf8(bytes).map_err(|_| "script is not UTF-8")
}

fn evaluate(source: &str) -> Result<i32, &'static str> {
    let engine = JSEngine::init().map_err(|_| "SpiderMonkey initialization failed")?;
    let mut runtime = Runtime::new(engine.handle());
    let cx = runtime.cx();
    let options = RealmOptions::default();
    rooted!(&in(cx) let global = unsafe {
        JS_NewGlobalObject(cx, &SIMPLE_GLOBAL_CLASS, std::ptr::null_mut(),
                           OnNewGlobalHookOption::FireOnNewGlobalHook, &*options)
    });
    if global.get().is_null() { return Err("global creation failed"); }
    rooted!(&in(cx) let mut value = UndefinedValue());
    let options = CompileOptionsWrapper::new(cx, c"document.js".to_owned(), 1);
    evaluate_script(cx, global.handle(), source, value.handle_mut(), options)
        .map_err(|_| "JavaScript exception")?;
    if !value.get().is_int32() { return Err("expected an integer result"); }
    Ok(value.get().to_int32())
}

#[no_mangle]
extern "C" fn _start() -> ! {
    unsafe { __libc_init_array() };
    let (report, status) = match script().and_then(|s| evaluate(&s)) {
        Ok(n) => (format!("SpiderMonkey result: {n}\n"), 0),
        Err(message) => (format!("{message}\n"), 1),
    };
    unsafe {
        syscall::call(2, report.as_ptr() as usize, report.len(), 0);
        exit(status)
    }
}
