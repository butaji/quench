//! `quench-exp script.lua [args...]`: runs a Lua program as `lua5.4 script.lua args...` does,
//! with `arg[0]` the script and `arg[1..]` its arguments. A Lua error prints to stderr and
//! exits with status 1.
//!
//! This binary is also the bootstrap of `qx build`: run as `quench-exp --image OUT SOURCE...` it
//! builds the startup heap with the Lua compiler of the QuenchCode `SOURCE`s and writes it to OUT
//! as `.qdata`; an executable that carries such an image starts from it (`image::adopt`).

use ql::Vm;
use ql::image::{self, alloc::ImageAlloc};
use ql::lua::load::{install, run_script, startup};

#[global_allocator]
static ALLOC: ImageAlloc = ImageAlloc::new();

/// lua.c's exit status for a script that raised an error or could not be loaded.
const FAILURE: i32 = 1;
/// The first argument that asks for an image instead of a run.
const IMAGE_FLAG: &str = "--image";

/// The VM to run on: the image's, or one started here.
fn started() -> Result<&'static mut Vm, String> {
    if let Some(vm) = image::adopt() {
        return Ok(vm);
    }
    // Never dropped: the process exit frees the heap at once; dropping it object by object costs
    // as much as compiling the program (json.lua: 3.8M Ir).
    let vm = Box::leak(Box::new(Vm::new()));
    install(vm)?;
    Ok(vm)
}

fn run(args: &[String]) -> Result<(), String> {
    let vm = started()?;
    let r = run_script(vm, args);
    vm.flush();
    r
}

/// `--image OUT SOURCE...`: the image of the startup with the Lua compiler of `SOURCE`s, to OUT.
fn build_image(args: &[String]) -> Result<(), String> {
    let (out, sources) = args.split_first().ok_or("usage: quench-exp --image OUT SOURCE...")?;
    let read = |p: &String| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let text = sources.iter().map(read).collect::<Result<String, String>>()?;
    let qdata = image::snapshot::build(&ALLOC, || startup(&text))?;
    std::fs::write(out, qdata).map_err(|e| format!("{out}: {e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.split_first() {
        Some((flag, rest)) if flag == IMAGE_FLAG => build_image(rest),
        _ => run(&args),
    };
    if let Err(e) = r {
        eprintln!("quench-exp: {e}");
        std::process::exit(FAILURE);
    }
}
