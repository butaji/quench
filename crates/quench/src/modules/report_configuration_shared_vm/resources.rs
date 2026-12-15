//! The report's resource members: the process's `getrusage` figures, memory and CPU usage,
//! the environment, the user limits and the shared objects loaded into the process.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{node_state, Context};
use quench_runtime::units::PERCENT;
use quench_runtime::{RootId, RootedError};

/// What `getrusage` reports, for the process or its calling thread.
pub(super) struct Usage {
    user_seconds: f64,
    kernel_seconds: f64,
    max_rss_bytes: f64,
    major_faults: f64,
    minor_faults: f64,
    reads: f64,
    writes: f64,
}
/// `ru_maxrss` is in kibibytes.
const RSS_UNIT_BYTES: f64 = 1024.0;
pub(crate) const MICROS_PER_SECOND: f64 = 1_000_000.0;

pub(super) fn rusage(who: libc::c_int) -> Result<Usage, RootedError> {
    // SAFETY: getrusage fills the zeroed rusage it is given.
    let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
    if unsafe { libc::getrusage(who, &mut usage) } != 0 {
        return Err(RootedError::host(
            std::io::Error::last_os_error().to_string(),
        ));
    }
    let seconds =
        |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / MICROS_PER_SECOND;
    Ok(Usage {
        user_seconds: seconds(usage.ru_utime),
        kernel_seconds: seconds(usage.ru_stime),
        max_rss_bytes: usage.ru_maxrss as f64 * RSS_UNIT_BYTES,
        major_faults: usage.ru_majflt as f64,
        minor_faults: usage.ru_minflt as f64,
        reads: usage.ru_inblock as f64,
        writes: usage.ru_oublock as f64,
    })
}

/// CPU seconds and their share of the process's uptime, with file system activity.
pub(super) fn cpu_usage(context: &mut Context<'_>, usage: &Usage) -> Result<RootId, RootedError> {
    let uptime = node_state(context).borrow().process_control.uptime();
    let share = |seconds: f64| {
        if uptime > 0.0 {
            seconds / uptime * PERCENT
        } else {
            0.0
        }
    };
    let record = context.object_rooted()?;
    for (name, value) in [
        ("userCpuSeconds", usage.user_seconds),
        ("kernelCpuSeconds", usage.kernel_seconds),
        (
            "cpuConsumptionPercent",
            share(usage.user_seconds + usage.kernel_seconds),
        ),
        ("userCpuConsumptionPercent", share(usage.user_seconds)),
        ("kernelCpuConsumptionPercent", share(usage.kernel_seconds)),
    ] {
        number(context, record, name, value)?;
    }
    let activity = context.object_rooted()?;
    number(context, activity, "reads", usage.reads)?;
    number(context, activity, "writes", usage.writes)?;
    install_members(
        context,
        record,
        &[Member::Data(Key::Name("fsActivity"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[activity],
    )?;
    Ok(record)
}

pub(super) fn resource_usage(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let record = context.object_rooted()?;
    memory_members(context, record)?;
    let usage = rusage(libc::RUSAGE_SELF)?;
    let cpu = cpu_usage(context, &usage)?;
    let activity = context.get_named_property_rooted(cpu, "fsActivity")?;
    copy_cpu_members(context, record, cpu)?;
    number(context, record, "maxRss", usage.max_rss_bytes)?;
    let faults = context.object_rooted()?;
    number(context, faults, "IORequired", usage.major_faults)?;
    number(context, faults, "IONotRequired", usage.minor_faults)?;
    install_members(
        context,
        record,
        &[Member::Data(Key::Name("pageFaults"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[faults],
    )?;
    install_members(
        context,
        record,
        &[Member::Data(Key::Name("fsActivity"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[activity],
    )?;
    Ok(record)
}

/// The resident set and the system's free, total, constrained and available memory.
fn memory_members(context: &mut Context<'_>, record: RootId) -> Result<(), RootedError> {
    let rss = crate::modules::process_metrics_shared_vm::resident_bytes()?;
    let memory = [
        (
            "free_memory",
            crate::modules::os_facts::free_memory_bytes() as f64,
        ),
        (
            "total_memory",
            crate::modules::os_facts::total_memory_bytes() as f64,
        ),
        ("rss", rss),
        (
            "constrained_memory",
            crate::modules::memory_facts::constrained() as f64,
        ),
        (
            "available_memory",
            crate::modules::memory_facts::available() as f64,
        ),
    ];
    for (name, value) in memory {
        number(context, record, name, value)?;
    }
    Ok(())
}

/// The CPU members of `cpu` (a `cpu_usage` record), copied onto the resource record.
fn copy_cpu_members(
    context: &mut Context<'_>,
    record: RootId,
    cpu: RootId,
) -> Result<(), RootedError> {
    for name in [
        "userCpuSeconds",
        "kernelCpuSeconds",
        "cpuConsumptionPercent",
        "userCpuConsumptionPercent",
        "kernelCpuConsumptionPercent",
    ] {
        let value = context.get_named_property_rooted(cpu, name)?;
        let install_key = context.string_rooted(name);
        install_members(
            context,
            record,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}

/// `process.env` as the script sees it.
pub(super) fn environment(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let process = process(context)?;
    let env = context.get_named_property_rooted(process, "env")?;
    let result = context.object_rooted()?;
    for key in context.enumerable_own_keys_rooted(env, false, true)? {
        let value = context.get_property_rooted(env, key)?;
        let value = context.to_string(value)?;
        let name = context.to_string(key)?;
        string(context, result, &name, &value)?;
    }
    Ok(result)
}

/// The report's resource limits, as src/node_report.cc names them.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
type Resource = libc::__rlimit_resource_t;
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
type Resource = libc::c_int;
const USER_LIMITS: [(&str, Resource); 10] = [
    ("core_file_size_blocks", libc::RLIMIT_CORE),
    ("data_seg_size_bytes", libc::RLIMIT_DATA),
    ("file_size_blocks", libc::RLIMIT_FSIZE),
    ("max_locked_memory_bytes", libc::RLIMIT_MEMLOCK),
    ("max_memory_size_bytes", libc::RLIMIT_RSS),
    ("open_files", libc::RLIMIT_NOFILE),
    ("stack_size_bytes", libc::RLIMIT_STACK),
    ("cpu_time_seconds", libc::RLIMIT_CPU),
    ("max_user_processes", libc::RLIMIT_NPROC),
    ("virtual_memory_bytes", libc::RLIMIT_AS),
];
const UNLIMITED: &str = "unlimited";

pub(super) fn user_limits(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let result = context.object_rooted()?;
    for (name, resource) in USER_LIMITS {
        // SAFETY: getrlimit fills the zeroed rlimit it is given.
        let mut limit = unsafe { std::mem::zeroed::<libc::rlimit>() };
        if unsafe { libc::getrlimit(resource, &mut limit) } != 0 {
            continue;
        }
        let record = context.object_rooted()?;
        for (field, value) in [("soft", limit.rlim_cur), ("hard", limit.rlim_max)] {
            let value = if value == libc::RLIM_INFINITY {
                context.string_rooted(UNLIMITED)
            } else {
                context.number(value as f64)
            };
            let install_key = context.string_rooted(field);
            install_members(
                context,
                record,
                &[Member::Data(
                    Key::Rooted(install_key),
                    DataValue::Capture(0),
                )],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
        let install_key = context.string_rooted(name);
        install_members(
            context,
            result,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[record],
        )?;
    }
    Ok(result)
}

/// The shared objects loaded into the process, by the names the loader knows them by.
#[cfg(target_os = "linux")]
pub(super) fn shared_objects() -> Vec<String> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _: usize,
        data: *mut libc::c_void,
    ) -> libc::c_int {
        // SAFETY: the loader passes a valid record, and `data` is the vector below.
        let (info, names) = unsafe { (&*info, &mut *data.cast::<Vec<String>>()) };
        if !info.dlpi_name.is_null() {
            let name = unsafe { std::ffi::CStr::from_ptr(info.dlpi_name) }.to_string_lossy();
            if !name.is_empty() {
                names.push(name.into_owned());
            }
        }
        0
    }
    let mut names = Vec::new();
    // SAFETY: `visit` only reads the loader's records and appends to `names`.
    unsafe { libc::dl_iterate_phdr(Some(visit), (&mut names as *mut Vec<String>).cast()) };
    names
}
#[cfg(not(target_os = "linux"))]
pub(super) fn shared_objects() -> Vec<String> {
    Vec::new()
}
