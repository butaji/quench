#![no_main]

use ql::kernel::{finish, image::{Span, program}, native::run_only};

fn run(args: Vec<String>) -> Result<std::convert::Infallible, String> {
    let node = args.first().is_some_and(|me| me.ends_with("node"));
    let rest = match args.get(1..).unwrap_or_default() { [m, rest @ ..] if m == "--no-jit" || m == "--compile" => rest, all => all };
    let file = match rest { [e, _, file, ..] if e == "-e" => Some(file), all => all.first().or(args.first().filter(|_| node)) };
    let ext = if node { "node" } else { file.map_or("*", |f| f.rsplit_once('.').map_or(f.as_str(), |(_, e)| e)) };
    // `quench aot` packs one program behind its runtime: the name * asks that runtime for it.
    let found = program(&std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy(), ["*", ext])?;
    if let Some((span, true)) = found { run_only(span, [&args[..1], &[String::new()], &args[1..]].concat()) }
    let file = file.ok_or("usage: quench [--no-jit] FILE [ARGS...]")?;
    match found {
        Some((span, _)) => run_only(span, args),
        None if ext == "img" => run_only(Span::whole(file)?, args[1..].to_vec()),
        None => Err(format!("this quench has no program for .{ext} files")),
    }
}

/// The C entry: Rust's own start code would read /proc/self/maps for a stack guard that the program's stack doesn't use.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let args = (0..argc).map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i as usize)) }.to_string_lossy().into_owned());
    let Err(e) = run(args.collect());
    finish(Err(e))
}
