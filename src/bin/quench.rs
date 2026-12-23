
#![no_main]

use std::io::Write;

use ql::kernel::{image, native::{run_file, run_image}, outcome};

fn run(args: Vec<String>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    let node = args.first().is_some_and(|me| me.ends_with("node"));
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" || m == "--compile" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first().or(args.first().filter(|_| node)) };
    let ext = if node { "node" } else { file.map_or("", |f| f.rsplit_once('.').map_or(f.as_str(), |(_, e)| e)) };
    // `quench aot` packs one program behind its runtime: the empty name asks that runtime for it.
    match (image::program(image::Span::whole(&exe)?, &["*", ext])?, file) {
        (Some((0, span)), _) => run_image(span, [&args[..1], &[String::new()], &args[1..]].concat(), outcome),
        (_, None) => Err("usage: quench [--no-jit] FILE [ARGS...]".into()),
        (Some((_, span)), _) => run_image(span, args, outcome),
        (None, Some(file)) if ext == "img" => run_file(file, args[1..].to_vec(), outcome),
        (None, _) => Err(format!("this quench has no program for .{ext} files")),
    }.map(|said| print!("{said}"))
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    let done = run(args.collect());
    let _ = std::io::stdout().flush();
    done.map_or_else(|e| { eprintln!("quench: {e}"); 1 }, |()| 0)
}
