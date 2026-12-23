
#![no_main]

use std::io::Write;

use ql::kernel::{image, outcome};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if let [_, m, fd, at, len] = &args[..] && m == "--compile" { return ql::kernel::jit::serve(fd, at, len).map(|_| ()) }
    let rest = match &args[1..] { [m, rest @ ..] if m == "--no-jit" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first() }.ok_or("usage: quench [--no-jit] FILE [ARGS...]")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    let said = match image::program(&exe.to_string_lossy(), ext)? {
        Some(span) => ql::kernel::native::run_image(span, args, outcome)?,
        None if ext == "img" => ql::kernel::native::run_file(file, args[1..].to_vec(), outcome)?,
        None => return Err(format!("this quench has no program for .{ext} files")),
    };
    print!("{said}");
    Ok(())
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
pub extern "C" fn main(_argc: i32, _argv: *const *const u8) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let done = run();
    let _ = std::io::stdout().flush();
    done.map_or_else(|e| { eprintln!("quench: {e}"); 1 }, |()| 0)
}
