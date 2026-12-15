//! `node:os` in Rust: lib/os.js over the native OS binding on Unix, and the host facts
//! `sysinfo` reports elsewhere.

const OS_INSTALL_OWNER: &str = "install os.";

use crate::modules::event_target_shared_vm::{
    Attr, Attrs, DataValue, FunctionName, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{node_state, set_checked, set_checked_string};
use quench_runtime::{NativeContext, RootId, RootedError};

#[cfg(unix)]
#[path = "os_shared_vm/exports.rs"]
mod exports;
#[path = "os_shared_vm/interfaces.rs"]
mod interfaces;
#[cfg(unix)]
#[path = "os_shared_vm/priority.rs"]
mod priority;

#[cfg(unix)]
use exports::{Export, Fact, HostFact, OwnFact, EXPORTS};
#[cfg(unix)]
use interfaces::network_interfaces;
pub(crate) use interfaces::network_interfaces_operation;
#[cfg(unix)]
pub(crate) use interfaces::{INTERFACE_FIELDS, NO_SCOPE};
#[cfg(unix)]
pub(crate) use priority::{get_priority, set_priority};

#[cfg(not(unix))]
pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    define_host_strings(context, module)?;
    define_host_operations(context, module)?;
    set_checked_string(
        context,
        module,
        "EOL",
        if cfg!(windows) { "\r\n" } else { "\n" },
        OS_INSTALL_OWNER,
    )?;
    set_checked_string(
        context,
        module,
        "devNull",
        if cfg!(windows) {
            "\\.\\nul"
        } else {
            "/dev/null"
        },
        OS_INSTALL_OWNER,
    )?;
    Ok(module)
}

/// The string exports of the non-Unix `os` module, each a host read of its own name.
#[cfg(not(unix))]
fn define_host_strings(context: &mut NativeContext<'_>, module: RootId) -> Result<(), RootedError> {
    for name in [
        "type", "platform", "arch", "release", "hostname", "homedir", "tmpdir",
    ] {
        let data = context.string_rooted(name);
        let function = context
            .host_function_with_data(crate::host::shared_vm::operation!("osString"), data)?;
        set_checked(context, module, name, function, OS_INSTALL_OWNER)?;
    }
    Ok(())
}

/// The operation exports of the non-Unix `os` module.
#[cfg(not(unix))]
fn define_host_operations(
    context: &mut NativeContext<'_>,
    module: RootId,
) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "totalmem",
            crate::host::shared_vm::marked_operation!("osTotalmem"),
        ),
        (
            "uptime",
            crate::host::shared_vm::marked_operation!("osUptime"),
        ),
        (
            "networkInterfaces",
            crate::host::shared_vm::marked_operation!("osNetworkInterfaces"),
        ),
    ] {
        let function = context.host_function(operation.id())?;
        set_checked(context, module, name, function, OS_INSTALL_OWNER)?;
    }
    Ok(())
}

pub(crate) fn string_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let name = context.host_function_data()?;
    let name = context.string_text(name)?.unwrap_or_default();
    let value = match name.as_str() {
        "type" => crate::modules::os_facts::type_str(),
        "platform" => node_platform().to_owned(),
        "arch" => node_arch().to_owned(),
        "homedir" => std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        _ => system_text(&name),
    };
    Ok(context.string_rooted(&value))
}

/// The host strings read from the system: release, hostname and temporary directory.
fn system_text(name: &str) -> String {
    match name {
        #[cfg(not(target_os = "macos"))]
        "release" => sysinfo::System::kernel_version().unwrap_or_default(),
        #[cfg(not(target_os = "macos"))]
        "hostname" => sysinfo::System::host_name().unwrap_or_default(),
        #[cfg(target_os = "macos")]
        "release" => crate::modules::os_facts::system_text(c"kern.osrelease").unwrap_or_default(),
        #[cfg(target_os = "macos")]
        "hostname" => crate::modules::os_facts::system_text(c"kern.hostname").unwrap_or_default(),
        #[cfg(target_os = "linux")]
        "tmpdir" => crate::modules::os_facts::temporary_directory(),
        #[cfg(not(target_os = "linux"))]
        "tmpdir" => std::env::temp_dir().to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

pub(crate) fn totalmem_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.number(crate::modules::os_facts::total_memory_bytes() as f64))
}

pub(crate) fn uptime_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    #[cfg(not(target_os = "macos"))]
    let uptime = sysinfo::System::uptime();
    #[cfg(target_os = "macos")]
    let uptime = crate::modules::os_facts::coarse_uptime_seconds();
    Ok(context.number(uptime as f64))
}

fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        "linux" => "linux",
        other => other,
    }
}

fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        "arm" => "arm",
        other => other,
    }
}

fn set_number(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: f64,
) -> Result<(), RootedError> {
    let value = context.number(value);
    set_checked(context, object, name, value, OS_INSTALL_OWNER)
}

/// Public and captured-private projections derive from the OS signal owner.
#[cfg(unix)]
pub(crate) fn signal_constants(
    context: &mut NativeContext<'_>,
    inventory: &[(&str, libc::c_int)],
) -> Result<RootId, RootedError> {
    let signals = context.null_object_rooted()?;
    let mut members = Vec::with_capacity(inventory.len());
    for (name, number) in inventory {
        let key = context.string_rooted(name);
        let value = DataValue::Number(f64::from(*number));
        members.push(Member::Data(Key::Rooted(key), value));
    }
    let attrs = Attrs::of(&[Attr::Enumerable]);
    install_members(context, signals, &members, attrs, &[])?;
    if !context.prevent_extensions_rooted(signals)? {
        return Err(RootedError::host("cannot seal OS signal constants"));
    }
    Ok(signals)
}

pub(crate) fn freemem_operation(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(context.number(crate::modules::os_facts::free_memory_bytes() as f64))
}

/// `node:os` (lib/os.js) over the native OS binding.
#[cfg(unix)]
pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?;
    let global = context.global_root()?;
    let symbol = context.get_named_property_rooted(global, "Symbol")?;
    let to_primitive = context.get_named_property_rooted(symbol, "toPrimitive")?;
    for (index, &(export, kind)) in EXPORTS.iter().enumerate() {
        let function = export_function(context, export, kind, index, to_primitive)?;
        let key = context.string_rooted(export);
        let member = Member::Data(Key::Rooted(key), DataValue::Capture(0));
        install_members(context, module, &[member], Attrs::ENUMERABLE, &[function])?;
    }
    let constants = super::os_binding_shared_vm::constants(context)?;
    let constants_member = Member::Data(Key::Name("constants"), DataValue::Capture(0));
    install_members(
        context,
        module,
        &[constants_member],
        Attrs::of(&[Attr::Enumerable]),
        &[constants],
    )?;
    let text = [
        Member::Data(Key::Name("EOL"), DataValue::Text("\n")),
        Member::Data(Key::Name("devNull"), DataValue::Text("/dev/null")),
    ];
    let attrs = Attrs::of(&[Attr::Enumerable, Attr::Configurable]);
    install_members(context, module, &text, attrs, &[])?;
    Ok(module)
}

/// The function of one `os` export: an operation with its declared length, or a fact read
/// through `osFact` with its `EXPORTS` index as data, converting to a primitive when asked.
#[cfg(unix)]
fn export_function(
    context: &mut NativeContext<'_>,
    export: &str,
    kind: Export,
    index: usize,
    to_primitive: RootId,
) -> Result<RootId, RootedError> {
    match kind {
        Export::Operation { operation, length } => {
            let function = context.host_function_named(operation.id(), export)?;
            let length = Member::Data(Key::Name("length"), DataValue::Number(f64::from(length)));
            install_members(context, function, &[length], Attrs::CONFIGURABLE, &[])?;
            Ok(function)
        }
        Export::Fact {
            name, primitive, ..
        } => {
            let data = context.number(index as f64);
            let operation = crate::host::shared_vm::operation!("osFact");
            let function = context.host_function_named_with_data(operation, name, data)?;
            if primitive {
                let converter = Member::Method(
                    Method::keyed(
                        Key::Rooted(to_primitive),
                        crate::host::shared_vm::marked_operation!("osFact"),
                        MethodData::Index(index as f64),
                    )
                    .with_function_name(FunctionName::Empty),
                );
                install_members(context, function, &[converter], Attrs::ENUMERABLE, &[])?;
            }
            Ok(function)
        }
    }
}

/// `getCheckedFunction`: a binding read that fills `ctx` and returns undefined on failure
/// throws `ERR_SYSTEM_ERROR`.
#[cfg(unix)]
pub(crate) fn checked(
    context: &mut NativeContext<'_>,
    read: fn(&mut NativeContext<'_>, RootId, &[RootId]) -> Result<RootId, RootedError>,
    leading: &[RootId],
) -> Result<RootId, RootedError> {
    let ctx = context.object_rooted()?;
    let mut args = leading.to_vec();
    args.push(ctx);
    let undefined = context.undefined();
    let value = read(context, undefined, &args)?;
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        return Err(super::util_system_error_shared_vm::system_error(
            context, ctx,
        )?);
    }
    Ok(value)
}

#[cfg(unix)]
fn process_property(context: &mut NativeContext<'_>, name: &str) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    context.get_named_property_rooted(process, name)
}

/// The OS information `getOSInformation` reports: type, version, release and machine.
#[cfg(unix)]
fn information(context: &mut NativeContext<'_>, field: usize) -> Result<RootId, RootedError> {
    let information = checked(context, super::os_binding_shared_vm::information, &[])?;
    context.get_named_property_rooted(information, &field.to_string())
}

/// An `os` fact export; its data is its `EXPORTS` index.
#[cfg(unix)]
pub(crate) fn fact(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = context.host_function_data()?;
    let index = context.to_number(data)? as usize;
    let Some((_, Export::Fact { fact, .. })) = EXPORTS.get(index) else {
        return Err(RootedError::host("os fact export index out of range"));
    };
    let undefined = context.undefined();
    match fact {
        Fact::Own(own) => own_fact(context, *own, undefined),
        Fact::Information(field) => information(context, *field),
        Fact::Host(host) => host_fact(context, *host, undefined),
    }
}

/// The facts the module reads itself.
#[cfg(unix)]
fn own_fact(context: &mut NativeContext<'_>, fact: OwnFact, undefined: RootId) -> Result<RootId, RootedError> {
    match fact {
        OwnFact::Arch => process_property(context, "arch"),
        OwnFact::Platform => process_property(context, "platform"),
        OwnFact::LoadAvg => load_averages(context, undefined),
        OwnFact::Cpus => cpus(context),
        OwnFact::NetworkInterfaces => network_interfaces(context),
    }
}

/// The facts read from the host's binding or memory.
#[cfg(unix)]
fn host_fact(
    context: &mut NativeContext<'_>,
    fact: HostFact,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    use super::os_binding_shared_vm as binding;
    match fact {
        HostFact::AvailableParallelism => binding::available_parallelism(context, undefined, &[]),
        HostFact::FreeMem => freemem_operation(context, undefined, &[]),
        HostFact::TotalMem => totalmem_operation(context, undefined, &[]),
        HostFact::Endianness => Ok(context.string_rooted(if cfg!(target_endian = "big") {
            "BE"
        } else {
            "LE"
        })),
        HostFact::HomeDir => checked(context, binding::home, &[]),
        HostFact::Hostname => checked(context, binding::hostname, &[]),
        HostFact::Uptime => checked(context, binding::uptime, &[]),
        HostFact::TmpDir => binding::tempdir(context, undefined, &[]),
    }
}

/// `os.loadavg()`: the binding fills a fresh three-element array.
#[cfg(unix)]
fn load_averages(
    context: &mut NativeContext<'_>,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let zero = context.number(0.0);
    let averages = context.array_rooted(&[zero, zero, zero])?;
    super::os_binding_shared_vm::loadavg(context, undefined, &[averages])?;
    Ok(averages)
}

/// `os.cpus()`: `{ model, speed, times }` records from the binding's flat list.
#[cfg(unix)]
fn cpus(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let mut result = Vec::new();
    for cpu in crate::modules::os_facts::cpus() {
        let object = context.object_rooted()?;
        set_checked_string(context, object, "model", &cpu.model, OS_INSTALL_OWNER)?;
        set_number(context, object, "speed", cpu.speed as f64)?;
        let times = context.object_rooted()?;
        for (name, time) in [
            ("user", cpu.times.user),
            ("nice", cpu.times.nice),
            ("sys", cpu.times.sys),
            ("idle", cpu.times.idle),
            ("irq", cpu.times.irq),
        ] {
            set_number(context, times, name, time as f64)?;
        }
        set_checked(context, object, "times", times, OS_INSTALL_OWNER)?;
        result.push(object);
    }
    context.array_rooted(&result)
}

/// `os.userInfo(options)`.
#[cfg(unix)]
pub(crate) fn user_info(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = args.first().copied().unwrap_or_else(|| context.undefined());
    let options = if context.value_type_rooted(options) == Some(quench_runtime::ValueType::Object) {
        options
    } else {
        context.null()
    };
    checked(context, super::os_binding_shared_vm::user_info, &[options])
}
