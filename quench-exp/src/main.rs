//! `quench-exp script.lua [args...]`: runs a Lua program as `lua5.4 script.lua args...` does,
//! with `arg[0]` the script and `arg[1..]` its arguments. A Lua error prints to stderr and
//! exits with status 1.
//!
//! This binary is also the bootstrap of `qx build`: run as `quench-exp --image OUT SOURCE...` it
//! builds the startup heap with the Lua compiler of the QuenchCode `SOURCE`s and writes it to OUT
//! as `.qdata`; an executable that carries such an image starts from it (`image::adopt`).
//!
//! The C `main` is the entry: Rust's runtime start (argument capture, the standard descriptors'
//! check) is skipped; the one effect of it a run relies on, SIGPIPE ignored, is kept.

#![no_main]

use std::ffi::{CStr, c_char, c_int};
use std::os::unix::ffi::OsStrExt;

use ql::Vm;
use ql::image::{self, alloc::ImageAlloc};
use ql::lua::load::{install, run_script, startup};

#[global_allocator]
static ALLOC: ImageAlloc = ImageAlloc::new();

/// lua.c's exit status for a script that raised an error or could not be loaded.
const FAILURE: c_int = 1;
const SUCCESS: c_int = 0;
/// The first argument that asks for an image instead of a run.
const IMAGE_FLAG: &str = "--image";
const SIGPIPE: c_int = 13;
const SIG_IGN: usize = 1;

unsafe extern "C" {
    fn signal(sig: c_int, handler: usize) -> usize;
}

/// The VM to run on: the image's, or one started here.
fn started(image: Option<&'static mut Vm>) -> Result<&'static mut Vm, String> {
    if let Some(vm) = image {
        return Ok(vm);
    }
    // Never dropped: the process exit frees the heap at once; dropping it object by object costs
    // as much as compiling the program (json.lua: 3.8M Ir).
    let vm = Box::leak(Box::new(Vm::new()));
    install(vm)?;
    Ok(vm)
}

fn run(image: Option<&'static mut Vm>, args: &[&[u8]]) -> Result<(), String> {
    let vm = started(image)?;
    let r = run_script(vm, args);
    vm.flush();
    #[cfg(feature = "prof")]
    ql::vm::prof::report();
    r
}

/// `--image OUT SOURCE...`: the image of the startup with the Lua compiler of `SOURCE`s, to OUT.
fn build_image(args: &[&[u8]]) -> Result<(), String> {
    let path = |a: &&[u8]| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(a));
    let (out, sources) = args.split_first().ok_or("usage: quench-exp --image OUT SOURCE...")?;
    let read = |p: &&[u8]| std::fs::read_to_string(path(p)).map_err(|e| format!("{}: {e}", path(p).display()));
    let text = sources.iter().map(read).collect::<Result<String, String>>()?;
    let qdata = image::snapshot::build(&ALLOC, || startup(&text))?;
    std::fs::write(path(out), qdata).map_err(|e| format!("{}: {e}", path(out).display()))
}

#[cold]
#[inline(never)]
fn fail(e: &str) -> c_int {
    eprintln!("quench-exp: {e}");
    FAILURE
}

#[unsafe(no_mangle)]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    // First, so that every allocation comes from the image's arena when there is one.
    let image = image::adopt(&ALLOC);
    // SAFETY: the C runtime passes `argc` NUL-terminated strings.
    let arg = |i: usize| unsafe { CStr::from_ptr(*argv.add(i)) }.to_bytes();
    let args: Vec<&[u8]> = (1..argc as usize).map(arg).collect();
    // SAFETY: setting a signal's disposition.
    unsafe { signal(SIGPIPE, SIG_IGN) };
    let r = match args.split_first() {
        Some((flag, rest)) if *flag == IMAGE_FLAG.as_bytes() => build_image(rest),
        _ => run(image, &args),
    };
    r.map_or_else(|e| fail(&e), |()| SUCCESS)
}
