//! Native OS facts consumed by the unmodified configured Node OS module.
//!
//! Every operation mirrors the source libuv reads for Node on the host
//! platform, so the projected values keep Node's identities and units.
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{arg, Context};
use quench_runtime::{RootId, RootedError};
use std::ffi::CStr;

fn text(c: &mut Context<'_>, object: RootId, name: &str, value: &str) -> Result<(), RootedError> {
    let value = c.string_rooted(value);
    let install_key = c.string_rooted(name);
    install_members(
        c,
        object,
        &[Member::Data(
            Key::Rooted(install_key),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[value],
    )
}
fn number(c: &mut Context<'_>, object: RootId, name: &str, value: f64) -> Result<(), RootedError> {
    let value = c.number(value);
    let install_key = c.string_rooted(name);
    install_members(
        c,
        object,
        &[Member::Data(
            Key::Rooted(install_key),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[value],
    )
}
fn binding(
    c: &mut Context<'_>,
    functions: &[(&str, quench_runtime::HostFunctionId)],
) -> Result<RootId, RootedError> {
    let result = c.object_rooted()?;
    define_functions(c, result, functions)?;
    Ok(result)
}
fn define_functions(
    c: &mut Context<'_>,
    object: RootId,
    functions: &[(&str, quench_runtime::HostFunctionId)],
) -> Result<(), RootedError> {
    for &(name, operation) in functions {
        let function = c.host_function_named(operation, "")?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            object,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    Ok(())
}
pub(crate) fn os_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:os", build_os_binding)
}
pub(crate) fn credentials_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        c,
        "\0binding:credentials",
        build_credentials_binding,
    )
}
pub(crate) fn constants(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(
        c,
        "\0binding:os.constants",
        build_constants,
    )
}
fn build_os_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let result = binding(c, &os_host_functions())?;
    define_functions(c, result, &os_system_functions())?;
    let endian = c.boolean(cfg!(target_endian = "big"));
    install_members(
        c,
        result,
        &[Member::Data(
            Key::Name("isBigEndian"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[endian],
    )?;
    Ok(result)
}
/// The `os` binding's host-facts functions, in Node's binding order.
fn os_host_functions() -> [(&'static str, quench_runtime::HostFunctionId); 7] {
    [
        (
            "getAvailableParallelism",
            crate::host::shared_vm::operation!("osAvailableParallelism"),
        ),
        (
            "getCPUs",
            crate::host::shared_vm::operation!("osBindingCpus"),
        ),
        (
            "getFreeMem",
            crate::host::shared_vm::operation!("osFreemem"),
        ),
        (
            "getHomeDirectory",
            crate::host::shared_vm::operation!("osBindingHome"),
        ),
        (
            "getHostname",
            crate::host::shared_vm::operation!("osBindingHostname"),
        ),
        (
            "getInterfaceAddresses",
            crate::host::shared_vm::operation!("osBindingInterfaces"),
        ),
        (
            "getLoadAvg",
            crate::host::shared_vm::operation!("osBindingLoadavg"),
        ),
    ]
}
/// The `os` binding's system-information and priority functions, after the host facts.
fn os_system_functions() -> [(&'static str, quench_runtime::HostFunctionId); 6] {
    [
        (
            "getPriority",
            crate::host::shared_vm::operation!("osBindingGetPriority"),
        ),
        (
            "getOSInformation",
            crate::host::shared_vm::operation!("osBindingInformation"),
        ),
        (
            "getTotalMem",
            crate::host::shared_vm::operation!("osTotalmem"),
        ),
        (
            "getUserInfo",
            crate::host::shared_vm::operation!("osBindingUserInfo"),
        ),
        (
            "getUptime",
            crate::host::shared_vm::operation!("osBindingUptime"),
        ),
        (
            "setPriority",
            crate::host::shared_vm::operation!("osBindingSetPriority"),
        ),
    ]
}
fn build_credentials_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let binding = binding(
        c,
        &[(
            "getTempDir",
            crate::host::shared_vm::operation!("osBindingTempdir"),
        )],
    )?;
    let supported = c.boolean(cfg!(unix));
    install_members(
        c,
        binding,
        &[Member::Data(
            Key::Name("implementsPosixCredentials"),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[supported],
    )?;
    Ok(binding)
}
fn system_error(
    c: &mut Context<'_>,
    ctx: RootId,
    errno: i32,
    syscall: &str,
) -> Result<(), RootedError> {
    let code = super::util_system_error_shared_vm::system_error_name(-f64::from(errno));
    number(c, ctx, "errno", -f64::from(errno))?;
    text(c, ctx, "code", &code)?;
    // libc's message is copied before any other host operation can overwrite it.
    let message = unsafe { CStr::from_ptr(libc::strerror(errno)) }
        .to_string_lossy()
        .to_lowercase();
    text(c, ctx, "message", &message)?;
    text(c, ctx, "syscall", syscall)
}
macro_rules! define_os_fn {
    ($name:ident, $c:ident, $args:ident, $body:block) => {
        pub(crate) fn $name($c: &mut Context<'_>, _: RootId, $args: &[RootId]) -> Result<RootId, RootedError> $body
    };
}
#[path = "os_binding_shared_vm/constants.rs"]
mod constants;
#[path = "os_binding_shared_vm/network.rs"]
mod network;
use constants::build_constants;
pub(crate) use network::interfaces;

define_os_fn!(available_parallelism, c, _args, {
    Ok(c.number(super::os_facts::available_parallelism() as f64))
});
define_os_fn!(cpus, c, _args, {
    let mut result = Vec::new();
    for cpu in super::os_facts::cpus() {
        result.push(c.string_rooted(&cpu.model));
        for value in [
            cpu.speed,
            cpu.times.user,
            cpu.times.nice,
            cpu.times.sys,
            cpu.times.idle,
            cpu.times.irq,
        ] {
            result.push(c.number(value as f64));
        }
    }
    c.array_rooted(&result)
});
define_os_fn!(information, c, args, {
    let mut info = unsafe { std::mem::zeroed::<libc::utsname>() };
    if unsafe { libc::uname(&mut info) } != 0 {
        let errno = std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO);
        let ctx = arg(c, args, args.len().saturating_sub(1));
        system_error(c, ctx, errno, "uv_os_uname")?;
        return Ok(c.undefined());
    }
    let result = [&info.sysname, &info.version, &info.release, &info.machine].map(|value| {
        let value = unsafe { CStr::from_ptr(value.as_ptr()) }.to_string_lossy();
        c.string_rooted(&value)
    });
    c.array_rooted(&result)
});
define_os_fn!(tempdir, c, _args, {
    Ok(c.string_rooted(&super::os_facts::temporary_directory()))
});
define_os_fn!(hostname, c, args, {
    // Linux HOST_NAME_MAX plus the terminating byte.
    const HOSTNAME_BUFFER_BYTES: usize = 256;
    let mut bytes = [0u8; HOSTNAME_BUFFER_BYTES];
    if unsafe { libc::gethostname(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
        let errno = std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO);
        let ctx = arg(c, args, 0);
        system_error(c, ctx, errno, "uv_os_gethostname")?;
        return Ok(c.undefined());
    }
    let length = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    Ok(c.string_rooted(&String::from_utf8_lossy(&bytes[..length])))
});
/// Node's `os.loadavg()` always reports the one, five and fifteen minute averages.
const LOAD_AVERAGE_SAMPLES: usize = 3;

/// libuv leaves the caller's buffer alone when the platform read fails.
#[cfg(target_os = "linux")]
fn read_load_averages(averages: &mut [f64; LOAD_AVERAGE_SAMPLES]) -> bool {
    if let Some(parsed) = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|source| {
            source
                .split_whitespace()
                .take(averages.len())
                .map(str::parse::<f64>)
                .collect::<Result<Vec<_>, _>>()
                .ok()
        })
        .filter(|parsed| parsed.len() == averages.len())
    {
        averages.copy_from_slice(&parsed);
    } else {
        let mut info = unsafe { std::mem::zeroed::<libc::sysinfo>() };
        if unsafe { libc::sysinfo(&mut info) } == 0 {
            const LINUX_LOAD_FIXED_POINT_SCALE: f64 = 65536.0;
            for (average, value) in averages.iter_mut().zip(info.loads) {
                *average = value as f64 / LINUX_LOAD_FIXED_POINT_SCALE;
            }
        }
    }
    true
}

/// Darwin exposes the same fixed-point averages libuv reads through
/// `CTL_VM`/`VM_LOADAVG`; `getloadavg` is the portable spelling of that read.
#[cfg(target_os = "macos")]
fn read_load_averages(averages: &mut [f64; LOAD_AVERAGE_SAMPLES]) -> bool {
    const LOAD_AVERAGE_SAMPLES_ARGUMENT: libc::c_int = LOAD_AVERAGE_SAMPLES as libc::c_int;
    let filled = unsafe { libc::getloadavg(averages.as_mut_ptr(), LOAD_AVERAGE_SAMPLES_ARGUMENT) };
    filled == LOAD_AVERAGE_SAMPLES_ARGUMENT
}

define_os_fn!(loadavg, c, args, {
    let mut averages = [0.0; LOAD_AVERAGE_SAMPLES];
    if read_load_averages(&mut averages) {
        let array = arg(c, args, 0);
        for (index, value) in averages.into_iter().enumerate() {
            let key = c.string_rooted(&index.to_string());
            let value = c.number(value);
            c.set_property_rooted(array, key, value, array)?;
        }
    }
    Ok(c.undefined())
});
// The CLI runs its logical main JavaScript thread on a large-stack worker.
// pid zero still denotes the CLI process, including calls using process.pid.
fn priority_pid(c: &mut Context<'_>, value: RootId) -> libc::id_t {
    let pid = c
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as i32;
    if pid == 0 {
        unsafe { libc::getpid() as libc::id_t }
    } else {
        pid as libc::id_t
    }
}
/// libuv distinguishes a legitimate -1 nice value from a failed call by
/// clearing errno first; each libc exposes that thread-local separately.
#[cfg(target_os = "linux")]
fn errno_location() -> *mut libc::c_int {
    unsafe { libc::__errno_location() }
}
#[cfg(target_os = "macos")]
fn errno_location() -> *mut libc::c_int {
    unsafe { libc::__error() }
}
define_os_fn!(get_priority, c, args, {
    let pid = arg(c, args, 0);
    let pid = priority_pid(c, pid);
    // -1 is a valid nice value; errno distinguishes it from a failed call.
    unsafe {
        *errno_location() = 0;
    }
    let priority = unsafe { libc::getpriority(libc::PRIO_PROCESS, pid) };
    let errno = unsafe { *errno_location() };
    if errno != 0 {
        let ctx = arg(c, args, 1);
        system_error(c, ctx, errno, "uv_os_getpriority")?;
        return Ok(c.undefined());
    }
    Ok(c.number(f64::from(priority)))
});
define_os_fn!(set_priority, c, args, {
    let pid = arg(c, args, 0);
    let pid = priority_pid(c, pid);
    let priority = arg(c, args, 1);
    let priority = c
        .rooted_value(priority)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as i32;
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, pid, priority) } != 0 {
        let errno = std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO);
        let ctx = arg(c, args, 2);
        system_error(c, ctx, errno, "uv_os_setpriority")?;
        return Ok(c.number(-f64::from(errno)));
    }
    if pid == unsafe { libc::getpid() as libc::id_t } {
        // Keep future guest-created children on the logical process's niceness.
        // This worker is an implementation detail; only the requested kernel
        // operation determines the public result.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, priority);
        }
    }
    Ok(c.number(0.0))
});
define_os_fn!(home, c, args, {
    use std::os::unix::ffi::OsStrExt;
    if let Some(home) = std::env::var_os("HOME") {
        return Ok(c.string_rooted(&String::from_utf8_lossy(home.as_bytes())));
    }
    match super::os_facts::user_info() {
        Ok(user) => Ok(c.string_rooted(&String::from_utf8_lossy(&user.homedir))),
        Err(errno) => {
            let ctx = arg(c, args, 0);
            system_error(c, ctx, errno, "uv_os_homedir")?;
            Ok(c.undefined())
        }
    }
});
define_os_fn!(user_info, c, args, {
    let options = arg(c, args, 0);
    let encoding = if c.is_object_rooted(options)? {
        let key = c.string_rooted("encoding");
        let value = c.get_property_rooted(options, key)?;
        c.string_text(value)?
    } else {
        None
    };
    let encoding = encoding
        .as_deref()
        .and_then(|name| {
            if name.eq_ignore_ascii_case("buffer") {
                Some("buffer")
            } else {
                super::buffer_codec::canonical_encoding(name)
            }
        })
        .unwrap_or("utf8");
    let user = match super::os_facts::user_info() {
        Ok(user) => user,
        Err(errno) => {
            let ctx = arg(c, args, 1);
            system_error(c, ctx, errno, "uv_os_get_passwd")?;
            return Ok(c.undefined());
        }
    };
    let result = c.object_rooted()?;
    number(c, result, "uid", f64::from(user.uid))?;
    number(c, result, "gid", f64::from(user.gid))?;
    for (key, bytes) in [
        ("username", user.username),
        ("homedir", user.homedir),
        ("shell", user.shell),
    ] {
        let value = if encoding == "buffer" {
            super::buffer_shared_vm::from_bytes(c, &bytes)?
        } else {
            let units = super::buffer_codec::decode_units(&bytes, encoding);
            c.string_units_rooted(&units)
        };
        let install_key = c.string_rooted(key);
        install_members(
            c,
            result,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(result)
});
/// libuv reads `/proc/uptime`, then falls back to the boot-time clock.
#[cfg(target_os = "linux")]
fn system_uptime() -> Result<f64, i32> {
    if let Some(value) = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|source| {
            source
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<f64>().ok())
        })
    {
        return Ok(value);
    }
    let mut time = unsafe { std::mem::zeroed::<libc::timespec>() };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) } != 0 {
        return Err(std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO));
    }
    Ok(time.tv_sec as f64)
}

/// libuv reports whole seconds elapsed since `kern.boottime`.
#[cfg(target_os = "macos")]
fn system_uptime() -> Result<f64, i32> {
    let mut boot = unsafe { std::mem::zeroed::<libc::timeval>() };
    let mut size = std::mem::size_of_val(&boot);
    let mut mib = [libc::CTL_KERN, libc::KERN_BOOTTIME];
    let status = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as libc::c_uint,
            std::ptr::addr_of_mut!(boot).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO));
    }
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    Ok((now - boot.tv_sec) as f64)
}

define_os_fn!(uptime, c, args, {
    match system_uptime() {
        Ok(seconds) => Ok(c.number(seconds)),
        Err(errno) => {
            let ctx = arg(c, args, 0);
            system_error(c, ctx, errno, "uv_uptime")?;
            Ok(c.undefined())
        }
    }
});
