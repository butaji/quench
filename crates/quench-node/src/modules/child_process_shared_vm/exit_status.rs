//! A child's exit: the status a waiter observes, its signal name, and the input close that
//! precedes the exit observers.
use super::*;

/// The argument position of the exit signal, after the receiver and the exit code.
const EXIT_SIGNAL_ARG: usize = 2;

/// Node closes the child's input at exit, before notifying exit observers.
/// The stream owns its destruction callback and public hook dispatch.
pub(crate) fn prepare_exit(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let child = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("child exit receiver missing"))?;
    let code = args.get(1).copied().unwrap_or_else(|| context.null());
    let signal = args
        .get(EXIT_SIGNAL_ARG)
        .copied()
        .unwrap_or_else(|| context.null());
    if context.truthy_rooted(signal)? {
        context.assign_named_property_rooted(child, quench_runtime::static_name!("signalCode"), signal)?;
    } else {
        context.assign_named_property_rooted(child, quench_runtime::static_name!("exitCode"), code)?;
    }
    let stdin = property(context, child, "stdin")?;
    if context.truthy_rooted(stdin)? {
        let destroy = property(context, stdin, "destroy")?;
        context.call_rooted(destroy, stdin, &[])?;
    }
    // The poller has already moved the native process handle to Closing.
    // Clear its guest projection after input destruction, as Node does.
    let null = context.null();
    context.assign_named_property_rooted(child, quench_runtime::static_name!("_handle"), null)?;
    Ok(context.undefined())
}

/// Sends a waiter's observed exit `status` (`None`: the wait failed) to the loop.
#[cfg(unix)]
pub(super) fn send_exit(
    sender: &mpsc::Sender<crate::host::node_host::ChildProcessEvent>,
    status: Option<std::process::ExitStatus>,
) {
    let (code, signal) = status
        .map(|status| (status.code(), signal_name(&status).map(str::to_owned)))
        .unwrap_or((None, None));
    let _ = sender.send(crate::host::node_host::ChildProcessEvent::Exit(
        code, signal,
    ));
}

/// The bit position of an exit code in a wait status (`WEXITSTATUS`); a signal's wait status
/// is its number (`WTERMSIG`), with `WAIT_CORE_DUMPED` for a dump.
#[cfg(target_os = "linux")]
const WAIT_EXIT_CODE_SHIFT: u32 = 8;
#[cfg(target_os = "linux")]
const WAIT_CORE_DUMPED: i32 = 0x80;

/// Blocks until child `pid`, which the caller owns unreaped, exits, and returns its status
/// without reaping it (`waitid` with `WNOWAIT`). `None` when the wait fails.
#[cfg(target_os = "linux")]
pub(super) fn unreaped_exit_status(pid: u32) -> Option<std::process::ExitStatus> {
    use std::os::unix::process::ExitStatusExt;
    loop {
        // SAFETY: `waitid` only writes the zeroed `siginfo_t` it is given.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if result < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        // SAFETY: a successful `waitid` for an exited child fills the child fields.
        let status = unsafe { info.si_status() };
        let raw = match info.si_code {
            libc::CLD_EXITED => status << WAIT_EXIT_CODE_SHIFT,
            libc::CLD_DUMPED => status | WAIT_CORE_DUMPED,
            _ => status,
        };
        return Some(std::process::ExitStatus::from_raw(raw));
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn unreaped_exit_status(_: u32) -> Option<std::process::ExitStatus> {
    None
}

pub(crate) fn signal_name(status: &std::process::ExitStatus) -> Option<&'static str> {
    use std::os::unix::process::ExitStatusExt;
    let signal = status.signal()?;
    #[cfg(target_os = "linux")]
    {
        crate::modules::process_signals_state::SIGNALS
            .iter()
            .find_map(|(name, number)| (*number == signal).then_some(*name))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Some(match signal {
            libc::SIGKILL => "SIGKILL",
            libc::SIGTERM => "SIGTERM",
            libc::SIGINT => "SIGINT",
            _ => "SIGTERM",
        })
    }
}

#[cfg(not(unix))]
pub(crate) fn signal_name(_: &std::process::ExitStatus) -> Option<&'static str> {
    None
}
