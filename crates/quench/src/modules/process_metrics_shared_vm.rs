//! Genuine Unix process facts: the `process_methods` binding, and the public methods
//! Node's `wrapProcessMethods` (lib/internal/process/per_thread.js) makes over it.
use crate::modules::js::{Context, define, functions, get};
use quench_runtime::{RootId, RootedError};

#[path = "process_metrics_shared_vm/cpu_usage.rs"]
mod cpu_usage;
pub(crate) use cpu_usage::*;
#[path = "process_metrics_shared_vm/execve_validation.rs"]
mod execve_validation;
pub(crate) use execve_validation::*;

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        c,
        "\0binding:process_methods",
        create_binding,
    )
}
fn create_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let constructor = get(c, global, "Uint32Array")?;
        let buffer = hrtime_buffer(c, constructor)?;
        let module = c.object_rooted()?;
        define(c, module, "hrtimeBuffer", buffer)?;
        define_hrtime_functions(c, module, buffer)?;
        define_metric_functions(c, module)?;
        define_process_object_functions(c, module)?;
        Ok(module)
    })
}

/// The `Uint32Array` the hrtime functions write.
fn hrtime_buffer(c: &mut Context<'_>, constructor: RootId) -> Result<RootId, RootedError> {
    // The SDK uses high/low seconds and nanoseconds; its BigInt view aliases
    // the first two words of this same backing buffer.
    const HRTIME_WORDS: usize = 3;
    let length = c.number(HRTIME_WORDS as f64);
    c.construct_rooted(constructor, constructor, &[length])
}

/// `hrtime` and `hrtimeBigInt`, which write into `buffer`.
fn define_hrtime_functions(
    c: &mut Context<'_>,
    module: RootId,
    buffer: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "hrtime",
            crate::host::shared_vm::operation!("processMetricsHrtime"),
        ),
        (
            "hrtimeBigInt",
            crate::host::shared_vm::operation!("processMetricsHrtimeBigInt"),
        ),
    ] {
        let function = c.host_function_named_with_data(operation, name, buffer)?;
        define(c, module, name, function)?;
    }
    Ok(())
}

/// The CPU, resource and memory readings.
fn define_metric_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    functions(
        c,
        module,
        &[
            (
                "cpuUsage",
                crate::host::shared_vm::operation!("processMetricsCpu"),
            ),
            (
                "threadCpuUsage",
                crate::host::shared_vm::operation!("processMetricsThreadCpu"),
            ),
            (
                "resourceUsage",
                crate::host::shared_vm::operation!("processMetricsResources"),
            ),
            (
                "rss",
                crate::host::shared_vm::operation!("processMetricsRss"),
            ),
            (
                "memoryUsage",
                crate::host::shared_vm::operation!("processMetricsMemoryUsage"),
            ),
        ],
    )?;
    Ok(())
}

/// `execve`, `patchProcessObject`, the working directory and the file mode mask.
fn define_process_object_functions(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    #[cfg(unix)]
    {
        let function = c.host_function_named(
            crate::host::shared_vm::operation!("processExecve"),
            "execve",
        )?;
        define(c, module, "execve", function)?;
    }
    let patch_process_object = c.host_function_named(
        crate::host::shared_vm::operation!("processMetricsPatchProcessObject"),
        "patchProcessObject",
    )?;
    define(c, module, "patchProcessObject", patch_process_object)?;
    functions(
        c,
        module,
        &[
            ("cwd", crate::host::shared_vm::operation!("processCwd")),
            (
                "umask",
                crate::host::shared_vm::operation!("processRawUmask"),
            ),
        ],
    )?;
    Ok(())
}
pub(crate) fn patch_process_object(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    // The shared host has already installed process.argv and process.execArgv.
    // Node's native method refreshes those fields and installs native process
    // title accessors; its JS caller performs the CLI path normalization.
    Ok(context.undefined())
}
fn write_values(c: &mut Context<'_>, target: RootId, values: &[f64]) -> Result<(), RootedError> {
    for (index, value) in values.iter().enumerate() {
        let key = c.number(index as f64);
        let value = c.number(*value);
        if !c.set_property_rooted(target, key, value, target)? {
            return Err(RootedError::host("cannot fill process metrics result"));
        }
    }
    Ok(())
}
fn os_error(operation: &str) -> RootedError {
    RootedError::host(format!("{operation}: {}", std::io::Error::last_os_error()))
}
fn monotonic() -> Result<libc::timespec, RootedError> {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // clock_gettime initializes the complete result on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, value.as_mut_ptr()) } != 0 {
        return Err(os_error("clock_gettime"));
    }
    Ok(unsafe { value.assume_init() })
}
pub(crate) fn hrtime(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let time = monotonic()?;
    let seconds = time.tv_sec as u64;
    let buffer = c.host_function_data()?;
    write_values(
        c,
        buffer,
        &[
            (seconds >> u32::BITS) as f64,
            seconds as u32 as f64,
            time.tv_nsec as f64,
        ],
    )?;
    Ok(c.undefined())
}
pub(crate) fn hrtime_bigint(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let time = monotonic()?;
    const NANOS_PER_SECOND: u64 = std::time::Duration::from_secs(1).as_nanos() as u64;
    let nanoseconds = (time.tv_sec as u64)
        .wrapping_mul(NANOS_PER_SECOND)
        .wrapping_add(time.tv_nsec as u64);
    let bytes = nanoseconds.to_ne_bytes();
    const WORD_BYTES: usize = std::mem::size_of::<u32>();
    let words = [
        u32::from_ne_bytes(bytes[..WORD_BYTES].try_into().unwrap()),
        u32::from_ne_bytes(bytes[WORD_BYTES..].try_into().unwrap()),
    ];
    let buffer = c.host_function_data()?;
    write_values(c, buffer, &[words[0] as f64, words[1] as f64])?;
    Ok(c.undefined())
}
fn usage(who: libc::c_int) -> Result<libc::rusage, RootedError> {
    let mut value = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // getrusage initializes every field on success.
    if unsafe { libc::getrusage(who, value.as_mut_ptr()) } != 0 {
        return Err(os_error("getrusage"));
    }
    Ok(unsafe { value.assume_init() })
}
fn micros(value: libc::timeval) -> f64 {
    const MICROS_PER_SECOND: f64 = std::time::Duration::from_secs(1).as_micros() as f64;
    value.tv_sec as f64 * MICROS_PER_SECOND + value.tv_usec as f64
}
pub(crate) fn thread_rusage() -> libc::c_int {
    // macOS has no RUSAGE_THREAD; the process total is the closest portable
    // approximation and is only used for the diagnostic threadCpuUsage read.
    #[cfg(target_os = "macos")]
    {
        libc::RUSAGE_SELF
    }
    #[cfg(not(target_os = "macos"))]
    {
        libc::RUSAGE_THREAD
    }
}

/// `[user, system]` CPU time in microseconds.
fn cpu_values(who: libc::c_int) -> Result<[f64; 2], RootedError> {
    let usage = usage(who)?;
    Ok([micros(usage.ru_utime), micros(usage.ru_stime)])
}

fn cpu(c: &mut Context<'_>, args: &[RootId], who: libc::c_int) -> Result<RootId, RootedError> {
    let target = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("CPU metrics result is absent"))?;
    write_values(c, target, &cpu_values(who)?)?;
    Ok(c.undefined())
}
pub(crate) fn process_cpu(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    cpu(c, args, libc::RUSAGE_SELF)
}
pub(crate) fn thread_cpu(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    cpu(c, args, thread_rusage())
}
/// `process.resourceUsage()`'s fields, in the binding's value order.
const RESOURCE_FIELDS: [&str; 16] = [
    "userCPUTime",
    "systemCPUTime",
    "maxRSS",
    "sharedMemorySize",
    "unsharedDataSize",
    "unsharedStackSize",
    "minorPageFault",
    "majorPageFault",
    "swappedOut",
    "fsRead",
    "fsWrite",
    "ipcSent",
    "ipcReceived",
    "signalsCount",
    "voluntaryContextSwitches",
    "involuntaryContextSwitches",
];

fn resource_values() -> Result<[f64; RESOURCE_FIELDS.len()], RootedError> {
    let usage = usage(libc::RUSAGE_SELF)?;
    // Linux getrusage reports max RSS in KiB; macOS reports bytes. Node's public
    // API is KiB on every platform, so convert Darwin's value here.
    const BYTES_PER_KIB: f64 = 1024.0;
    let max_rss = if cfg!(target_os = "macos") {
        usage.ru_maxrss as f64 / BYTES_PER_KIB
    } else {
        usage.ru_maxrss as f64
    };
    Ok([
        micros(usage.ru_utime),
        micros(usage.ru_stime),
        max_rss,
        usage.ru_ixrss as f64,
        usage.ru_idrss as f64,
        usage.ru_isrss as f64,
        usage.ru_minflt as f64,
        usage.ru_majflt as f64,
        usage.ru_nswap as f64,
        usage.ru_inblock as f64,
        usage.ru_oublock as f64,
        usage.ru_msgsnd as f64,
        usage.ru_msgrcv as f64,
        usage.ru_nsignals as f64,
        usage.ru_nvcsw as f64,
        usage.ru_nivcsw as f64,
    ])
}

pub(crate) fn resources(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("resource metrics result is absent"))?;
    write_values(c, target, &resource_values()?)?;
    Ok(c.undefined())
}
/// The process's resident set from `/proc/self/statm`, in bytes.
#[cfg(target_os = "linux")]
pub(crate) fn resident_bytes() -> Result<f64, RootedError> {
    let text = std::fs::read_to_string("/proc/self/statm")
        .map_err(|error| RootedError::host(error.to_string()))?;
    let pages = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| RootedError::host("invalid /proc/self/statm resident pages"))?;
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page_size <= 0 {
        return Err(os_error("sysconf(_SC_PAGESIZE)"));
    }
    Ok(pages as f64 * page_size as f64)
}

/// The process's resident set from Mach's basic task info, in bytes.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub(crate) fn resident_bytes() -> Result<f64, RootedError> {
    let mut info = std::mem::MaybeUninit::<libc::mach_task_basic_info>::uninit();
    let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
    // SAFETY: `info` points at a `mach_task_basic_info` and `count` is its
    // natural_t word count, as `task_info` requires.
    let status = unsafe {
        libc::task_info(
            libc::mach_task_self(),
            libc::MACH_TASK_BASIC_INFO,
            info.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return Err(RootedError::host(format!("task_info: {status}")));
    }
    // task_info initializes the complete result on success.
    Ok(unsafe { info.assume_init() }.resident_size as f64)
}
pub(crate) fn rss(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.number(resident_bytes()?))
}
/// `binding.memoryUsage(values)` (src/node_process_methods.cc): fills `rss, heapTotal,
/// heapUsed, external, arrayBuffers`. ArrayBuffer backing stores are V8's only external
/// memory here, so `external` and `arrayBuffers` agree.
pub(crate) fn memory_usage(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let target = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("memory usage result is absent"))?;
    let values = memory_values(c)?;
    write_values(c, target, &values)?;
    Ok(c.undefined())
}

/// `process.memoryUsage()`'s fields, in the binding's value order.
const MEMORY_FIELDS: [&str; 5] = ["rss", "heapTotal", "heapUsed", "external", "arrayBuffers"];

fn memory_values(c: &mut Context<'_>) -> Result<[f64; MEMORY_FIELDS.len()], RootedError> {
    let heap = c.heap_memory_composition();
    let external = heap.array_buffer_bytes as f64;
    Ok([
        resident_bytes()?,
        heap.reserved_bytes() as f64,
        heap.used_bytes() as f64,
        external,
        external,
    ])
}

/// `{ field: value, ... }` in field order.
fn record(c: &mut Context<'_>, fields: &[&str], values: &[f64]) -> Result<RootId, RootedError> {
    let result = c.object_rooted()?;
    for (name, value) in fields.iter().zip(values) {
        let value = c.number(*value);
        define(c, result, name, value)?;
    }
    Ok(result)
}

/// `process.memoryUsage()`.
pub(crate) fn public_memory_usage(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let values = memory_values(c)?;
    record(c, &MEMORY_FIELDS, &values)
}

/// `process.resourceUsage()`.
pub(crate) fn public_resource_usage(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    record(c, &RESOURCE_FIELDS, &resource_values()?)
}

/// Defines Node's wrapped process methods on `process`.
pub(crate) fn define_methods(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    functions(c, process, &WRAPPED_METHODS)?;
    let memory_usage = get(c, process, "memoryUsage")?;
    let rss = c.host_function_named(
        crate::host::shared_vm::operation!("processMetricsRss"),
        "rss",
    )?;
    define(c, memory_usage, "rss", rss)
}

/// The process methods Node's `wrapProcessMethods` makes over the native binding.
const WRAPPED_METHODS: [(&str, crate::host::shared_vm::MarkedOperation); 5] = [
    (
        "cpuUsage",
        crate::host::shared_vm::marked_operation!("processCpuUsage"),
    ),
    (
        "threadCpuUsage",
        crate::host::shared_vm::marked_operation!("processThreadCpuUsage"),
    ),
    (
        "memoryUsage",
        crate::host::shared_vm::marked_operation!("processMemoryUsage"),
    ),
    (
        "resourceUsage",
        crate::host::shared_vm::marked_operation!("processResourceUsage"),
    ),
    (
        "execve",
        crate::host::shared_vm::marked_operation!("processExecvePublic"),
    ),
];
