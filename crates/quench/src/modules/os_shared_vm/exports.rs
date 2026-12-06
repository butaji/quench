//! The `os` export table: each function `node:os` exports, as a host-fact read or an operation.

/// One `os` export that reads a host fact (lib/os.js), dispatched by `fact`.
#[derive(Clone, Copy)]
pub(super) enum Fact {
    Arch,
    AvailableParallelism,
    Cpus,
    Endianness,
    FreeMem,
    HomeDir,
    Hostname,
    /// One field of the OS information (`os.type()`, `os.version()`, `os.release()`, `os.machine()`).
    Information(usize),
    LoadAvg,
    NetworkInterfaces,
    Platform,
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
                fact: Fact::Arch,
                primitive: true,
            },
        ),
        (
            "availableParallelism",
            F {
                name: "",
                fact: Fact::AvailableParallelism,
                primitive: true,
            },
        ),
        (
            "cpus",
            F {
                name: "cpus",
                fact: Fact::Cpus,
                primitive: false,
            },
        ),
        (
            "endianness",
            F {
                name: "endianness",
                fact: Fact::Endianness,
                primitive: true,
            },
        ),
        (
            "freemem",
            F {
                name: "",
                fact: Fact::FreeMem,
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
                fact: Fact::HomeDir,
                primitive: true,
            },
        ),
        (
            "hostname",
            F {
                name: "wrappedFn",
                fact: Fact::Hostname,
                primitive: true,
            },
        ),
        (
            "loadavg",
            F {
                name: "loadavg",
                fact: Fact::LoadAvg,
                primitive: false,
            },
        ),
        (
            "networkInterfaces",
            F {
                name: "networkInterfaces",
                fact: Fact::NetworkInterfaces,
                primitive: false,
            },
        ),
        (
            "platform",
            F {
                name: "platform",
                fact: Fact::Platform,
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
                fact: Fact::TmpDir,
                primitive: true,
            },
        ),
        (
            "totalmem",
            F {
                name: "",
                fact: Fact::TotalMem,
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
                fact: Fact::Uptime,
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
