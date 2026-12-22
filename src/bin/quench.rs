//! `quench FILE ARGS...`: the seed. It runs the program its image holds for FILE's extension (built by
//! `qx build` from QC) as machine code, with the arguments as `%sys-args`; a `.kq` file with no program
//! in the image runs as it is, as bytecode. The program's value is its output, or (error . MESSAGE).

use ql::kernel::{Value, image, text};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let file = args.get(1).ok_or("usage: quench FILE [ARGS...]")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    let value = match image::program(&exe.to_string_lossy(), ext)? {
        Some(p) => ql::kernel::native::run_image(p, args)?,
        None if ext == "kq" => {
            ql::kernel::sys::set_args(&args);
            ql::kernel::run_source(&std::fs::read(file).map_err(|e| format!("{file}: {e}"))?)?
        }
        None => return Err(format!("this quench has no program for .{ext} files")),
    };
    match value {
        Value::Pair(p) if matches!(&p.0, Value::Sym(s) if &**s == "error") => Err(text(&p.1)),
        v => {
            print!("{}", text(&v));
            Ok(())
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("quench: {e}");
        std::process::exit(1);
    }
}
