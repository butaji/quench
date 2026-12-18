//! Prints the op Blocks' WebAssembly text module (`ql::vm::wat`).

fn main() {
    match ql::vm::wat::ops_wat() {
        Ok(text) => print!("{text}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
