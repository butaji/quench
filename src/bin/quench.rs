
#![no_main]

use ql::kernel::{image::{Span, program}, native::{finish, run_to_end}};

fn run(args: Vec<String>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    let node = args.first().is_some_and(|me| me.ends_with("node"));
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" || m == "--compile" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first().or(args.first().filter(|_| node)) };
    let ext = if node { "node" } else { file.map_or("", |f| f.rsplit_once('.').map_or(f.as_str(), |(_, e)| e)) };
    // `quench aot` packs one program behind its runtime, named `*`: the empty name asks that runtime for it.
    match (program(&exe, &["*", ext])?, file) {
        (Some((0, span)), _) => run_to_end(span, [&args[..1], &[String::new()], &args[1..]].concat()),
        (_, None) => Err("usage: quench [--no-jit] FILE [ARGS...]".into()),
        (Some((_, span)), _) => run_to_end(span, args),
        (None, Some(file)) if ext == "img" => run_to_end(Span::whole(file)?, args[1..].to_vec()),
        _ => Err(format!("this quench has no program for .{ext} files")),
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's thread doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    finish(run(args.collect()).map(|()| String::new()))
}
