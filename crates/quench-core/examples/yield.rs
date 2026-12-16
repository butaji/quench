//! Prices one yield and resume round trip of the generator. Usage: `yield N`.
//!
//! Runs the generator for N yields and prints the yield count and sum, so the work cannot be
//! folded away. The instructions per round trip come from callgrind: (total(N) - total(0)) / N.

#[path = "../tests/common/mod.rs"]
mod common;

use quench_core::kernel::abi::Next;

const USAGE: &str = "usage: yield N";

fn main() {
    let total = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).expect(USAGE);
    let exec = common::executor(common::no_extra);
    let mut stack = vec![0; common::HOST_WORDS];
    let host = common::host_frame(&mut stack);
    common::configure(total, None);
    // SAFETY: the host frame heads `stack`; the generator's prompt takes its own segment.
    unsafe { exec.run(host.raw(), Next::enter(common::START)) };
    println!("yields {} sum {}", common::yields(), common::sum());
}
