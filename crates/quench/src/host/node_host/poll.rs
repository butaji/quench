//! The I/O sources the event loop polls: each module sets its own when it first has work.

use super::*;

/// The I/O sources a module sets (`SharedNodeState::poll_on`), in the order the poll phase
/// runs them.
#[derive(Clone, Copy)]
pub(crate) enum PollSlot {
    ChildIpc,
    Child,
    Cares,
    Udp,
    Napi,
    Worker,
    Dns,
    Hmr,
}
pub(crate) const POLL_SLOTS: usize = PollSlot::Hmr as usize + 1;

/// One I/O source's poll: whether any of its work ran.
pub(crate) type PollSource = fn(
    &mut quench_runtime::Runtime<NodeHost>,
    &quench_runtime::ResidualProgram,
    &Rc<RefCell<SharedNodeState>>,
) -> Result<bool, String>;

impl SharedNodeState {
    /// Has the event loop poll `source` in `slot` from now on.
    pub(crate) fn poll_on(&mut self, slot: PollSlot, source: PollSource) {
        self.poll_sources[slot as usize] = Some(source);
    }

    /// The source set in `slot`, if any.
    pub(crate) fn poll_source(&self, slot: PollSlot) -> Option<PollSource> {
        self.poll_sources[slot as usize]
    }

    /// Child output pipes with pending guest demand. The event loop polls them
    /// with the transport descriptors, so a child's write wakes the loop at once
    /// instead of being found on the fallback poll interval.
    #[cfg(unix)]
    pub(crate) fn child_output_descriptors(&self) -> Vec<std::os::fd::RawFd> {
        let mut descriptors = Vec::new();
        for process in self.child_processes.values() {
            for pipe in [&process.stdout_pipe, &process.stderr_pipe] {
                if pipe.wants_read() {
                    if let Some(fd) = pipe.descriptor() {
                        descriptors.push(fd);
                    }
                }
            }
        }
        descriptors
    }
}
