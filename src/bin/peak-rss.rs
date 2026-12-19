//! `peak-rss CMD ARGS...`: runs the command, discards its output and prints its peak resident set
//! size in KB, for bench/measure.sh.
//!
//! On Linux, reads the child's own `VmHWM` from `/proc` while stopped at exit under `ptrace`.
//! On macOS, uses `wait4` `rusage.ru_maxrss` (reported in bytes, converted to KB).

use std::process::{Command, Stdio};

fn fail(msg: &str) -> ! {
    eprintln!("peak-rss: {msg}");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
mod platform {
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    const PTRACE_TRACEME: i32 = 0;
    const PTRACE_CONT: i32 = 7;
    const PTRACE_SETOPTIONS: i32 = 0x4200;
    const PTRACE_O_TRACEEXIT: usize = 0x40;
    const SIGTRAP: i32 = 5;
    const EVENT_SHIFT: i32 = 16;
    const PTRACE_EVENT_EXIT: i32 = 6;
    const STOPPED: i32 = 0x7f;
    const SIGNAL_BITS: i32 = 8;

    unsafe extern "C" {
        fn ptrace(req: i32, pid: i32, addr: usize, data: usize) -> i64;
        fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    }

    fn wait(pid: i32) -> i32 {
        let mut status = 0;
        // SAFETY: our own child; the pointer is to a live local.
        if unsafe { waitpid(pid, &mut status, 0) } < 0 {
            super::fail("waitpid failed");
        }
        status
    }

    fn hwm(pid: i32) -> u64 {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap_or_else(|| super::fail("no VmHWM"));
        line.trim().trim_end_matches("kB").trim().parse().unwrap_or_else(|_| super::fail("bad VmHWM"))
    }

    pub fn measure(command: &mut Command) -> u64 {
        // SAFETY: ptrace(TRACEME) is async-signal-safe and touches no memory of this process.
        unsafe { command.pre_exec(|| if ptrace(PTRACE_TRACEME, 0, 0, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
        let pid = command.spawn().unwrap_or_else(|e| super::fail(&e.to_string())).id() as i32;
        wait(pid);
        // SAFETY: a traced, stopped child of ours.
        unsafe {
            ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXIT);
            ptrace(PTRACE_CONT, pid, 0, 0);
        }
        let exit_stop = STOPPED | SIGTRAP << SIGNAL_BITS | PTRACE_EVENT_EXIT << EVENT_SHIFT;
        let mut peak = 0;
        loop {
            let status = wait(pid);
            if status & STOPPED != STOPPED {
                break;
            }
            let signal = if status == exit_stop {
                peak = hwm(pid);
                0
            } else {
                ((status >> SIGNAL_BITS) & ((1 << SIGNAL_BITS) - 1)) as usize
            };
            // SAFETY: a traced, stopped child of ours; a signal stop passes its signal on.
            unsafe { ptrace(PTRACE_CONT, pid, 0, signal) };
        }
        peak
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::process::Command;

    #[repr(C)]
    struct TimeVal {
        tv_sec: i64,
        tv_usec: i64,
    }

    #[repr(C)]
    struct RUsage {
        ru_utime: TimeVal,
        ru_stime: TimeVal,
        ru_maxrss: i64,
        _pad: [i64; 13],
    }

    unsafe extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, rusage: *mut RUsage) -> i32;
    }

    pub fn measure(command: &mut Command) -> u64 {
        let pid = command.spawn().unwrap_or_else(|e| super::fail(&e.to_string())).id() as i32;
        let mut status = 0i32;
        // SAFETY: zero-initialized plain C struct of fixed integer fields.
        let mut usage: RUsage = unsafe { std::mem::zeroed() };
        // SAFETY: waits for our own child and fills live stack locals.
        if unsafe { wait4(pid, &mut status, 0, &mut usage) } < 0 {
            super::fail("wait4 failed");
        }
        let raw = usage.ru_maxrss.max(0) as u64;
        if cfg!(target_os = "macos") { raw / 1024 } else { raw }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("usage: peak-rss CMD ARGS...");
        std::process::exit(2);
    };
    let mut command = Command::new(cmd);
    command.args(rest).stdout(Stdio::null());
    println!("{}", platform::measure(&mut command));
}
