//! Darwin facts follow libuv's `darwin.c`, which is the authority for every
//! value Node reports on that platform.
use super::{CpuInfo, CpuTimes};
use std::ffi::CStr;

const LIBUV_MODEL_BUFFER_BYTES: usize = 512;
const MILLISECONDS_PER_SECOND: u64 = 1000;
const HERTZ_PER_MEGAHERTZ: u64 = 1_000_000;
// Apple does not publish hw.cpufrequency on Apple silicon; libuv substitutes
// its 2.4 GHz nominal value rather than reporting zero.
const APPLE_SILICON_NOMINAL_HERTZ: u64 = 2_400_000_000;
const ABSENT_FREQUENCY_HERTZ: u64 = 0;
// `host_processor_info` returns one flat run of tick counters per CPU.
const CPU_LOAD_FIELDS: usize = libc::CPU_STATE_MAX as usize;

/// Read a `sysctlbyname` value, returning the number of bytes the kernel wrote.
/// String values shrink to their length, so callers that need a fixed-size
/// record compare the answer with `size_of::<T>()`.
pub(super) fn darwin_sysctl<T>(name: &CStr, out: &mut T) -> Option<usize> {
    let mut size = std::mem::size_of::<T>();
    let read = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (out as *mut T).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (read == 0).then_some(size)
}

/// Variable-length kernel text, including its terminating NUL, as sysinfo reads it.
pub(crate) fn system_text(name: &CStr) -> Option<String> {
    let mut size = 0;
    // SAFETY: query the required size, then supply that many bytes for the same key.
    if unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    let mut bytes = vec![0_u8; size];
    if unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    bytes.truncate(size);
    if let Some(end) = bytes.iter().position(|&byte| byte == 0) {
        bytes.truncate(end);
    }
    String::from_utf8(bytes).ok()
}

/// Preserve the fallback OS facade's integer-second sysinfo clock. Node's Unix binding
/// has its separate libuv-compatible fractional clock (`os_binding_shared_vm`).
pub(crate) fn coarse_uptime_seconds() -> u64 {
    let mut boot: libc::timeval = unsafe { std::mem::zeroed() };
    darwin_sysctl(c"kern.boottime", &mut boot);
    unsafe { libc::difftime(libc::time(std::ptr::null_mut()), boot.tv_sec) as u64 }
}

/// libc marks the Mach ports deprecated only to point at the `mach2` crate; they
/// remain the authority for the statistics Node reports.
#[allow(deprecated)]
fn mach_host_port() -> libc::mach_port_t {
    unsafe { libc::mach_host_self() }
}

/// Release the processor-info array `host_processor_info` allocated in the task.
#[allow(deprecated)]
fn release_processor_info(info: libc::processor_info_array_t, entries: libc::natural_t) {
    let bytes = entries as usize * std::mem::size_of::<libc::integer_t>();
    unsafe { libc::vm_deallocate(libc::mach_task_self(), info as libc::vm_address_t, bytes) };
}

pub(super) fn darwin_vm_statistics() -> Option<libc::vm_statistics64> {
    let mut statistics = unsafe { std::mem::zeroed::<libc::vm_statistics64>() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let status = unsafe {
        libc::host_statistics64(
            mach_host_port(),
            libc::HOST_VM_INFO64,
            std::ptr::addr_of_mut!(statistics).cast(),
            &mut count,
        )
    };
    (status == libc::KERN_SUCCESS).then_some(statistics)
}

/// The kernel counts pages; `sysconf` owns the page size Node multiplies by.
pub(super) fn page_size_bytes() -> u64 {
    const FALLBACK_PAGE_BYTES: u64 = 4096;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page > 0 {
        page as u64
    } else {
        FALLBACK_PAGE_BYTES
    }
}

/// The advertised CPU brand string, falling back to the hardware model.
fn cpu_model() -> Option<String> {
    let mut model = [0 as libc::c_char; LIBUV_MODEL_BUFFER_BYTES];
    if darwin_sysctl(c"machdep.cpu.brand_string", &mut model).is_none()
        && darwin_sysctl(c"hw.model", &mut model).is_none()
    {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(model.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// The published CPU frequency in hertz, or libuv's nominal value when absent.
fn cpu_frequency_hertz() -> u64 {
    let mut frequency = ABSENT_FREQUENCY_HERTZ;
    if darwin_sysctl(c"hw.cpufrequency", &mut frequency).is_none()
        || frequency == ABSENT_FREQUENCY_HERTZ
    {
        frequency = APPLE_SILICON_NOMINAL_HERTZ;
    }
    frequency
}

/// Milliseconds per kernel clock tick.
fn tick_milliseconds() -> Option<u64> {
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks_per_second <= 0 {
        return None;
    }
    Some(MILLISECONDS_PER_SECOND / ticks_per_second.unsigned_abs())
}

/// The per-CPU load records `host_processor_info` allocated, with their count and size.
fn cpu_loads() -> Option<(
    libc::natural_t,
    libc::processor_info_array_t,
    libc::mach_msg_type_number_t,
)> {
    let mut count = 0 as libc::natural_t;
    let mut loads: libc::processor_info_array_t = std::ptr::null_mut();
    let mut load_size = 0 as libc::mach_msg_type_number_t;
    let status = unsafe {
        libc::host_processor_info(
            mach_host_port(),
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut count,
            &mut loads,
            &mut load_size,
        )
    };
    (status == libc::KERN_SUCCESS).then_some((count, loads, load_size))
}

/// The record of CPU `index` in the flat load array, scaled to milliseconds.
fn cpu_info(
    loads: libc::processor_info_array_t,
    index: usize,
    model: &str,
    frequency: u64,
    tick_milliseconds: u64,
) -> CpuInfo {
    let load = unsafe {
        *loads
            .add(index * CPU_LOAD_FIELDS)
            .cast::<libc::processor_cpu_load_info>()
    };
    let tick = |state: libc::c_int| u64::from(load.cpu_ticks[state as usize]) * tick_milliseconds;
    CpuInfo {
        model: model.to_owned(),
        speed: frequency / HERTZ_PER_MEGAHERTZ,
        times: CpuTimes {
            user: tick(libc::CPU_STATE_USER),
            nice: tick(libc::CPU_STATE_NICE),
            sys: tick(libc::CPU_STATE_SYSTEM),
            idle: tick(libc::CPU_STATE_IDLE),
            irq: 0,
        },
    }
}

/// Darwin CPU facts use libuv's `PROCESSOR_CPU_LOAD_INFO` tick counters scaled
/// to milliseconds, the advertised brand string and published frequency.
pub(crate) fn cpus() -> Vec<CpuInfo> {
    let Some(model) = cpu_model() else {
        return Vec::new();
    };
    let frequency = cpu_frequency_hertz();
    let Some(tick_milliseconds) = tick_milliseconds() else {
        return Vec::new();
    };
    let Some((count, loads, load_size)) = cpu_loads() else {
        return Vec::new();
    };
    let cpus = (0..count as usize)
        .map(|index| cpu_info(loads, index, &model, frequency, tick_milliseconds))
        .collect();
    release_processor_info(loads, load_size);
    cpus
}

/// libuv asks for the active, then logical, then total CPU count on Darwin.
pub(crate) fn available_parallelism() -> u64 {
    const FALLBACK_PARALLELISM: u64 = 1;
    for name in [c"hw.activecpu", c"hw.logicalcpu", c"hw.ncpu"] {
        let mut count = 0 as libc::c_int;
        // libuv accepts only a full-width, positive answer.
        if darwin_sysctl(name, &mut count) == Some(std::mem::size_of_val(&count)) && count > 0 {
            return count as u64;
        }
    }
    FALLBACK_PARALLELISM
}
