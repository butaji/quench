//! The embedding API's snapshots: building one, at rest or held, and restoring and resuming from it.

use super::*;
use crate::vm::engine_calls::EngineVm;

impl<H: Host> Runtime<H> {
    /// Installs the realm and the host for `program` without running it, then writes the VM
    /// as a startup snapshot, with the host's state that `write_host` adds. The host ends its
    /// `initialize` at the point its `resume` continues from.
    pub fn build_snapshot(
        &mut self,
        program: &ResidualProgram,
        write_host: impl FnOnce(
            &H,
            &mut crate::snapshot::Writer<'_>,
        ) -> crate::snapshot::SnapshotResult<()>,
    ) -> crate::snapshot::SnapshotResult<Vec<u8>> {
        program.validate_unless_proven()?;
        self.vm
            .initialize_for_snapshot(program)
            .map_err(|error| error.to_string())?;
        // A restored heap starts as a full collection leaves it, every cell old: garbage the
        // snapshot kept would stay until the next full collection.
        self.vm.forget_spare_await_state();
        self.vm.collect_now(program);
        self.vm
            .write_snapshot(|host, writer| write_host(crate::host::host_ref_as::<H>(host), writer))
    }

    /// The running runtime as a snapshot, where nothing runs and nothing waits but host
    /// sources (an event loop about to wait for input), which `restore_snapshot` makes again
    /// with `entry` as the program whose run it continues; `write_host` writes the host's state.
    pub fn snapshot_at_rest(
        &mut self,
        program: &ResidualProgram,
        write_host: impl FnOnce(
            &H,
            &mut crate::snapshot::Writer<'_>,
        ) -> crate::snapshot::SnapshotResult<()>,
    ) -> crate::snapshot::SnapshotResult<Vec<u8>> {
        self.vm.forget_spare_await_state();
        self.vm
            .materialize_named_lazy_globals(program)
            .map_err(|error| error.to_string())?;
        self.vm.collect_now(program);
        self.vm
            .write_snapshot(|host, writer| write_host(crate::host::host_ref_as::<H>(host), writer))
    }

    /// The host operations the heap's host functions run, ascending, and apart, per set of
    /// globals no loaded code names, those only the global object holds for them
    /// (`Vm::held_host_operations`).
    pub fn held_host_operations(&self) -> (Vec<u32>, Vec<(Vec<String>, Vec<u32>)>) {
        self.vm.held_host_operations()
    }

    /// How much code the programs this runtime holds carry: programs, functions and
    /// instructions, which an image that runs them natively lowers.
    pub fn held_code_size(&self) -> (usize, usize, usize) {
        self.vm.programs.residuals().fold(
            (0, 0, 0),
            |(programs, functions, instructions), program| {
                let count = program.function_count();
                let code: usize = (0..count)
                    .map(|index| program.function(index).code.len())
                    .sum();
                (programs + 1, functions + count, instructions + code)
            },
        )
    }

    /// Makes this new runtime the one a `build_snapshot` wrote into `snapshot`, with `entry`
    /// as its main program and the host state `read_host` reads back. Returns the entry as the
    /// restored runtime runs it, for `execute_restored` and every later call naming it.
    pub fn restore_snapshot(
        &mut self,
        snapshot: crate::KeptBytes,
        entry: &ResidualProgram,
        read_host: impl FnOnce(
            &mut H,
            &mut crate::snapshot::Reader<'_>,
        ) -> crate::snapshot::SnapshotResult<()>,
    ) -> crate::snapshot::SnapshotResult<ResidualProgram> {
        entry.validate_unless_proven()?;
        let mode = self.execution_mode();
        let restored = self.vm.restore_snapshot(snapshot, entry, |host, reader| {
            read_host(crate::host::host_as::<H>(host), reader)
        })?;
        // A snapshot carries the realm, not the process's tier enrollment: the restored
        // program store starts from the store defaults, which enable no lane body. The mode
        // this runtime was put in is the process's, so it is adopted again here.
        self.set_execution_mode(mode);
        Ok(restored)
    }

    /// Continues a runtime `restore_snapshot` restored from a run saved at rest
    /// (`snapshot_at_rest`): the host binds its process inputs again, and nothing runs until
    /// its sources deliver.
    pub fn resume_restored(&mut self) -> Result<(), JsError> {
        self.vm.resume_restored()
    }

    /// `restore_snapshot` of a run saved at rest that `program`'s native image continues; the
    /// run goes on from `resume_restored`.
    #[cfg(feature = "native-execution")]
    pub fn restore_native_at_rest(
        &mut self,
        snapshot: crate::KeptBytes,
        program: &crate::NativeJsProgram,
        read_host: impl FnOnce(
            &mut H,
            &mut crate::snapshot::Reader<'_>,
        ) -> crate::snapshot::SnapshotResult<()>,
    ) -> Result<(), JsError> {
        self.vm
            .restore_native_snapshot(snapshot, program, |host, reader| {
                read_host(crate::host::host_as::<H>(host), reader)
            })
    }

    /// `execute_deferred_jobs` for a restored runtime (`restore_snapshot`).
    pub fn execute_restored(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        self.vm.execute_restored(program).map(drop)
    }
}
