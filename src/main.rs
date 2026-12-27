//! The seed: it interprets QC text, so that qx, written in QC, can make its first machine code. Nothing of it is in a finished binary.
//! seed FILE.qc ARGS.. runs the program that starts at `main` in FILE.qc.
mod read;
mod run;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first() else { eprintln!("seed FILE.qc ARGS.."); std::process::exit(2) };
    let program = match read::program(file) { Ok(p) => p, Err(e) => { eprintln!("{e}"); std::process::exit(1) } };
    let work = move || run::started(&program, &args);
    let stack = if cfg!(target_os = "macos") { 64 << 20 } else { 4 << 30 };
    let code = std::thread::Builder::new().stack_size(stack).spawn(work).expect("a thread").join().unwrap_or(1);
    std::process::exit(code)
}
