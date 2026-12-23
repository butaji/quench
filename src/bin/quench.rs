
#![no_main]

use ql::kernel::{image, outcome};

/// Prints the program's text and ends the process with the program's memory still mapped: the system takes it back whole.
fn told(said: String) -> String {
    print!("{said}");
    std::process::exit(0)
}

fn run(args: Vec<String>) -> Result<String, String> {
    let node = args.first().is_some_and(|me| me.ends_with("node"));
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" || m == "--compile" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first().or(args.first().filter(|_| node)) }.ok_or("usage: quench [--no-jit] FILE [ARGS...]")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let ext = if node { "node" } else { file.rsplit_once('.').map_or("", |(_, e)| e) };
    match image::program(&exe.to_string_lossy(), ext)? {
        Some(span) => ql::kernel::native::run_image(span, args, |w| outcome(w).map(told)),
        None if ext == "img" => ql::kernel::native::run_file(file, args[1..].to_vec(), |w| outcome(w).map(told)),
        None => Err(format!("this quench has no program for .{ext} files")),
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    run(args.collect()).map_or_else(|e| { eprintln!("quench: {e}"); 1 }, |_| 0)
}
