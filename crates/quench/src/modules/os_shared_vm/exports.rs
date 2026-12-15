//! The `os` export table: each function `node:os` exports, as a host-fact read or an operation.

/// One `os` export that reads a fact, dispatched by `fact`.
#[derive(Clone, Copy)]
pub(super) enum Fact {
    /// A fact the module reads itself.
    Own(OwnFact),
    /// One field of the OS information (`os.type()`, `os.version()`, `os.release()`, `os.machine()`).
    Information(usize),
    /// A fact read from the host's binding or memory.
    Host(HostFact),
}

/// The facts the module reads itself: process properties, load averages, CPUs and interfaces.
#[derive(Clone, Copy)]
pub(super) enum OwnFact {
    Arch,
    Cpus,
    LoadAvg,
    NetworkInterfaces,
    Platform,
}

/// The facts read from the host's binding or memory.
#[derive(Clone, Copy)]
pub(super) enum HostFact {
    AvailableParallelism,
    Endianness,
    FreeMem,
    HomeDir,
    Hostname,
    TmpDir,
    TotalMem,
    Uptime,
}

/// The OS information fields, in the order the binding reports them.
const INFORMATION_TYPE: usize = 0;
const INFORMATION_VERSION: usize = 1;
const INFORMATION_RELEASE: usize = 2;
const INFORMATION_MACHINE: usize = 3;

/// An `os` function export: a fact read, under the function's own name and converting to
/// the fact (`[Symbol.toPrimitive]`) when `primitive`, or an operation taking arguments.
#[derive(Clone, Copy)]
pub(super) enum Export {
    Fact {
        name: &'static str,
        fact: Fact,
        primitive: bool,
    },
    Operation {
        operation: crate::host::shared_vm::MarkedOperation,
        length: u8,
    },
}

/// The `os` function exports, in Node's order.
pub(super) const EXPORTS: &[(&str, Export)] = {
    use Export::{Fact as F, Operation as O};
    &[
        (
            "arch",
            F {
                name: "arch",
                fact: Fact::Own(OwnFact::Arch),
                primitive: true,
            },
        ),
        (
            "availableParallelism",
            F {
                name: "",
                fact: Fact::Host(HostFact::AvailableParallelism),
                primitive: true,
            },
        ),
        (
            "cpus",
            F {
                name: "cpus",
                fact: Fact::Own(OwnFact::Cpus),
                primitive: false,
            },
        ),
        (
            "endianness",
            F {
                name: "endianness",
                fact: Fact::Host(HostFact::Endianness),
                primitive: true,
            },
        ),
        (
            "freemem",
            F {
                name: "",
                fact: Fact::Host(HostFact::FreeMem),
                primitive: true,
            },
        ),
        (
            "getPriority",
            O {
                operation: crate::host::shared_vm::marked_operation!("osGetPriority"),
                length: 1,
            },
        ),
        (
            "homedir",
            F {
                name: "wrappedFn",
                fact: Fact::Host(HostFact::HomeDir),
                primitive: true,
            },
        ),
        (
            "hostname",
            F {
                name: "wrappedFn",
                fact: Fact::Host(HostFact::Hostname),
                primitive: true,
            },
        ),
        (
            "loadavg",
            F {
                name: "loadavg",
                fact: Fact::Own(OwnFact::LoadAvg),
                primitive: false,
            },
        ),
        (
            "networkInterfaces",
            F {
                name: "networkInterfaces",
                fact: Fact::Own(OwnFact::NetworkInterfaces),
                primitive: false,
            },
        ),
        (
            "platform",
            F {
                name: "platform",
                fact: Fact::Own(OwnFact::Platform),
                primitive: true,
            },
        ),
        (
            "release",
            F {
                name: "getOSRelease",
                fact: Fact::Information(INFORMATION_RELEASE),
                primitive: true,
            },
        ),
        (
            "setPriority",
            O {
                operation: crate::host::shared_vm::marked_operation!("osSetPriority"),
                length: 2,
            },
        ),
        (
            "tmpdir",
            F {
                name: "tmpdir",
                fact: Fact::Host(HostFact::TmpDir),
                primitive: true,
            },
        ),
        (
            "totalmem",
            F {
                name: "",
                fact: Fact::Host(HostFact::TotalMem),
                primitive: true,
            },
        ),
        (
            "type",
            F {
                name: "getOSType",
                fact: Fact::Information(INFORMATION_TYPE),
                primitive: true,
            },
        ),
        (
            "userInfo",
            O {
                operation: crate::host::shared_vm::marked_operation!("osUserInfo"),
                length: 1,
            },
        ),
        (
            "uptime",
            F {
                name: "wrappedFn",
                fact: Fact::Host(HostFact::Uptime),
                primitive: true,
            },
        ),
        (
            "version",
            F {
                name: "getOSVersion",
                fact: Fact::Information(INFORMATION_VERSION),
                primitive: true,
            },
        ),
        (
            "machine",
            F {
                name: "getMachine",
                fact: Fact::Information(INFORMATION_MACHINE),
                primitive: true,
            },
        ),
    ]
};
