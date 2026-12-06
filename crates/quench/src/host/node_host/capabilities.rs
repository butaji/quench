//! The host services an executable links: its operation table and its polled I/O sources.

use super::NodeHost;

/// One I/O source the event loop polls, in the host's terms: a compiled image's catalog names
/// the sources its program can reach, so a program that cannot create a socket links no
/// transport (and no `openssl`), one that imports no child-process module links no child poller.
pub type HostPoller = fn(
    &mut quench_runtime::Runtime<NodeHost>,
    &quench_runtime::ResidualProgram,
) -> Result<bool, String>;

/// The event loop's polled I/O sources. Every field is absent unless the program can reach the
/// module that owns it; the CLI and non-sliced hosts install all of them (`pollers::all`).
#[derive(Clone, Copy, Default)]
pub struct HostPollers {
    pub child_ipc: Option<HostPoller>,
    pub child_process: Option<HostPoller>,
    pub carriers: Option<HostPoller>,
    /// UDP and TCP sockets, polled together with the collection safepoint between them and the
    /// next source (`process_shared_vm::poll_io`).
    pub transport: Option<HostPoller>,
    pub worker: Option<HostPoller>,
    pub napi: Option<HostPoller>,
    pub dns: Option<HostPoller>,
}

/// The host services an executable links, in one value: the operation table and the event
/// loop's polled sources. A compiled image's catalog derives each from what its program can
/// reach; the CLI and every non-sliced host link all of them.
#[derive(Clone, Copy, Default)]
pub struct HostCapabilities {
    /// Each operation's callback, by index; `None` for one the image did not link.
    pub operations: &'static [Option<quench_runtime::HostCallback>],
    pub pollers: HostPollers,
}

impl HostCapabilities {
    /// Every host service, for the CLI and any host that runs arbitrary source.
    pub fn all() -> Self {
        Self {
            operations: crate::host::shared_vm::ALL_OPERATIONS,
            pollers: crate::host::pollers::all(),
        }
    }

    /// The callback a call of operation `index` runs: its own where the image links it, else
    /// `unlinked_operation`, which reports it missing.
    pub fn callback(&self, index: usize) -> quench_runtime::HostCallback {
        self.operations[index].unwrap_or(unlinked_operation)
    }
}

/// The callback a call of a host operation an image did not link runs: its program was compiled
/// as one that cannot reach it (`aot::operations`).
pub fn unlinked_operation(
    _: &mut quench_runtime::NativeContext<'_>,
    _: quench_runtime::RootId,
    _: &[quench_runtime::RootId],
) -> Result<quench_runtime::RootId, quench_runtime::RootedError> {
    Err(quench_runtime::RootedError::host(
        "this host operation is not linked into the compiled image",
    ))
}
