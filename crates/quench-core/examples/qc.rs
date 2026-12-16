//! Runs DSL files on a booted machine and prints the last value (a developer tool):
//! `cargo run --example qc -p quench-core -- FILE...`.

use quench_core::{dsl, eval, kernel::Fault, read::print};

fn main() {
    let mut m = dsl::boot().unwrap_or_else(|(module, f)| panic!("boot {module}: {f:?}"));
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        match eval::run(&mut m, &src) {
            Ok(v) => println!("{}", print(&m.store, v)),
            Err(f) => {
                let shown = match f {
                    Fault::Type(want, t) => format!("type {want}: {}", print(&m.store, t)),
                    Fault::Unbound(t) => format!("unbound {}", print(&m.store, t)),
                    Fault::NotCallable(t) => format!("not callable {}", print(&m.store, t)),
                    Fault::Bounds(t) => format!("bounds {}", print(&m.store, t)),
                    Fault::Syntax(t) => format!("syntax {}", print(&m.store, t)),
                    Fault::User(t) => format!("fail {}", print(&m.store, t)),
                    other => format!("{other:?}"),
                };
                eprintln!("{path}: {shown}");
                std::process::exit(1);
            }
        }
    }
    std::io::Write::write_all(&mut std::io::stdout(), &m.out).ok();
}
