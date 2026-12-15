//! The report's `header`: what made the report and when, the process that wrote it, the
//! software it ran with, and the host, CPUs and network interfaces it ran on.
use crate::modules::host_members::{define_data, define_value};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;
use crate::modules::js::{Context, node_state};
use quench_runtime::{RootId, RootedError};

/// src/node_report.cc's `NODE_REPORT_VERSION`.
const REPORT_VERSION: f64 = 5.0;
/// `process.release`'s members in the report's order.
const RELEASE_ORDER: [&str; 3] = ["name", "headersUrl", "sourceUrl"];
/// The report's OS members and their positions in the binding's `uname` record
/// (`[sysname, version, release, machine]`).
const UNAME_MEMBERS: [(&str, usize); 4] = [
    ("osName", 0),
    ("osRelease", 2),
    ("osVersion", 1),
    ("osMachine", 3),
];

/// What made a report (`header.trigger`).
#[derive(Clone, Copy)]
pub(super) enum Trigger {
    GetReport,
    Api,
    Signal,
}
impl Trigger {
    fn name(self) -> &'static str {
        match self {
            Self::GetReport => "GetReport",
            Self::Api => "API",
            Self::Signal => "Signal",
        }
    }
}

/// The wall clock as local time, with the epoch milliseconds it was read at.
pub(super) struct LocalTime {
    pub(super) year: i32,
    pub(super) month: u32,
    pub(super) day: u32,
    pub(super) hour: u32,
    pub(super) minute: u32,
    pub(super) second: u32,
    pub(super) epoch_millis: u128,
}
impl LocalTime {
    pub(super) fn now() -> Self {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let seconds = elapsed.as_secs() as libc::time_t;
        // SAFETY: localtime_r fills the zeroed tm it is given.
        let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
        unsafe { libc::localtime_r(&seconds, &mut tm) };
        const TM_YEAR_BASE: i32 = 1900;
        Self {
            year: tm.tm_year + TM_YEAR_BASE,
            month: (tm.tm_mon + 1) as u32,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: tm.tm_sec as u32,
            epoch_millis: elapsed.as_millis(),
        }
    }
}

pub(super) fn thread_id(context: &mut Context<'_>) -> u64 {
    node_state(context)
        .borrow()
        .modules
        .messaging
        .context
        .as_ref()
        .map_or(0, |worker| worker.thread_id)
}

/// The report's `header` object.
pub(super) fn header(
    context: &mut Context<'_>,
    event: &str,
    trigger: Trigger,
    filename: Option<&str>,
) -> Result<RootId, RootedError> {
    let header = context.object_rooted()?;
    header_event(context, header, event, trigger, filename)?;
    header_process(context, header)?;
    header_software(context, header)?;
    header_host(context, header)?;
    Ok(header)
}

/// The report's version, what made it and its file name, and the time it was dumped.
fn header_event(
    context: &mut Context<'_>,
    header: RootId,
    event: &str,
    trigger: Trigger,
    filename: Option<&str>,
) -> Result<(), RootedError> {
    number(context, header, "reportVersion", REPORT_VERSION)?;
    string(context, header, "event", event)?;
    string(context, header, "trigger", trigger.name())?;
    let filename = match filename {
        Some(name) => context.string_rooted(name),
        None => context.null(),
    };
    define_data(context, header, &[(Key::Name("filename"), filename)], Attrs::ENUMERABLE)?;
    let time = LocalTime::now();
    let stamp = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    );
    string(context, header, "dumpEventTime", &stamp)?;
    string(
        context,
        header,
        "dumpEventTimeStamp",
        &time.epoch_millis.to_string(),
    )
}

/// The process that wrote the report: its ids, working directory and command line.
fn header_process(context: &mut Context<'_>, header: RootId) -> Result<(), RootedError> {
    number(context, header, "processId", f64::from(std::process::id()))?;
    let thread = thread_id(context);
    number(context, header, "threadId", thread as f64)?;
    let cwd = node_state(context).borrow().cwd.path();
    string(context, header, "cwd", &cwd.to_string_lossy())?;
    let command_line: Vec<RootId> = std::env::args()
        .map(|argument| context.string_rooted(&argument))
        .collect();
    let command_line = context.array_rooted(&command_line)?;
    define_data(context, header, &[(Key::Name("commandLine"), command_line)], Attrs::ENUMERABLE)?;
    string(
        context,
        header,
        "nodejsVersion",
        &format!("v{}", crate::modules::process_state::NODE_VERSION),
    )?;
    if let Some(version) = glibc_version() {
        string(context, header, "glibcVersionRuntime", &version)?;
    }
    number(context, header, "wordSize", f64::from(usize::BITS))?;
    string(
        context,
        header,
        "arch",
        crate::modules::process_state::architecture(),
    )?;
    string(
        context,
        header,
        "platform",
        &crate::modules::process_state::platform(),
    )
}

/// The versions of the components the process runs, and its `process.release`.
fn header_software(context: &mut Context<'_>, header: RootId) -> Result<(), RootedError> {
    let versions = context.object_rooted()?;
    for (name, version) in crate::modules::process_state::version_facts() {
        string(context, versions, name, version)?;
    }
    define_data(
        context,
        header,
        &[(Key::Name("componentVersions"), versions)],
        Attrs::ENUMERABLE,
    )?;
    let release = context.object_rooted()?;
    for member in RELEASE_ORDER {
        let (name, value) = crate::host::shared_vm::commonjs::RELEASE_MEMBERS
            .into_iter()
            .find(|(name, _)| *name == member)
            .expect("listed release member");
        string(context, release, name, value)?;
    }
    define_data(context, header, &[(Key::Name("release"), release)], Attrs::ENUMERABLE)
}

/// The host: the OS members, the CPUs, the network interfaces and the host name.
fn header_host(context: &mut Context<'_>, header: RootId) -> Result<(), RootedError> {
    let uname = crate::modules::os_shared_vm::checked(
        context,
        crate::modules::os_binding_shared_vm::information,
        &[],
    )?;
    for (name, index) in UNAME_MEMBERS {
        let value = context.get_named_property_rooted(uname, &index.to_string())?;
        define_value(context, header, name, value, Attrs::ENUMERABLE)?;
    }
    let cpus = cpus(context)?;
    define_data(context, header, &[(Key::Name("cpus"), cpus)], Attrs::ENUMERABLE)?;
    if !flag(context, Flag::ExcludeNetwork) {
        let interfaces = network_interfaces(context)?;
        define_data(
            context,
            header,
            &[(Key::Name("networkInterfaces"), interfaces)],
            Attrs::ENUMERABLE,
        )?;
    }
    let host = crate::modules::os_shared_vm::checked(
        context,
        crate::modules::os_binding_shared_vm::hostname,
        &[],
    )?;
    define_data(context, header, &[(Key::Name("host"), host)], Attrs::ENUMERABLE)
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn glibc_version() -> Option<String> {
    // SAFETY: glibc returns a static NUL-terminated version string.
    let version = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) };
    Some(version.to_string_lossy().into_owned())
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn glibc_version() -> Option<String> {
    None
}

/// `{ model, speed, user, nice, sys, idle, irq }` per CPU.
fn cpus(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let mut records = Vec::new();
    for cpu in crate::modules::os_facts::cpus() {
        let record = context.object_rooted()?;
        string(context, record, "model", &cpu.model)?;
        for (name, value) in [
            ("speed", cpu.speed),
            ("user", cpu.times.user),
            ("nice", cpu.times.nice),
            ("sys", cpu.times.sys),
            ("idle", cpu.times.idle),
            ("irq", cpu.times.irq),
        ] {
            number(context, record, name, value as f64)?;
        }
        records.push(record);
    }
    context.array_rooted(&records)
}

/// `{ name, internal, mac, address, netmask, family[, scopeid] }` per interface address.
fn network_interfaces(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let fields = crate::modules::os_shared_vm::checked(
        context,
        crate::modules::os_binding_shared_vm::interfaces,
        &[],
    )?;
    let fields = context.array_like_values_rooted(fields)?;
    let mut records = Vec::new();
    for interface in fields
        .as_chunks::<{ crate::modules::os_shared_vm::INTERFACE_FIELDS }>()
        .0
    {
        let record = context.object_rooted()?;
        let [name, address, netmask, family, mac, internal, scope] = interface;
        for (key, value) in [
            ("name", *name),
            ("internal", *internal),
            ("mac", *mac),
            ("address", *address),
            ("netmask", *netmask),
            ("family", *family),
        ] {
            define_value(context, record, key, value, Attrs::ENUMERABLE)?;
        }
        if context.to_number(*scope)? != crate::modules::os_shared_vm::NO_SCOPE {
            define_data(
                context,
                record,
                &[(Key::Name("scopeid"), *scope)],
                Attrs::ENUMERABLE,
            )?;
        }
        records.push(record);
    }
    context.array_rooted(&records)
}

/// One interface address's record, from its fields in the order `interfaces` reports them.
fn interface_record(
    context: &mut Context<'_>,
    interface: &[RootId; crate::modules::os_shared_vm::INTERFACE_FIELDS],
) -> Result<RootId, RootedError> {
    let [name, address, netmask, family, mac, internal, scope] = *interface;
    let record = context.object_rooted()?;
    for (key, value) in [
        ("name", name),
        ("internal", internal),
        ("mac", mac),
        ("address", address),
        ("netmask", netmask),
        ("family", family),
    ] {
        let install_key = context.string_rooted(key);
        define_data(
            context,
            record,
            &[(Key::Rooted(install_key), value)],
            Attrs::ENUMERABLE,
        )?;
    }
    if context.to_number(scope)? != crate::modules::os_shared_vm::NO_SCOPE {
        define_data(
            context,
            record,
            &[(Key::Name("scopeid"), scope)],
            Attrs::ENUMERABLE,
        )?;
    }
    Ok(record)
}
