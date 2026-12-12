#[cfg(target_os = "macos")]
mod darwin;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
pub(crate) use darwin::{available_parallelism, coarse_uptime_seconds, cpus, system_text};
#[cfg(target_os = "macos")]
use darwin::{darwin_sysctl, darwin_vm_statistics, page_size_bytes};
#[cfg(target_os = "linux")]
pub(crate) use linux::{available_parallelism, cpus};

pub(crate) fn type_str() -> String {
    if cfg!(target_os = "macos") {
        "Darwin".into()
    } else if cfg!(target_os = "linux") {
        "Linux".into()
    } else if cfg!(target_os = "windows") {
        "Windows_NT".into()
    } else {
        "Unknown".into()
    }
}

pub(crate) struct MemoryInfo {
    #[cfg(not(target_os = "macos"))]
    pub(crate) total: u64,
    pub(crate) available: u64,
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn memory_info() -> MemoryInfo {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    MemoryInfo {
        total: system.total_memory(),
        available: system.available_memory(),
    }
}
/// The same Darwin counters as sysinfo 0.32.1, without constructing its process/CPU backend.
#[cfg(target_os = "macos")]
pub(crate) fn memory_info() -> MemoryInfo {
    let available = darwin_vm_statistics().map_or(0, |statistics| {
        u64::from(statistics.free_count)
            .saturating_add(u64::from(statistics.inactive_count))
            .saturating_add(u64::from(statistics.purgeable_count))
            .saturating_sub(u64::from(statistics.compressor_page_count))
            .saturating_mul(page_size_bytes())
    });
    MemoryInfo { available }
}
/// Physical memory in bytes, from the platform backend.
#[cfg(not(target_os = "macos"))]
pub(crate) fn total_memory_bytes() -> u64 {
    memory_info().total
}

/// libuv and sysinfo both read hw.memsize; this fact needs no other VM counters.
#[cfg(target_os = "macos")]
pub(crate) fn total_memory_bytes() -> u64 {
    let mut total = 0_u64;
    darwin_sysctl(c"hw.memsize", &mut total);
    total
}

/// Node's `os.freemem` follows libuv: Darwin reports the kernel's free page
/// count, Linux reports the memory sysinfo considers available.
#[cfg(target_os = "macos")]
pub(crate) fn free_memory_bytes() -> u64 {
    let Some(statistics) = darwin_vm_statistics() else {
        return 0;
    };
    // `vm_statistics64` is packed, so the counter is read without forming a reference.
    let free_count = unsafe { std::ptr::addr_of!(statistics.free_count).read_unaligned() };
    u64::from(free_count) * page_size_bytes()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn free_memory_bytes() -> u64 {
    memory_info().available
}

/// Node's credentials binding skips empty variables and removes one trailing
/// slash. This differs from both Rust's temp_dir and libuv's uv_os_tmpdir.
#[cfg(unix)]
pub(crate) fn temporary_directory() -> String {
    use std::os::unix::ffi::OsStrExt;

    let directory = ["TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty());
    let Some(directory) = directory else {
        return "/tmp".to_owned();
    };
    let mut bytes = directory.as_bytes();
    if bytes.len() > 1 && bytes.last() == Some(&b'/') {
        bytes = &bytes[..bytes.len() - 1];
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) struct CpuInfo {
    pub(crate) model: String,
    pub(crate) speed: u64,
    pub(crate) times: CpuTimes,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) struct CpuTimes {
    pub(crate) user: u64,
    pub(crate) nice: u64,
    pub(crate) sys: u64,
    pub(crate) idle: u64,
    pub(crate) irq: u64,
}

#[cfg(unix)]
pub(crate) struct UserInfo {
    pub(crate) uid: libc::uid_t,
    pub(crate) gid: libc::gid_t,
    pub(crate) username: Vec<u8>,
    pub(crate) homedir: Vec<u8>,
    pub(crate) shell: Vec<u8>,
}

/// Copy the reentrant libc record before releasing its caller-owned storage.
#[cfg(unix)]
pub(crate) fn user_info() -> Result<UserInfo, i32> {
    let mut capacity = INITIAL_PASSWD_BUFFER_BYTES;
    loop {
        if let Some(info) = lookup_passwd(capacity)? {
            return Ok(info);
        }
        capacity = capacity.checked_mul(CAPACITY_GROWTH).ok_or(libc::ENOMEM)?;
    }
}

#[cfg(unix)]
const INITIAL_PASSWD_BUFFER_BYTES: usize = 2000; // libuv's initial record capacity.
/// Each retry after `ERANGE` (a buffer too small) doubles the passwd buffer.
const CAPACITY_GROWTH: usize = 2;

/// `getpwuid_r` for the effective user, retried across signal interruption.
#[cfg(unix)]
fn getpwuid_retry(
    record: &mut libc::passwd,
    storage: &mut [u8],
    result: &mut *mut libc::passwd,
) -> libc::c_int {
    loop {
        let status = unsafe {
            libc::getpwuid_r(
                libc::geteuid(),
                record,
                storage.as_mut_ptr().cast(),
                storage.len(),
                result,
            )
        };
        if status != libc::EINTR {
            return status;
        }
    }
}

/// One `getpwuid_r` lookup with a `capacity`-byte buffer; `None` when that buffer is too small.
#[cfg(unix)]
fn lookup_passwd(capacity: usize) -> Result<Option<UserInfo>, i32> {
    use std::ffi::CStr;
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(capacity)
        .map_err(|_| libc::ENOMEM)?;
    storage.resize(capacity, 0u8);
    let mut record = unsafe { std::mem::zeroed::<libc::passwd>() };
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    let status = getpwuid_retry(&mut record, &mut storage, &mut result);
    if status == libc::ERANGE {
        return Ok(None);
    }
    if status != 0 {
        return Err(status);
    }
    if result.is_null() {
        return Err(libc::ENOENT);
    }
    Ok(Some(UserInfo {
        uid: record.pw_uid,
        gid: record.pw_gid,
        username: unsafe { CStr::from_ptr(record.pw_name) }
            .to_bytes()
            .to_vec(),
        homedir: unsafe { CStr::from_ptr(record.pw_dir) }.to_bytes().to_vec(),
        shell: unsafe { CStr::from_ptr(record.pw_shell) }
            .to_bytes()
            .to_vec(),
    }))
}
