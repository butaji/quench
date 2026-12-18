//! `peak-rss CMD ARGS...`: runs the command, discards its output and prints its peak resident set
//! size in KB (the kernel's ru_maxrss of the reaped child), for bench/measure.sh.

use std::process::{Command, Stdio};

/// `struct rusage` up to ru_maxrss: two `timeval`s (16 bytes each on 64-bit Linux), then the max RSS
/// in KB; the rest of the struct is reserved space the kernel fills.
#[repr(C)]
struct Rusage {
    utime: [i64; 2],
    stime: [i64; 2],
    maxrss: i64,
    rest: [i64; 13],
}

unsafe extern "C" {
    fn wait4(pid: i32, status: *mut i32, options: i32, usage: *mut Rusage) -> i32;
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("usage: peak-rss CMD ARGS...");
        std::process::exit(2);
    };
    let child = Command::new(cmd).args(rest).stdout(Stdio::null()).spawn().expect("spawn");
    let mut usage = Rusage { utime: [0; 2], stime: [0; 2], maxrss: 0, rest: [0; 13] };
    let mut status = 0;
    // SAFETY: the pid is our own unreaped child; both pointers are to live locals.
    let pid = unsafe { wait4(child.id() as i32, &mut status, 0, &mut usage) };
    if pid < 0 {
        eprintln!("peak-rss: wait4 failed");
        std::process::exit(1);
    }
    println!("{}", usage.maxrss);
}
