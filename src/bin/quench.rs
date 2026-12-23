
#![no_main]

use std::io::Write;

use ql::kernel::{Value, image, text};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let file = args.get(1).ok_or("usage: quench FILE [ARGS...]")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    let value = match image::program(&exe.to_string_lossy(), ext)? {
        Some(span) => ql::kernel::native::run_image(span, args)?,
        None if ext == "img" => ql::kernel::native::run_file(file, args[1..].to_vec())?,
        None => return Err(format!("this quench has no program for .{ext} files")),
    };
    match value {
        Value::Pair(p) if matches!(&p.0, Value::Sym(s) if &**s == "error") => Err(text(&p.1)),
        v => { print!("{}", text(&v)); Ok(()) }
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
pub extern "C" fn main(_argc: i32, _argv: *const *const u8) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let done = run();
    let _ = std::io::stdout().flush();
    done.map_or_else(|e| { eprintln!("quench: {e}"); 1 }, |()| 0)
}
