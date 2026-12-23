
use ql::kernel::{image, outcome};

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let file = args[1..].iter().find(|a| *a != "--no-jit").ok_or("usage: quench [--no-jit] FILE [ARGS...]")?;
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

fn main() {
    if let Err(e) = run() {
        eprintln!("quench: {e}");
        std::process::exit(1);
    }
}
