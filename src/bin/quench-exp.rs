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
const SIGPIPE: c_int = 13;
const SIG_IGN: usize = 1;
/// The flag that turns runtime machine code generation off (`jit_flag`).
const NO_JIT: &str = "--no-jit";

unsafe extern "C" {
    fn signal(sig: c_int, handler: usize) -> usize;
}

/// An install mode: compiles the given sources into the binary's image.
type Mode = fn(&[Vec<u8>]) -> Result<String, String>;

/// The VM to run on: the image's, or one started here.
fn started(image: Option<&'static mut Vm>) -> Result<&'static mut Vm, String> {
    if let Some(vm) = image {
        return Ok(vm);
    }
    // Never dropped: the process exit frees the heap at once; dropping it object by object costs
    // as much as compiling the program (json.lua: 3.8M Ir).
    // The startup heap is built in the image's arena, as an image's is; the run allocates from the
    // system.
    let vm = ql::image::snapshot::in_fresh_arena(&ALLOC, || {
        let vm = Box::leak(Box::new(Vm::new()));
        install(vm).map(|()| vm)
    })?;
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
    ql::qc::disk::adopt()?;
    #[cfg(feature = "clif")]
    {
        // The handlers first, at the address OUT maps them: the heap's cells hold them.
        let code = ops_sources().and_then(|s| clif_image(&s, image::layout::QCODE_BASE))?.1;
        let at = format!("{}{}", path(out).display(), image::layout::CODE_SUFFIX);
        std::fs::write(&at, code).map_err(|e| format!("{at}: {e}"))?;
    }
    let qdata = image::snapshot::build(&ALLOC, || startup(&text))?;
    std::fs::write(path(out), qdata).map_err(|e| format!("{}: {e}", path(out).display()))
}


/// `run [--clif | --clif-image] script.lua args...`: `--clif` first compiles the op Blocks in
/// `qc/ops/*.qc` with Cranelift, in memory, and runs on those handlers; `--clif-image` emits them as
/// a code image, maps it and adopts it (dev builds with the `clif` feature).
#[cfg(feature = "clif")]
fn dev_run(mut args: Vec<&[u8]>) -> Vec<&[u8]> {
    if args.first() != Some(&b"run".as_slice()) {
        return args;
    }
    args.remove(0);
    let mode: Option<Mode> = match args.first().copied() {
        Some(b"--clif") => Some(clif_install),
        Some(b"--clif-image") => Some(|s| clif_image(s, DEV_BASE).map(|(n, code)| format!("clif image: {n} ops, {} bytes, emitted and adopted", code.len()))),
        _ => None,
    };
    if let Some(mode) = mode {
        let flag = String::from_utf8_lossy(args.remove(0)).into_owned();
        let start = std::time::Instant::now();
        match ops_sources().and_then(|s| mode(&s)) {
            Ok(done) if std::env::var_os("QX_TIMING").is_some() => eprintln!("{done} in {:.1} ms", start.elapsed().as_secs_f64() * 1e3),
            Ok(_) => {}
            Err(e) => std::process::exit(fail(&format!("{flag}: {e}"))),
        }
    }
    args
}

/// The op Blocks' sources on disk (`QX_OPS` names the directory), in name order.
#[cfg(feature = "clif")]
fn ops_sources() -> Result<Vec<Vec<u8>>, String> {
    let dir = std::env::var("QX_OPS").unwrap_or_else(|_| ql::root().join("qc/ops").display().to_string());
    let mut paths: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    paths.sort();
    paths.iter().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect()
}

#[cfg(feature = "clif")]
fn clif_install(sources: &[Vec<u8>]) -> Result<String, String> {
    Ok(format!("clif: {} handlers compiled", ql::vm::clif::install(sources)?))
}

/// Where `run --clif-image` maps its code image: the address an executable's `.qcode` is at.
#[cfg(feature = "clif")]
const DEV_BASE: usize = image::layout::QCODE_BASE;

/// The Blocks emitted as a code image for `base`, mapped there as a loader would and adopted: the
/// handlers count and the image's bytes.
#[cfg(feature = "clif")]
fn clif_image(sources: &[Vec<u8>], base: usize) -> Result<(usize, Vec<u8>), String> {
    let code = ql::vm::clif::emit(sources, base, None)?;
    ql::clif::map_image(base, &code)?;
    // SAFETY: the image was emitted for `base` and is mapped there.
    let n = unsafe { ql::vm::clif::adopt(base, false)? };
    Ok((n, code))
}

/// The `--no-jit` flags before the script: whether the run may generate machine code (the default),
/// and the arguments after them. `--no-jit` makes a run generate none: an image's runs on the
/// handlers it carries, plain quench-exp's on the interpreter's own, and no function is tiered into
/// a region.
fn jit_flag(args: Vec<&[u8]>) -> (bool, Vec<&[u8]>) {
    let flags = args.iter().take_while(|a| **a == NO_JIT.as_bytes()).count();
    (flags == 0, args[flags..].to_vec())
}

#[cold]
#[inline(never)]
fn fail(e: &str) -> c_int {
    eprintln!("quench-exp: {e}");
    FAILURE
}

#[unsafe(no_mangle)]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: the C runtime passes `argc` NUL-terminated strings.
    let arg = |i: usize| unsafe { CStr::from_ptr(*argv.add(i)) }.to_bytes();
    let args: Vec<&[u8]> = (1..argc as usize).map(arg).collect();
    let (jit, args) = jit_flag(args);
    // First, so that every allocation comes from the image's arena when there is one.
    let image = image::adopt(&ALLOC, jit);
    #[cfg(feature = "clif")]
    let args = dev_run(args);
    // SAFETY: setting a signal's disposition.
    unsafe { signal(SIGPIPE, SIG_IGN) };
    let r = match args.split_first() {
        Some((flag, rest)) if *flag == image::IMAGE_FLAG.as_bytes() => build_image(rest),
        _ => {
            // Without an image the interpreter's own handlers run; hot functions become regions.
            #[cfg(feature = "clif")]
            if jit && image.is_none() {
                ql::vm::clif::tier_native();
            }
            run(image, &args)
        }
    };
    r.map_or_else(|e| fail(&e), |()| SUCCESS)
}
