#![no_main]

use std::io::Write;

use ql::kernel::{image, native::run_alone, outcome};

/// Ends the process with the program's answer: the system takes its memory and its thread back faster than they are given back one by one.
fn end(said: Result<String, String>) -> Result<String, String> {
    print!("{}", said?);
    let _ = std::io::stdout().flush();
    unsafe { libc::_exit(0) }
}

/// This program's file. Linux opens it under one name, so a start costs the same wherever the file is.
fn me() -> Result<std::borrow::Cow<'static, str>, String> {
    if cfg!(target_os = "linux") { return Ok("/proc/self/exe".into()) }
    std::env::current_exe().map(|exe| exe.to_string_lossy().into_owned().into()).map_err(|e| e.to_string())
}

fn run(args: Vec<String>) -> Result<String, String> {
    let node = args.first().is_some_and(|me| me.ends_with("node"));
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first().or(args.first().filter(|_| node)) };
    let ext = if node { "node" } else { file.map_or("", |f| f.rsplit_once('.').map_or(f, |(_, e)| e)) };
    match (image::program(&me()?, ext)?, file) {
        // `quench aot` packs one program behind its runtime: the empty name asks that runtime for it.
        (Some((span, true)), _) => run_alone(span, [&args[..1], &[String::new()], &args[1..]].concat(), |w| end(outcome(w))),
        (_, None) => Err("usage: quench [--no-jit] FILE [ARGS...]".into()),
        (Some((span, _)), _) => run_alone(span, args, |w| end(outcome(w))),
        (None, Some(file)) if ext == "img" => run_alone(image::Span::whole(file)?, args[1..].to_vec(), |w| end(outcome(w))),
        _ => Err(format!("this quench has no program for .{ext} files")),
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    run(args.collect()).map_or_else(|e| { let _ = std::io::stdout().flush(); eprintln!("quench: {e}"); 1 }, |_| 0)
}
