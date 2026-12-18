use super::SIGNALS;

const HEX_RADIX: u32 = 16;

fn ignored_signal_mask() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let hex = status.lines().find_map(|line| line.strip_prefix("SigIgn:"))?.trim();
    u64::from_str_radix(hex, HEX_RADIX).ok()
}

fn signal_bit(signal: libc::c_int) -> u64 {
    u32::try_from(signal - 1).ok().and_then(|shift| 1u64.checked_shl(shift)).unwrap_or(0)
}

fn reset_signal_disposition(signal: libc::c_int, sig_ign: Option<u64>) -> std::io::Result<()> {
    let ignore = matches!(signal, libc::SIGPIPE | libc::SIGXFSZ);
    if !ignore && sig_ign.is_some_and(|mask| mask & signal_bit(signal) == 0) {
        return Ok(());
    }
    let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
    if unsafe { libc::sigaction(signal, std::ptr::null(), &mut previous) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if !ignore && (previous.sa_flags & libc::SA_SIGINFO != 0 || previous.sa_sigaction != libc::SIG_IGN) {
        return Ok(());
    }
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    unsafe { libc::sigemptyset(&mut action.sa_mask) };
    action.sa_sigaction = if ignore { libc::SIG_IGN } else { libc::SIG_DFL };
    if unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

// Apply only at an executable's process boundary, before starting VM workers.
// Node ResetSignalHandlers resets inherited ignores for standard POSIX signals;
// genuine installed handlers survive. SIGPIPE and SIGXFSZ are ignored by policy.
pub(crate) fn reset_cli_dispositions() -> std::io::Result<()> {
    let sig_ign = ignored_signal_mask();
    for (index, (_, signal)) in SIGNALS.iter().enumerate() {
        if matches!(*signal, libc::SIGKILL | libc::SIGSTOP)
            || SIGNALS[..index].iter().any(|(_, prior)| prior == signal)
        {
            continue;
        }
        reset_signal_disposition(*signal, sig_ign)?;
    }
    Ok(())
}
