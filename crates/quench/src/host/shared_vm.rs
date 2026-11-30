//! The existing Node host adapted to the shared VM; Node policy stays in modules.

use super::NodeHost;
use quench_runtime::{HostCallback, HostFunctionDescriptor, NativeContext, RootedError, SystemHost};

pub(crate) mod commonjs;
pub(crate) mod commonjs_exports;
mod esm_errors;
pub(crate) mod typescript_files;
use typescript_files::TypeScriptFile;
mod operation_index;
pub(crate) mod esm_wasm;
pub(crate) use commonjs::source_kind;

pub(crate) use commonjs::with_import_resolver;
use operation_index::{bootstrap_abi, operation_abi, operation_bits};
pub(crate) use operation_index::static_operation;

// Operation identities must remain available without retaining callback addresses.
// Both projections preserve declaration order and platform-specific entries.
/// An operation's declared row (`[row KIND(ARGUMENTS)]` after its callback): the staged row its
/// calls run first (`Host::function_row`), built by `operation_index::host_rows::KIND`.
macro_rules! host_row {
    () => { None };
    ($kind:ident($($argument:expr),*)) => { Some(operation_index::host_rows::$kind($($argument),*)) };
}

/// The globals host code reads by name as it runs (`get_property_rooted(global, ..)`), whose
/// pending lazy initializers an image keeps whatever names its program uses
/// (`aot::cli`): `structuredClone` reads `process`, a stream reads `Buffer`, and so on.
pub(crate) const HOST_READ_GLOBALS: &[&str] = &["process", "Buffer", "console", "TextDecoder", "TextEncoder", "URL", "AbortController", "DOMException"];

/// Pushes a `global` operation's identity, by its mark; a `method` names no global.
macro_rules! global_operation {
    (global $name:literal, $globals:ident) => { $globals.push(marked_operation!($name).id()) };
    (method $name:literal, $globals:ident) => {};
}

/// Whether an operation runs beside a lane's frameless activations
/// (`host_function_runs_beside_activations`): the `beside` mark after its length.
macro_rules! beside_flag {
    () => { false };
    (beside) => { true };
}

/// The host-operation catalog. Each `family ROOT { .. }` names the module its operations'
/// callbacks live in once; an entry is `SCOPE "NAME" (LENGTH[, beside]) => CALLBACK [row ..]`,
/// with its callback path relative to the family's root. Entries keep catalog order, which
/// is each operation's identity.
macro_rules! node_bindings {
    ($( family $root:path { $( $(#[$attribute:meta])* $scope:ident $name:literal ($length:literal $(, $beside:ident)?) => $($callback:ident)::+ $([row $kind:ident($($argument:expr),*)])? ),* $(,)? } )*) => {
        /// Each operation's declared row, by index (`host_row!`).
        const OPERATION_ROWS: &[Option<quench_runtime::staged::host_rows::HostRow>] = &[
            $($($(#[$attribute])* host_row!($($kind($($argument),*))?)),*),*
        ];
        const OPERATION_DESCRIPTORS: &[HostFunctionDescriptor] = &[
            $($($(#[$attribute])* HostFunctionDescriptor {
                name: $name,
                length: $length,
                global: quench_runtime::host_functions!(@global $scope $name),
            }),*),*
        ];
        const BESIDE_OPERATION_WORDS: usize = OPERATION_DESCRIPTORS.len().div_ceil(u64::BITS as usize);
        const BESIDE_OPERATIONS: [u64; BESIDE_OPERATION_WORDS] = operation_bits(&[
            $($($(#[$attribute])* beside_flag!($($beside)?)),*),*
        ]);
        pub(crate) const BOOTSTRAP_ABI: u64 = bootstrap_abi(&[
            crate::host::startup_snapshot::BOOTSTRAP_SCHEMA_VERSION,
            cfg!(quench_icu) as u64, cfg!(quench_openssl_provider) as u64,
            $($($(#[$attribute])* const { operation_abi(stringify!($scope), $name, $length, concat!(stringify!($root) $(, "::", stringify!($callback))+)) }),*),*
        ]);

        /// Every operation's callback, by index. A constant, not a static: a table built from
        /// it (`NodeHost::with_capabilities`) names only the callbacks it copies, so an image's
        /// table links only the operations it keeps.
        pub const OPERATION_CALLBACKS: &[HostCallback] = &[
            $($($(#[$attribute])* { use $root as family; family::$($callback)::+ as HostCallback }),*),*
        ];

        /// The operations the runtime installs as globals, each marked (`marked_operation!`).
        fn global_operations() -> Vec<quench_runtime::HostFunctionId> {
            let mut globals = Vec::new();
            $($($(#[$attribute])* global_operation!($scope $name, globals);)*)*
            globals
        }

        /// Each operation's callback path, by index: the module that implements it.
        pub const OPERATION_CALLBACK_PATHS: &[&str] = &[$($($(#[$attribute])* concat!(stringify!($root) $(, "::", stringify!($callback))+)),*),*];
    };
}

/// An operation marked as one the code that names it makes (`operation!`): a static named
/// `QUENCH_OPERATION_MARK` holding its index, which only that code refers to. Each static has a
/// section of its own, so a linked image holds the mark exactly when it links the code
/// (`aot::cli::link_with_reached_operations` reads the marks from the symbol table).
#[derive(Clone, Copy)]
pub(crate) struct MarkedOperation(pub(crate) &'static u32);

impl MarkedOperation {
    /// The operation, read through the mark: the reference is materialized, so the code
    /// that names the operation refers to its mark.
    #[inline(always)]
    pub(crate) fn id(self) -> quench_runtime::HostFunctionId {
        let mark: *const u32 = self.0;
        // SAFETY: the empty template only receives the address.
        unsafe { ::core::arch::asm!("/* {mark} */", mark = in(reg) mark, options(nomem, nostack, preserves_flags)) };
        quench_runtime::HostFunctionId(*self.0)
    }
}

impl From<MarkedOperation> for quench_runtime::HostFunctionId {
    #[inline(always)]
    fn from(operation: MarkedOperation) -> Self {
        operation.id()
    }
}

/// Runs operation `id` when the image links it, else `None`: a call that names an operation
/// without marking it, for a value of a kind only the operation's owner makes. The owner
/// marks the operation where it makes the first such value, so an image links it exactly
/// when a value of that kind can exist.
pub(crate) fn call_linked(
    context: &mut NativeContext<'_>,
    id: quench_runtime::HostFunctionId,
    args: &[quench_runtime::RootId],
) -> Result<Option<quench_runtime::RootId>, RootedError> {
    let callback = context.host_as::<NodeHost>().capabilities.operations[id.0 as usize];
    if std::ptr::fn_addr_eq(callback, crate::host::unlinked_operation as HostCallback) {
        return Ok(None);
    }
    let undefined = context.undefined();
    callback(context, undefined, args).map(Some)
}

/// The operation registered as `name`, as a mark (`MarkedOperation`), for a table.
macro_rules! marked_operation {
    ($name:expr $(,)?) => {{
        static QUENCH_OPERATION_MARK: u32 = $crate::host::shared_vm::static_operation($name).0;
        $crate::host::shared_vm::MarkedOperation(&QUENCH_OPERATION_MARK)
    }};
}
pub(crate) use marked_operation;

/// The operation registered as `name`, marked as one the enclosing code makes.
macro_rules! literal_operation {
    ($name:expr $(,)?) => {
        $crate::host::shared_vm::marked_operation!($name).id()
    };
}
pub(crate) use literal_operation as operation;

/// The host's routes to the source frontend (`enable_dynamic_source`).
pub(crate) struct HostSourceRoutes {
    /// A module's source from its file (`NodeHost::module_source`).
    pub(crate) module_source: fn(&mut NodeHost, &std::path::Path, String, Vec<u8>) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError>,
    /// The goal of a CommonJS file whose wrapper failed to compile (`commonjs::failed_wrapper_goal`).
    pub(crate) failed_wrapper_goal: fn(&RootedError, &std::path::Path, &str) -> quench_runtime::SourceKind,
    /// A module request the image does not embed, resolved on the file system (`NodeHost::resolve_filesystem_import`).
    filesystem_import: fn(&mut NodeHost, &str, &str, bool) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError>,
    /// The interactive REPL a run with no entry starts (`repl::start_interactive`), which
    /// evaluates what it reads.
    pub(crate) interactive: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
    /// The builtin modules an evaluated entry (`-e`, `-p`) sees as globals (`eval_globals_shared_vm::install`).
    pub(crate) eval_globals: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
    /// An inline entry's module record and globals (`commonjs::install_inline_entry`).
    pub(crate) inline_entry: fn(&mut quench_runtime::NativeContext<'_>) -> Result<(), RootedError>,
}
static SOURCE_ROUTES: std::sync::OnceLock<HostSourceRoutes> = std::sync::OnceLock::new();

/// The installed host route `pick` names, or `None` in a binary whose program makes no code.
pub(crate) fn source_route<R>(pick: impl FnOnce(&HostSourceRoutes) -> R) -> Option<R> {
    SOURCE_ROUTES.get().map(pick)
}

/// Lets this binary compile source after load: the runtime's source routes
/// (`quench_runtime::enable_dynamic_source`) and the host's module sources. The CLI's host
/// enables it (`NodeHost::new`); an image does only where its program can make code.
pub fn enable_dynamic_source() {
    quench_runtime::enable_dynamic_source();
    SOURCE_ROUTES.get_or_init(|| HostSourceRoutes {
        module_source: NodeHost::module_source_text,
        failed_wrapper_goal: commonjs::failed_wrapper_goal_parsed,
        filesystem_import: NodeHost::resolve_filesystem_import,
        interactive: crate::modules::repl::start_interactive,
        eval_globals: crate::modules::eval_globals_shared_vm::install,
        inline_entry: commonjs::install_inline_entry,
    });
}

/// The WebAssembly frontend, once a host that can reach it installs one (`enable_wasm`).
static WASM_ROUTES: std::sync::OnceLock<quench_runtime::WasmFrontend> = std::sync::OnceLock::new();

/// Lets this binary decode, validate and lower WebAssembly. The CLI's host enables it
/// (`NodeHost::new`); an image does only where its program can reach WebAssembly
/// (`RUNS_WASM`). Without it, `WebAssembly` compiles nothing, as in a host without a frontend.
pub fn enable_wasm() {
    // A support built without the Wasm feature (a static image whose program reaches none)
    // installs no frontend, so it links no decoder.
    #[cfg(feature = "wasm")]
    WASM_ROUTES.get_or_init(|| crate::host::wasm_frontend::FRONTEND);
    // The WebAssembly JS API links with the frontend (`quench_runtime::enable_wasm_js`).
    #[cfg(feature = "wasm")]
    quench_runtime::enable_wasm_js();
}

node_bindings! {
    family crate::modules::stream_shared_vm {
        method "streamConstant" (0) => constant,
        method "streamNop" (0) => nop,
        method "streamPrependListener" (3) => legacy::prepend_listener_export,
        method "streamGetHighWaterMark" (4) => state::get_high_water_mark,
        method "streamGetDefaultHighWaterMark" (1) => state::get_default_high_water_mark,
        method "streamSetDefaultHighWaterMark" (2) => state::set_default_high_water_mark,
        method "streamConstructImpl" (2) => destroy::construct_export,
        method "streamDestroyer" (2) => destroy::destroyer_export,
        method "streamDestroy" (2) => destroy::destroy,
        method "streamUndestroy" (0) => destroy::undestroy,
        method "streamErrorOrDestroy" (3) => destroy::error_or_destroy_export,
        method "streamPipelineImpl" (3) => pipeline::pipeline_impl,
        method "streamPipeline" (0) => pipeline::pipeline,
        method "streamAddAbortSignal" (2) => utils::add_abort_signal_export,
        method "streamAddAbortSignalNoValidate" (2) => utils::add_abort_signal_unchecked_export,
        method "streamFinished" (3) => eos::finished,
        method "streamPromisesFinished" (2) => eos::promises_finished,
        method "streamPromisesPipeline" (0) => pipeline::promises_pipeline,
        method "streamIsArrayBufferView" (1) => readable::is_view_export,
        method "streamIsUint8Array" (1) => readable::is_uint8_array_export,
        method "streamUint8ArrayToBuffer" (1) => readable::view_to_buffer_export,
        method "streamTickEmitReadable" (1) => readable::emit_readable_tick,
        method "streamTickMaybeReadMore" (2) => readable::maybe_read_more_tick,
        method "streamTickReadZero" (1) => readable::read_zero_tick,
        method "streamTickUpdateReadableListening" (1) => readable::update_readable_listening_tick,
        method "streamTickResume" (2) => readable::resume_tick,
        method "streamTickEndReadable" (2) => readable::end_readable_tick,
        method "streamTickEndWritable" (1) => readable::end_writable_tick,
        method "streamTickOnWriteError" (4) => writable::on_write_error_tick,
        method "streamTickAfterWrite" (4) => writable::after_write_tick,
        method "streamTickAfterWriteTick" (1) => writable::after_write_tick_info,
        method "streamTickFinishIfNeeded" (2) => writable::finish_if_needed_tick,
        method "streamTickFinish" (2) => writable::finish_tick,
        method "streamTickErrorBuffer" (1) => writable::error_buffer_tick,
        method "streamTickEmitErrorClose" (2) => destroy::emit_error_close_tick,
        method "streamTickEmitClose" (1) => destroy::emit_close_tick,
        method "streamTickEmitError" (2) => destroy::emit_error_tick,
        method "streamTickConstruct" (1) => destroy::construct_tick,
        method "streamTickEmitCloseLegacy" (1) => destroy::emit_close_legacy_tick,
        method "streamTickEmitErrorCloseLegacy" (2) => destroy::emit_error_close_legacy_tick,
        method "streamStateFieldGet" (0) => state::field_get,
        method "streamStateFieldSet" (1) => state::field_set,
        method "streamReadableState" (3) => state::readable_state,
        method "streamWritableState" (3) => state::writable_state,
        method "streamReadableOnConstructed" (1) => readable::on_constructed,
        method "streamWritableOnConstructed" (1) => writable::on_constructed,
        method "streamWritableGetBuffer" (0) => state::get_buffer,
        method "streamOnWrite" (1) => writable::on_write,
        method "streamDestroyAfterConstruct" (1) => destroy::destroy_after_construct,
        method "streamOnDestroy" (1) => destroy::on_destroy,
        method "streamOnConstruct" (1) => destroy::on_construct,
        method "streamConstructDone" (1) => destroy::construct_done,
        method "streamOnConstructed" (0) => destroy::on_constructed,
        method "streamCaptureRejection" (1) => destroy::capture_rejection,
        method "streamDefaultDestroy" (2) => readable::default_destroy,
        method "streamReadable" (1) => readable::constructor,
        method "streamReadableFrom" (2) => from::from,
        method "streamReadablePush" (2) => readable::push,
        method "streamReadableUnshift" (2) => readable::unshift,
        method "streamReadableIsPaused" (0) => readable::is_paused,
        method "streamReadableSetEncoding" (1) => readable::set_encoding,
        method "streamReadableRead" (1) => readable::read,
        method "streamReadableDefaultRead" (1) => readable::default_read,
        method "streamReadablePipe" (2) => readable::pipe,
        method "streamReadableUnpipe" (1) => readable::unpipe,
        method "streamReadableOn" (2) => readable::on_listener,
        method "streamReadableRemoveListener" (2) => readable::remove_listener_method,
        method "streamReadableRemoveAllListeners" (1) => readable::remove_all_listeners,
        method "streamReadableResume" (0) => readable::resume,
        method "streamReadablePause" (0) => readable::pause,
        method "streamReadableWrap" (1) => readable::wrap,
        method "streamReadableIterator" (1) => iterator::iterator,
        method "streamReadableAsyncDispose" (0) => readable::async_dispose,
        method "streamReadableAsyncIterator" (0) => iterator::async_iterator,
        method "streamPipeOnUnpipe" (2) => readable::pipe_on_unpipe,
        method "streamPipeOnEnd" (0) => readable::pipe_on_end,
        method "streamPipeCleanup" (0) => readable::pipe_cleanup,
        method "streamPipeOnData" (1) => readable::pipe_on_data,
        method "streamPipeOnError" (1) => readable::pipe_on_error,
        method "streamPipeOnClose" (0) => readable::pipe_on_close,
        method "streamPipeOnFinish" (0) => readable::pipe_on_finish,
        method "streamPipeUnpipe" (0) => readable::pipe_unpipe,
        method "streamPipeOnDrain" (0) => readable::pipe_on_drain,
        method "streamWrapOnData" (1) => readable::wrap_on_data,
        method "streamWrapOnEnd" (0) => readable::wrap_on_end,
        method "streamWrapOnError" (1) => readable::wrap_on_error,
        method "streamWrapOnClose" (0) => readable::wrap_on_close,
        method "streamWrapRead" (0) => readable::wrap_read,
        method "streamAccessorGet" (0) => utils::accessor_get,
        method "streamAccessorSet" (1) => utils::accessor_set,
        method "streamPredicate" (1) => utils::predicate,
        method "streamOnSignalAbort" (0) => utils::on_signal_abort,
        method "streamWritable" (1) => writable::constructor,
        method "streamWritableHasInstance" (1) => writable::has_instance,
        method "streamWritablePipe" (0) => writable::pipe,
        method "streamWritableWrite" (3) => writable::write,
        method "streamWritableCork" (0) => writable::cork,
        method "streamWritableUncork" (0) => writable::uncork,
        method "streamWritableSetDefaultEncoding" (1) => writable::set_default_encoding,
        method "streamWritableDefaultWrite" (3) => writable::default_write,
        method "streamWritableEnd" (3) => writable::end,
        method "streamWritableDestroy" (2) => writable::destroy,
        method "streamWritableAsyncDispose" (0) => writable::async_dispose,
        method "streamWritevCallback" (1) => writable::writev_callback,
        method "streamOnFinal" (1) => writable::on_final,
        method "streamDuplex" (1) => duplex::constructor,
        method "streamTransform" (1) => duplex::transform,
        method "streamTransformPrefinish" (0) => duplex::transform_prefinish,
        method "streamTransformFinal" (1) => duplex::transform_final,
        method "streamTransformFlushed" (2) => duplex::transform_flushed,
        method "streamTransformDefault" (3) => duplex::default_transform,
        method "streamTransformWrite" (3) => duplex::transform_write,
        method "streamTransformDone" (2) => duplex::transform_done,
        method "streamTransformRead" (0) => duplex::transform_read,
        method "streamPassThrough" (1) => duplex::pass_through,
        method "streamPassThroughTransform" (3) => duplex::pass_through_transform,
        method "streamDuplexSide" (1) => duplex::duplex_side,
        method "streamDuplexSideRead" (0) => duplex::side_read,
        method "streamDuplexSideWrite" (3) => duplex::side_write,
        method "streamDuplexSideFinal" (1) => duplex::side_final,
        method "streamDuplexPair" (1) => duplex::duplex_pair,
        method "streamReadableFromList" (2) => readable::from_list_export,
        method "streamReadableWrapStatic" (2) => readable::wrap_static,
        method "streamWrapDestroy" (2) => readable::wrap_destroy,
        method "streamLegacy" (1) => legacy::constructor,
        method "streamLegacyPipe" (2) => legacy::pipe,
        method "streamLegacyEventNames" (0) => legacy::event_names,
        method "streamLegacyOnData" (1) => legacy::on_data,
        method "streamLegacyOnDrain" (0) => legacy::on_drain,
        method "streamLegacyOnEnd" (0) => legacy::on_end,
        method "streamLegacyOnClose" (0) => legacy::on_close,
        method "streamLegacyOnError" (1) => legacy::on_error,
        method "streamLegacyCleanup" (0) => legacy::cleanup,
        method "streamEosOnLegacyFinish" (0) => eos::on_legacy_finish,
        method "streamEosOnFinish" (0) => eos::on_finish,
        method "streamEosOnEnd" (0) => eos::on_end,
        method "streamEosOnError" (1) => eos::on_error,
        method "streamEosOnClose" (0) => eos::on_close,
        method "streamEosOnClosed" (0) => eos::on_closed,
        method "streamEosOnRequest" (0) => eos::on_request,
        method "streamEosCleanup" (0) => eos::cleanup,
        method "streamEosAbort" (0) => eos::abort,
        method "streamEosWebAbort" (0) => eos::web_abort,
        method "streamEosWebSettled" (0) => eos::web_settled,
        method "streamEosWebDeliver" (0) => eos::web_deliver,
        method "streamPromisesFinishedSettle" (1) => eos::promises_finished_settle,
        method "streamDisposeSettle" (1) => eos::dispose_settle,
        method "streamIteratorSelf" (0) => iterator::iterator_self,
        method "streamIteratorNext" (1) => iterator::next,
        method "streamIteratorReturn" (1) => iterator::return_,
        method "streamIteratorThrow" (1) => iterator::throw,
        method "streamIteratorOnReadable" (0) => iterator::on_readable,
        method "streamIteratorOnFinished" (1) => iterator::on_finished,
        method "streamIteratorResume" (0) => iterator::resume,
        method "streamIteratorContinue" (0) => iterator::continue_step,
        method "streamIteratorYielded" (1) => iterator::yielded,
        method "streamIteratorReturned" (1) => iterator::returned,
        method "streamIteratorYieldFailed" (1) => iterator::yield_failed,
        method "streamFromWholeRead" (0) => from::whole_read,
        method "streamFromRead" (0) => from::read,
        method "streamFromDestroy" (2) => from::destroy,
        method "streamFromRejected" (1) => from::rejected,
        method "streamFromAsyncValue" (1) => from::async_value,
        method "streamFromAsyncResult" (1) => from::async_result,
        method "streamFromClosed" (0) => from::closed,
        method "streamFromCloseFailed" (1) => from::close_failed,
        method "streamFromThrown" (1) => from::thrown,
        method "streamFromThrownValue" (0) => from::thrown_value,
        method "streamFromCloseRejected" (1) => from::close_rejected,
        method "streamFromReturned" (1) => from::returned,
        method "streamFromSettle" (0) => from::settle,
        method "streamPipelineFinish" (1) => pipeline::finish,
        method "streamPipelineFinishOnlyHandleError" (1) => pipeline::finish_only_handle_error,
        method "streamPipelineAbort" (0) => pipeline::abort,
        method "streamPipelineOnError" (1) => pipeline::on_error,
        method "streamPipelineRemoveErrorListener" (0) => pipeline::remove_error_listener,
        method "streamPipelineStageClosed" (0) => pipeline::stage_closed,
        method "streamPipelineStageSettled" (1) => pipeline::stage_settled,
        method "streamPipelineStageDestroy" (1) => pipeline::stage_destroy,
        method "streamPipelineValue" (1) => pipeline::value,
        method "streamPipelineValueFailed" (1) => pipeline::value_failed,
        method "streamPipelineDestinationClosed" (0) => pipeline::destination_closed,
        method "streamPipelineEndDestination" (0) => pipeline::end_destination,
        method "streamPipelineSourceDone" (1) => pipeline::source_done,
        method "streamPumpResume" (1) => pipeline::pump_resume,
        method "streamPumpNext" (0) => pipeline::pump_next,
        method "streamPumpResult" (1) => pipeline::pump_result,
        method "streamPumpSyncValue" (1) => pipeline::pump_sync_value,
        method "streamPumpBodyFailed" (1) => pipeline::pump_body_failed,
        method "streamPumpClosed" (0) => pipeline::pump_closed,
        method "streamPumpFailed" (1) => pipeline::pump_failed,
        method "streamPumpEnded" (0) => pipeline::pump_ended,
        method "streamPromisesPipelineSettle" (2) => pipeline::promises_pipeline_settle,
    }
    family crate::modules::process_shared_vm {
        method "processRawUmask" (0) => raw_umask,
    }
    family crate::modules::v8_shared_vm {
        method "v8QueryObjects" (1) => query_objects,
    }
    family crate::modules::primordials_shared_vm {
        method "primordialsCopy" (7, beside) => copy,
    }
    family crate::modules::repl {
        method "replStart" (1) => start,
        method "replWriter" (1) => writer_call,
        method "replColoredWriter" (1) => colored_writer,
        method "replRecoverable" (1) => recoverable,
        method "replServer" (1) => construct,
        method "replIsValidSyntax" (1) => is_valid_syntax,
        method "replEmitExit" (0) => emit_exit,
        method "replLine" (1) => on_line,
        method "replFinish" (2) => finish,
        method "replDefaultEval" (4) => default_eval,
        method "replDisplayPrompt" (1) => display_prompt,
        method "replSetPrompt" (1) => set_prompt,
        method "replClearBufferedCommand" (0) => clear_buffered_command,
        method "replClose" (0) => close,
        method "replSetupHistory" (2) => setup_history,
        method "replComplete" (2) => complete,
        method "replCompleteOnEditorMode" (1) => complete,
        method "replDefineCommand" (2) => define_command,
        method "replCreateContext" (0) => create_context,
        method "replResetContext" (0) => reset_context,
        method "replBuiltinGet" (0) => builtin_get,
        method "replBuiltinSet" (1) => builtin_set,
        method "replUnderscoreGet" (0) => underscore_get_last,
        method "replUnderscoreSet" (1) => underscore_set_last,
        method "replUnderscoreErrorGet" (0) => underscore_get_error,
        method "replUnderscoreErrorSet" (1) => underscore_set_error,
        method "replCommandBreak" (0) => command_break,
        method "replCommandClear" (0) => command_clear,
        method "replCommandExit" (0) => command_exit,
        method "replCommandHelp" (0) => command_help,
        method "replCommandSave" (1) => command_save,
        method "replCommandLoad" (1) => command_load,
    }
    family crate::modules::cluster {
        method "clusterWorker" (1) => worker_construct,
        method "clusterWorkerForwardError" (2) => worker_forward_error,
        method "clusterWorkerForwardMessage" (2) => worker_forward_message,
        method "clusterWorkerKill" (0) => worker_kill,
        method "clusterWorkerSend" (0) => worker_send,
        method "clusterWorkerIsDead" (0) => worker_is_dead,
        method "clusterWorkerIsConnected" (0) => worker_is_connected,
        method "clusterSetupPrimary" (1) => primary::setup_primary,
        method "clusterFork" (1) => primary::fork,
        method "clusterDisconnect" (1) => primary::disconnect,
        method "clusterDisconnectedAll" (0) => primary::disconnected_all_tick,
        method "clusterPrimaryWorkerMessage" (2) => primary::worker_message,
        method "clusterPrimaryWorkerExit" (2) => primary::worker_exit,
        method "clusterPrimaryWorkerDisconnected" (0) => primary::worker_disconnected,
        method "clusterPrimaryInternalMessage" (2) => primary::internal_message,
        method "clusterPrimaryWorkerDisconnect" (0) => primary::worker_disconnect,
        method "clusterPrimaryWorkerDestroy" (1) => primary::worker_destroy,
        method "clusterRoundRobinConnection" (1) => primary::round_robin_connection,
        method "clusterRoundRobinListening" (0) => primary::round_robin_listening,
        method "clusterRoundRobinError" (1) => primary::round_robin_error,
        method "clusterSetupWorker" (0) => child::setup_worker,
        method "clusterChildDisconnected" (0) => child::disconnected,
        method "clusterChildExit" (0) => child::exit_now,
        method "clusterChildInternalMessage" (2) => child::internal_message,
        method "clusterChildServerListening" (0) => child::server_listening,
        method "clusterChildServerClosed" (0) => child::server_closed_count,
        method "clusterFakeHandleNoop" (0) => child::fake_handle_noop,
        method "clusterChildWorkerDisconnect" (0) => child::worker_disconnect,
        method "clusterChildWorkerDestroy" (0) => child::worker_destroy,
    }
    family crate::modules::test_runner {
        method "nodeTestRegister" (0) => register,
        method "nodeTestHook" (1) => global_hook,
        method "nodeTestRun" (1) => run_files,
        method "nodeTestRunRead" (0) => run_read,
        method "nodeTestRunDeliver" (0) => run_deliver,
        method "nodeTestRootMock" (0) => root_mock,
        method "nodeTestIllegalConstructor" (0) => illegal_constructor,
        method "nodeTestContextGet" (0) => context_get,
        method "nodeTestDiagnostic" (1) => diagnostic,
        method "nodeTestPlan" (1) => plan,
        method "nodeTestRunOnly" (1) => run_only,
        method "nodeTestDirective" (1) => directive,
        method "nodeTestSubtest" (0) => subtest,
        method "nodeTestContextHook" (1) => context_hook,
        method "nodeTestAssert" (0) => assertions::planned_assert,
        method "nodeTestBeforeExit" (0) => run::before_exit,
        method "nodeTestSettledFulfilled" (1) => run::settled_fulfilled,
        method "nodeTestSettledRejected" (1) => run::settled_rejected,
        method "nodeTestDone" (1) => run::done_callback,
        method "nodeTestResume" (0) => run::resume,
        method "nodeTestChainBefore" (0) => run::chain_before,
        method "nodeTestTimeout" (0) => run::timed_out,
        method "nodeTestProcessError" (1) => run::process_error,
        method "nodeTestWaitFor" (1) => wait_for::wait_for,
        method "nodeTestWaitPoll" (0) => wait_for::poll_again,
        method "nodeTestWaitFulfilled" (1) => wait_for::fulfilled,
        method "nodeTestWaitRejected" (1) => wait_for::rejected,
        method "nodeTestWaitTimeout" (0) => wait_for::timed_out,
        method "nodeTestMockFn" (0) => mock::fn_mock,
        method "nodeTestMockMethod" (2) => mock::method_mock,
        method "nodeTestMockReset" (0) => mock::tracker_reset,
        method "nodeTestMockRestoreAll" (0) => mock::tracker_restore_all,
        method "nodeTestMockNoop" (0) => mock::noop,
        method "nodeTestMockCall" (0) => mock::mock_call,
        method "nodeTestMockCalls" (0) => mock::mock_calls,
        method "nodeTestMockCallCount" (0) => mock::mock_call_count,
        method "nodeTestMockImplementation" (1) => mock::mock_implementation,
        method "nodeTestMockImplementationOnce" (1) => mock::mock_implementation_once,
        method "nodeTestMockResetCalls" (0) => mock::mock_reset_calls,
        method "nodeTestMockRestore" (0) => mock::mock_restore,
    }
    family crate::modules::contextify_shared_vm {
        method "contextifyScript" (0) => script,
        method "contextifyRunInContext" (0) => run_in_context,
        method "contextifyCreateCachedData" (0) => create_cached_data,
        method "contextifyCompileFunction" (0) => compile_function,
        method "contextifyMakeContext" (0) => make_context,
        method "contextifyIsContext" (1) => is_context,
        method "contextifyRejectCodeGeneration" (1) => reject_code_generation,
        method "contextifyConsoleMethod" (0) => console_method,
        method "contextifyScopeGet" (3) => scope_get,
        method "contextifyScopeSet" (4) => scope_set,
        method "contextifyScopeHas" (2) => scope_has,
    }
    family crate::modules::vm_shared_vm {
        method "vmScript" (1) => script,
        method "vmScriptRunInThisContext" (1) => script_run_in_this_context,
        method "vmScriptRunInContext" (2) => script_run_in_context,
        method "vmScriptRunInNewContext" (2) => script_run_in_new_context,
        method "vmCreateContext" (0) => create_context,
        method "vmCreateScript" (2) => create_script,
        method "vmRunInContext" (3) => run_in_context,
        method "vmRunInNewContext" (3) => run_in_new_context,
        method "vmRunInThisContext" (2) => run_in_this_context,
        method "vmIsContext" (1) => is_context,
        method "vmCompileFunction" (2) => compile_function,
        method "vmMeasureMemory" (0) => measure_memory,
    }
    family crate::modules::eval_globals_shared_vm {
        method "nodePrintEvalResult" (0) => print_result,
    }
    family commonjs {
        method "builtinExportValues" (2) => builtin_export_values,
    }
    family esm_wasm {
        method "esmWasmInstantiate" (6) => instantiate,
    }
    family crate::modules::util_callbackify_shared_vm {
        method "callbackify" (1) => callbackify,
    }
    family crate::modules::process_shared_vm {
        method "gc" (0) => collect_garbage,
    }
    family crate::modules::util_callbackify_shared_vm {
        method "utilCallbackified" (2) => callbackified,
        method "utilCallbackifySettled" (1) => settled,
        method "utilCallbackifyInvoke" (0) => invoke,
    }
    family crate::modules::util_system_error_shared_vm {
        method "uvErrName" (0) => errname,
        method "uvGetErrorMap" (0) => error_map,
        method "uvGetErrorMessage" (0) => error_message,
    }
    family crate::modules::util_shared_vm {
        method "parseEnv" (1) => parse_env,
    }
    family crate::modules::util_parse_args_shared_vm {
        method "parseArgs" (0) => parse,
        method "utilParseArgsPositional" (1) => positional_map,
    }
    family crate::modules::util_shared_vm {
        method "utilIsInsideNodeModules" (0) => is_inside_node_modules,
    }
    family crate::modules::util_module_shared_vm {
        method "utilTypeCheck" (1, beside) => types_check,
        method "utilKeyTypeCheck" (1) => key_type_check,
    }
    family crate::modules::util_inspect_shared_vm {
        method "utilInspect" (2) => inspect,
        method "utilFormat" (0) => format,
        method "utilFormatWithOptions" (1) => format_with_options_operation,
        method "utilInspectStylize" (2) => stylize_operation,
    }
    family crate::modules::util_module_shared_vm {
        method "utilInspectDefaultsGet" (0) => inspect_defaults_get,
        method "utilInspectDefaultsSet" (1) => inspect_defaults_set,
        method "utilColorAliasGet" (0) => color_alias_get,
        method "utilColorAliasSet" (1) => color_alias_set,
        method "utilLegacyIs" (1) => legacy_is,
        method "utilInherits" (2) => inherits,
        method "utilExtend" (2) => extend,
        method "utilDeprecate" (4) => deprecate,
        method "utilDeprecated" (0) => deprecated,
        method "utilGetCallSite" (0) => get_call_site,
        method "utilGetCallSitesPublic" (0) => get_call_sites,
        method "utilGetSystemErrorName" (1) => get_system_error_name,
        method "utilGetSystemErrorMessage" (1) => get_system_error_message,
        method "utilGetSystemErrorMap" (0) => get_system_error_map,
        method "utilErrnoException" (0) => errno_exception,
        method "utilExceptionWithHostPort" (0) => exception_with_host_port,
        method "utilStripVTControlCharacters" (1) => strip_vt_control_characters,
        method "utilToUSVString" (1) => to_usv_string,
        method "utilSetTraceSigInt" (1) => set_trace_sig_int,
        method "utilGlobalExport" (0) => global_export,
        method "utilPromisify" (1) => promisify,
        method "utilPromisified" (0) => promisified,
        method "utilPromisifySettle" (2) => promisify_settle,
        method "utilLog" (0) => log,
    }
    family crate::modules::util_debuglog_shared_vm {
        method "utilDebuglog" (2) => debuglog,
        method "utilDebugLogger" (0) => debug_logger,
        method "utilDebugEnabled" (0) => debug_enabled_get,
        method "utilDebugWrite" (0) => debug_write,
        method "utilNoop" (0) => noop,
    }
    family crate::modules::util_module_shared_vm {
        method "utilTransferableAbortSignal" (1) => transferable_abort_signal,
        method "utilTransferableAbortController" (0) => transferable_abort_controller,
        method "utilAborted" (2) => aborted,
        method "utilAbortedResolve" (0) => aborted_resolve,
    }
    family crate::modules::util_mime_shared_vm {
        method "mimeTypeConstruct" (1) => construct_type,
        method "mimeTypeGet" (0) => get_field,
        method "mimeTypeSet" (1) => set_field,
        method "mimeTypeToString" (0) => type_to_string,
        method "mimeParamsConstruct" (0) => construct_params,
        method "mimeParamsDelete" (1) => params_delete,
        method "mimeParamsGet" (1) => params_get,
        method "mimeParamsHas" (1) => params_has,
        method "mimeParamsSet" (2) => params_set,
        method "mimeParamsEntries" (0) => params_entries,
        method "mimeParamsKeys" (0) => params_keys,
        method "mimeParamsValues" (0) => params_values,
        method "mimeParamsToString" (0) => params_to_string,
    }
    family crate::modules::util_comparisons_shared_vm {
        method "utilDiff" (2) => diff,
        method "utilIsDeepStrictEqual" (2) => is_deep_strict_equal,
    }
    family crate::modules::util_shared_vm {
        method "utilProxyDetails" (0) => proxy_details,
        method "utilGetCallerLocation" (0) => get_caller_location,
        method "utilGetCallSites" (0) => get_call_sites,
        method "utilGuessHandleType" (1) => guess_handle_type,
        method "utilConstructorName" (0) => constructor_name,
        method "utilPreviewEntries" (0) => preview_entries,
    }
    family crate::modules::process_memory_shared_vm {
        method "availableMemory" (0) => available,
        method "constrainedMemory" (0) => constrained,
    }
    family crate::modules::process_shared_vm {
        method "uptime" (0) => uptime,
        method "processIrMark" (0) => ir_mark,
    }
    family crate::modules::process_metrics_shared_vm {
        #[cfg(unix)]
        method "processMetricsHrtime" (0) => hrtime,
        #[cfg(unix)]
        method "processMetricsHrtimeBigInt" (0) => hrtime_bigint,
        #[cfg(unix)]
        method "processMetricsCpu" (0) => process_cpu,
        #[cfg(unix)]
        method "processMetricsThreadCpu" (0) => thread_cpu,
        #[cfg(unix)]
        method "processMetricsResources" (0) => resources,
        #[cfg(unix)]
        method "processMetricsRss" (0) => rss,
        method "processMetricsMemoryUsage" (1) => memory_usage,
    }
    family crate::modules::process_execve_shared_vm {
        #[cfg(unix)]
        method "processExecve" (3) => execve,
    }
    family crate::modules::process_metrics_shared_vm {
        method "processMetricsPatchProcessObject" (1) => patch_process_object,
    }
    family crate::modules::process_shared_vm {
        method "processExitCodeGet" (0) => exit_code_get,
        method "processExitCodeSet" (1) => exit_code_set,
    }
    family crate::modules::process_fatal_exception_route {
        method "processDefaultFatalException" (2) => default_handler,
        method "processDispatchFatalException" (2) => dispatch,
    }
    family crate::modules::process_shared_vm {
        method "processExit" (1) => exit,
        method "processEmitExitEvent" (1) => emit_exit_event,
        method "reallyExit" (1) => really_exit,
    }
    family crate::modules::async_hook_registry_shared_vm {
        method "asyncHookFatalError" (1) => fatal_error,
    }
    family crate::modules::process_surface {
        method "processConstructor" (0) => constructor,
        method "processProtoAccess" (0) => proto_access,
        method "processLoadEnvFileNone" (0) => load_env_file_none,
        method "processKillPortable" (2) => kill_portable,
    }
    family crate::modules::event_limits_shared_vm {
        method "emitterProtoMaxGet" (0) => proto_max_get,
        method "emitterProtoMaxSet" (1) => proto_max_set,
    }
    family crate::modules::event_emitter_shared_vm {
        method "emitterConstructor" (1) => constructor,
        method "emitterInit" (1) => init,
        method "emitterProtoEventNames" (0) => proto_event_names,
        method "emitterProtoListeners" (1) => proto_listeners,
        method "emitterProtoRawListeners" (1) => proto_raw_listeners,
        method "emitterProtoListenerCount" (2) => proto_listener_count,
        method "emitterProtoAddListener" (2) => proto_add_listener,
        method "emitterProtoPrependListener" (2) => proto_prepend_listener,
        method "emitterProtoOnce" (2) => proto_once,
        method "emitterProtoPrependOnceListener" (2) => proto_prepend_once_listener,
        method "emitterProtoRemoveListener" (2) => proto_remove_listener,
        method "emitterProtoRemoveAllListeners" (1) => proto_remove_all_listeners,
        method "emitterProtoEmit" (1) => proto_emit,
    }
    family crate::modules::buffer_shared_vm {
        method "bufferGlobalGet" (0) => global_get,
        method "bufferGlobalSet" (1) => global_set,
    }
    family crate::modules::buffer_module {
        method "bufferClassConstructor" (3) => constructor,
        method "bufferFastConstructor" (3) => fast_constructor,
        method "bufferFrom" (3) => static_from,
        method "bufferOf" (0) => of,
        method "bufferAlloc" (3) => alloc,
        method "bufferAllocUnsafe" (1) => alloc_unsafe,
        method "bufferIsBuffer" (1) => is_buffer,
        method "bufferIsEncoding" (1) => is_encoding,
        method "bufferByteLength" (2) => byte_length,
        method "bufferStaticCompare" (2) => static_compare,
        method "bufferConcat" (2) => concat,
        method "bufferCopyBytesFrom" (3) => copy_bytes_from,
        method "bufferToString" (3) => to_string,
        method "bufferEquals" (1) => equals,
        method "bufferCompare" (5) => compare,
        method "bufferCopy" (4) => copy,
        method "bufferFill" (4) => fill,
        method "bufferWrite" (4) => write,
        method "bufferToJson" (0) => to_json,
        method "bufferSlice" (2) => slice,
        method "bufferInspect" (2) => inspect,
        method "bufferIndexOf" (3) => index_of,
        method "bufferSwap" (0) => swap,
        method "bufferEncodingSlice" (2) => encoding_slice,
        method "bufferEncodingWrite" (3) => encoding_write,
        method "bufferNumeric" (2) => numeric,
        method "bufferAliasGet" (0) => alias_get,
        method "bufferSlowBuffer" (1) => slow_buffer,
    }
    family crate::modules::module_shared_vm {
        method "moduleParentDeprecated" (0) => parent_deprecated,
        method "moduleEnableCompileCache" (1) => enable_compile_cache,
        method "moduleFlushCompileCache" (0) => flush_compile_cache,
        method "moduleGetCompileCacheDir" (0) => get_compile_cache_dir,
        method "moduleInitPaths" (0) => init_paths,
        method "moduleResolveLookupPaths" (2) => resolve_lookup_paths,
        method "moduleLoad" (2) => load,
        method "moduleExtensionDefault" (2) => extension_default,
    }
    family crate::host::shared_vm::commonjs {
        method "navigatorGet" (0) => navigator_get,
        method "lazyGlobalGet" (0) => lazy_global_get,
        method "lazyGlobalSet" (1) => lazy_global_set,
        method "taskQueueMicrotask" (1) => queue_microtask,
        method "taskQueueMicrotaskJob" (0) => queue_microtask_job,
        method "taskQueueMicrotaskRun" (0) => queue_microtask_run,
    }
    family crate::modules::text_decoder_shared_vm {
        method "textDecoderConstructor" (0) => decoder_constructor,
        method "textDecoderEncodingGet" (0) => decoder_encoding,
        method "textDecoderFatalGet" (0) => decoder_fatal,
        method "textDecoderIgnoreBomGet" (0) => decoder_ignore_bom,
        method "textDecoderDecodeMethod" (0) => decoder_decode,
    }
    family crate::modules::events_shared_vm {
        method "strictAssign" (3) => strict_assign,
        method "strictDelete" (2) => strict_delete,
        method "disposableFactory" (2) => disposable_factory,
        method "disposableDispose" (0) => disposable_dispose,
    }
    family crate::modules::process_shared_vm {
        method "processStreamWrite" (1) => stream_write,
        method "processStdioEnd" (3) => stdio_end,
        method "processStdioEndCallback" (0) => stdio_end_callback,
        method "processStdioReference" (0) => stdio_reference,
        method "processGlobalGet" (0) => global_get,
        method "processGlobalSet" (1) => global_set,
    }
    family crate::modules::process_stdin_shared_vm {
        method "processOpenStdin" (0) => open,
        method "processStdin" (0) => get,
        method "processStdinRead" (1) => read,
        method "processStdinPause" (0) => pause,
        method "processStdinRef" (0) => reference,
        method "processStdinPump" (0) => pump,
        method "processStdinDestroy" (2) => destroy,
    }
    family crate::modules::process_shared_vm {
        method "processCwd" (0) => cwd,
        method "processGetgroups" (0) => getgroups,
        method "processGetuid" (0) => getuid,
        method "processGeteuid" (0) => geteuid,
        method "processGetgid" (0) => getgid,
        method "processGetegid" (0) => getegid,
        method "processSetuid" (1) => setuid,
        method "processSeteuid" (1) => seteuid,
        method "processSetgid" (1) => setgid,
        method "processSetegid" (1) => setegid,
        method "processSetgroups" (1) => setgroups,
        method "processInitgroups" (2) => initgroups,
        method "processHrtime" (1) => hrtime,
        method "processHrtimeBigint" (0) => hrtime_bigint,
        method "processChdir" (1) => chdir,
        method "processUmask" (1) => umask,
        method "processKillNative" (2) => kill_native,
        method "processKill" (2) => kill,
    }
    family crate::modules::buffer_shared_vm {
        method "bufferConstructor" (0) => constructor,
    }
    family crate::modules::encoding_binding_shared_vm {
        method "encodingToAscii" (0) => to_ascii,
        method "encodingToUnicode" (0) => to_unicode,
    }
    family crate::modules::url_binding_shared_vm {
        method "urlBindingDomainToAscii" (0) => domain_to_ascii,
        method "urlBindingDomainToUnicode" (0) => domain_to_unicode,
        method "urlBindingFormat" (0) => format,
        method "urlBindingGetOrigin" (0) => get_origin,
        method "urlBindingParse" (0) => parse,
        method "urlBindingPathToFileUrl" (0) => path_to_file_url,
        method "urlBindingUpdate" (0) => update,
        method "urlBindingCanParse" (0) => can_parse,
    }
    family crate::modules::blob_binding_shared_vm {
        method "blobBindingCreate" (0) => create,
        method "blobBindingStoreDataObject" (0) => store_data_object,
        method "blobBindingGetDataObject" (0) => get_data_object,
        method "blobBindingRevokeObjectUrl" (0) => revoke_object_url,
        method "blobBindingConcat" (0) => concat,
        method "blobBindingCreateFromFilePath" (0) => create_from_file_path,
        method "blobHandleGetReader" (0) => get_reader,
        method "blobHandleSlice" (0) => slice,
        method "blobReaderPull" (0) => pull,
        method "blobReaderSetWakeup" (0) => set_wakeup,
    }
    family crate::modules::buffer_binding_shared_vm {
        method "bufferBindingAtob" (0) => atob,
        method "bufferBindingBtoa" (0) => btoa,
        method "bufferBindingByteLengthUtf8" (0, beside) => byte_length_utf8,
        method "bufferBindingCopy" (0) => copy,
        method "bufferBindingCompare" (0) => compare,
        method "bufferBindingCompareOffset" (0) => compare_offset,
        method "bufferBindingFill" (0) => fill,
        method "bufferBindingIndexOfBuffer" (0) => index_of_buffer,
        method "bufferBindingIndexOfNumber" (0) => index_of_number,
        method "bufferBindingIndexOfString" (0) => index_of_string,
        method "bufferBindingCopyArrayBuffer" (0) => copy_array_buffer,
        method "bufferBindingCreateUnsafeArrayBuffer" (0) => create_unsafe_array_buffer,
        method "bufferBindingArrayBufferAlignedOffset" (0) => array_buffer_aligned_offset,
        method "bufferBindingSwap16" (0) => swap16,
        method "bufferBindingSwap32" (0) => swap32,
        method "bufferBindingSwap64" (0) => swap64,
    }
    family crate::modules::buffer_predicates {
        method "bufferBindingIsUtf8" (1) => is_utf8,
        method "bufferBindingIsAscii" (1) => is_ascii,
        method "bufferBindingIsLatin1" (1) => is_latin1,
    }
    family crate::modules::buffer_binding_shared_vm {
        method "bufferBindingMask" (0) => mask,
        method "bufferBindingStringLengthUtf8" (0) => string_length_utf8,
        method "bufferBindingAsciiSlice" (0, beside) => ascii_slice,
        method "bufferBindingBase64Slice" (0, beside) => base64_slice,
        method "bufferBindingBase64urlSlice" (0, beside) => base64url_slice,
        method "bufferBindingLatin1Slice" (0, beside) => latin1_slice,
        method "bufferBindingHexSlice" (0, beside) => hex_slice,
        method "bufferBindingUcs2Slice" (0, beside) => ucs2_slice,
        method "bufferBindingUtf8Slice" (0, beside) => utf8_slice,
        method "bufferBindingBase64Write" (0) => base64_write,
        method "bufferBindingBase64urlWrite" (0) => base64url_write,
        method "bufferBindingHexWrite" (0) => hex_write,
        method "bufferBindingUcs2Write" (0) => ucs2_write,
        method "bufferBindingAsciiWrite" (0) => ascii_write,
        method "bufferBindingLatin1Write" (0) => latin1_write,
        method "bufferBindingUtf8Write" (0, beside) => utf8_write,
        method "bufferBindingSetDetachKey" (0) => set_detach_key,
    }
    family crate::modules::webstreams_shared_vm {
        method "webStreamsInitialize" (0) => initialize_globals,
    }
    family crate::modules::clone_shared_vm {
        method "markAsUncloneable" (1, beside) => mark_as_uncloneable,
        method "messagingStructuredClone" (2) => structured_clone,
    }
    family crate::modules::messaging_binding_shared_vm {
        method "messagingSetDeserializer" (1) => set_deserializer,
    }
    family crate::modules::clone_shared_vm {
        method "markAsUntransferable" (1) => mark_as_untransferable,
        method "isMarkedAsUntransferable" (1) => is_marked_as_untransferable,
    }
    family crate::modules::blob_shared_vm {
        method "webApisInitialize" (0) => initialize_globals,
    }
    family crate::modules::fetch_shared_vm {
        method "webFetchInitialize" (0) => initialize_globals,
    }
    family crate::modules::process_lazy_shared_vm {
        method "processSurfaceInitialize" (0) => initialize,
    }
    family commonjs {
        method "processReleaseInitialize" (0) => initialize_process_release,
    }
    family crate::modules::process_shared_vm {
        method "processRawDebug" (0) => raw_debug,
    }
    family crate::modules::report_configuration_shared_vm {
        method "processReport" (0) => report,
        method "reportConfigGet" (0) => get,
        method "reportConfigSet" (0) => set,
        method "reportBindingGet" (1) => binding_get_report,
        method "reportBindingWrite" (4) => binding_write_report,
        method "reportGet" (1) => get_report,
        method "reportWrite" (2) => write_report,
        method "reportPropertySet" (1) => set_property,
        method "reportSignal" (1) => signal_report,
    }
    family crate::modules::process_shared_vm {
        method "processLoadEnvFile" (1) => load_env_file,
        method "processEnvSet" (4) => env_set,
        method "processEnvDefineProperty" (3) => env_define_property,
        method "processEnvDeleteProperty" (2) => env_delete_property,
    }
    family crate::modules::process_binding_shared_vm {
        method "processBinding" (1) => binding,
    }
    family crate::modules::process_shared_vm {
        method "processSetUncaughtExceptionCaptureCallback" (1) => set_uncaught_exception_capture_callback,
        method "processHasUncaughtExceptionCaptureCallback" (0) => has_uncaught_exception_capture_callback,
        method "processAddUncaughtExceptionCaptureCallback" (1) => add_uncaught_exception_capture_callback,
        method "processGetActiveHandles" (0) => get_active_handles,
        method "nextTick" (1, beside) => next_tick,
        method "processStartListeningSignal" (1) => start_listening_signal,
        method "processStopListeningSignal" (1) => stop_listening_signal,
    }
    family crate::modules::child_process_ipc_shared_vm {
        method "processIpcListenerReference" (1) => listener_reference,
    }
    family commonjs {
        method "require" (1) => require,
    }
    family crate::host::hmr {
        method "hmrApply" (1) => apply_operation,
        method "hmrHotAccept" (2) => hot_accept,
        method "hmrHotDispose" (1) => hot_dispose,
        method "hmrHotDecline" (0) => hot_decline,
        method "hmrHotInvalidate" (0) => hot_invalidate,
    }
    family commonjs {
        method "resolve" (2) => resolve,
        method "resolvePaths" (1) => resolve_paths,
    }
    family crate::modules::ipc_serdes_shared_vm {
        method "ipcSerdesSerialize" (2) => serialize_native,
        method "ipcSerdesDeserialize" (1) => deserialize_native,
    }
    family crate::modules::child_process_options_shared_vm {
        method "childProcessSyncOptions" (2) => sync_options,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessReference" (2, beside) => reference_child,
        method "childProcessHandleReference" (0) => reference_handle,
        method "childProcessHandleHasRef" (0) => handle_has_ref,
        method "childProcessDispose" (1) => dispose_child,
    }
    family crate::modules::child_process_options_shared_vm {
        method "childProcessValidateFile" (1) => validate_file,
        method "childProcessPrepareOptions" (2) => prepare,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessSpawnSync" (3) => spawn_sync,
    }
    family crate::modules::child_process_exec_shared_vm {
        method "execFile" (4) => exec_file,
        method "exec" (3) => exec,
        method "childProcessPromiseExec" (1) => promise_exec,
        method "childProcessPromiseExecSettled" (3) => promise_settled,
    }
    family crate::modules::node_errors_shared_vm {
        method "nodeErrorConstructor" (0) => constructor,
        method "errorSourcePositions" (0) => source_positions,
        method "errorSetSourceMapsEnabled" (1) => set_source_maps_enabled,
        method "errorTriggerUncaughtException" (2) => trigger_uncaught_exception,
    }
    family commonjs {
        method "consoleGlobalInitialize" (0) => initialize_console_global,
    }
    family crate::modules::crypto_node {
        method "cryptoGlobalInitialize" (0) => binding::install_global_operation,
    }
    family crate::modules::console_shared_vm {
        method "consoleWrite" (0) => write [row plain_text(1, "consoleWritePlain")],
        method "consoleWritePlain" (0) => write_plain,
        method "consoleLoad" (0) => load,
    }
    family crate::modules::console_class_shared_vm {
        method "consoleMethod" (0) => invoke,
        method "consoleConstructor" (1) => constructor,
        method "consoleNoop" (0) => noop,
        method "consoleContext" (1) => context,
        method "consoleCreateTask" (0) => create_task,
        method "consoleTaskRun" (1) => task_run,
    }
    family crate::modules::process_shared_vm {
        method "processWarningListenerInitialize" (0) => initialize_warning_listener,
    }
    family crate::modules::process_warning_shared_vm {
        method "processEmitWarning" (4) => emit,
        method "processEmitWarningEvent" (0) => emit_event,
        method "processOnWarning" (1) => on,
    }
    family crate::modules::process_shared_vm {
        method "processEmitWarningInitialize" (0) => initialize_emit_warning,
        method "processEnvInitialize" (0) => initialize_env,
        method "processIdentityInitialize" (0) => initialize_identity,
        method "processStreamTerminal" (0) => initialize_terminal,
    }
    family crate::modules::async_hooks_shared_vm {
        method "asyncExecutionId" (0) => execution_id,
        method "asyncTriggerId" (0) => trigger_id,
        method "asyncExecutionResource" (0) => execution_resource,
    }
    family crate::modules::async_hook_registry_shared_vm {
        method "asyncHookInit" (7) => initialize_hook,
        method "asyncHookEnable" (1) => enable,
        method "asyncHookDisable" (1) => disable,
        method "asyncHooksEnabled" (0) => enabled,
    }
    family crate::modules::async_hooks_shared_vm {
        method "asyncDefaultTriggerScope" (2) => default_trigger_scope,
        method "asyncGetDefaultTrigger" (0) => get_default_trigger,
        method "asyncExternalInit" (3) => external_init,
        method "asyncQueueDestroyAsyncId" (1) => queue_destroy_async_id,
    }
    family crate::modules::promise_hooks_shared_vm {
        method "asyncSetPromiseHooks" (1) => set_registry,
    }
    family crate::modules::async_hooks_shared_vm {
        method "asyncPromisePrune" (0) => prune_promises,
    }
    family crate::modules::shared_event_loop {
        method "asyncTickInvoke" (0) => invoke_tick,
    }
    family crate::modules::async_hook_registry_shared_vm {
        method "asyncHookDispatch" (2) => dispatch,
    }
    family crate::modules::async_hooks_shared_vm {
        method "asyncDestroyDispatch" (0) => destroy_dispatch,
    }
    family crate::modules::emitter_async_resource_shared_vm {
        method "emitterAsyncConstructor" (0) => constructor,
        method "emitterAsyncResourceConstructor" (0) => initialize,
        method "emitterAsyncReferencingConstructor" (3) => initialize_referencing,
        method "emitterAsyncEmit" (1) => emit,
        method "emitterAsyncDestroy" (0) => destroy,
        method "emitterAsyncId" (0) => async_id,
        method "emitterAsyncTriggerId" (0) => trigger_async_id,
        method "emitterAsyncResource" (0) => async_resource,
        method "emitterAsyncEventEmitter" (0) => event_emitter,
    }
    family crate::modules::node_errors_shared_vm {
        method "nodeErrorToString" (0) => to_string,
        method "nodeErrorBrand" (0) => brand,
    }
    family crate::modules::util_style_shared_vm {
        method "styleText" (2) => style_text,
    }
    family crate::modules::child_process_exec_shared_vm {
        method "execFileEvent" (2) => event,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessShellArgsWarning" (1) => shell_args_warning,
    }
    family crate::modules::child_process_ipc_shared_vm {
        #[cfg(unix)]
        method "childProcessForkChild" (2) => fork_child,
    }
    family crate::modules::child_process_fork_shared_vm {
        method "childProcessForkPlan" (3) => plan,
    }
    family crate::modules::child_process_ipc_shared_vm {
        method "ipcSend" (4) => send,
        method "ipcDisconnect" (0) => disconnect,
        method "ipcDescriptor" (0) => descriptor,
        method "ipcReference" (0) => reference,
        method "ipcReferenceCounted" (0) => reference_counted,
        method "ipcComplete" (2) => complete,
        method "ipcCloseHandle" (1) => close_transferred_handle,
        method "ipcDecode" (4) => decode,
        method "ipcEmit" (3) => emit,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessConstruct" (3) => construct_child,
        method "childProcessPrototypeSpawn" (1) => prototype_spawn,
        method "childProcessSpawnFailed" (3) => spawn_failed,
        method "childProcessSpawnFailedRun" (0) => spawn_failed_run,
        method "childProcessSpawnFailedFlush" (0) => spawn_failed_flush,
        method "childProcessSpawnFailedClosed" (0) => spawn_failed_closed,
        method "childProcessSpawnSucceeded" (1) => spawn_succeeded,
        method "childProcessSpawnSucceededRun" (0) => spawn_succeeded_run,
        method "childProcessFlushStdio" (1) => queue_stdio_flush,
        method "childProcessFlushStdioRun" (1) => flush_stdio,
        method "childProcessRead" (2) => request_read,
        method "childProcessReadExtra" (2) => request_extra_read,
        method "childProcessRegister" (5) => register_child,
        method "childProcessStreamClosed" (0) => stream_closed,
        method "childProcessWrite" (3) => write_child,
        method "childProcessWriteExtra" (4) => write_extra_child,
    }
    family crate::modules::child_process_input_shared_vm {
        method "childProcessInputComplete" (2) => complete,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessEnd" (2) => end_child,
        method "childProcessEndExtra" (3) => end_extra_child,
        method "childProcessDestroyInput" (3) => destroy_input,
        method "childProcessPrepareExit" (3) => prepare_exit,
    }
    family crate::modules::child_process_class_shared_vm {
        method "childProcessClassConstruct" (0) => construct,
        method "childProcessKill" (0) => kill,
        method "childProcessRef" (0) => reference_method,
        method "childProcessUnref" (0) => unreference_method,
        method "childProcessDisposeMethod" (0) => dispose_method,
        method "childProcessDispatch" (3) => dispatch,
        method "childProcessOutputRead" (0) => output_read,
        method "childProcessDestroyReceiver" (0) => destroy_receiver,
        method "childProcessInputWrite" (3) => input_write,
        method "childProcessInputFinal" (1) => input_final,
        method "childProcessInputDestroy" (2) => input_destroy,
        method "childProcessExtraRead" (0) => extra_read,
        method "childProcessExtraWrite" (3) => extra_write,
        method "childProcessExtraFinal" (1) => extra_final,
        method "childProcessInitialize" (4) => initialize,
        method "childProcessAbort" (0) => abort,
        method "childProcessReportError" (0) => report_error,
        method "childProcessTimeout" (0) => timeout,
        method "childProcessSpawnPublic" (3) => spawn,
        method "childProcessSpawnSyncPublic" (3) => spawn_sync,
        method "childProcessExecSync" (2) => exec_sync,
        method "childProcessExecFileSync" (3) => exec_file_sync,
        method "childProcessFork" (3) => fork,
    }
    family crate::modules::path_shared_vm {
        method "pathJoin" (0) => join_operation,
        method "pathResolve" (0) => resolve_operation,
        method "pathRelative" (2) => relative_operation,
        method "pathBasename" (2) => basename_operation,
        method "pathDirname" (1) => dirname_operation,
        method "pathExtname" (1) => extname_operation,
        method "pathNormalize" (1) => normalize_operation,
        method "pathIsAbsolute" (1) => is_absolute_operation,
        method "pathToNamespacedPath" (1) => to_namespaced_path_operation,
        method "pathParse" (1) => parse_operation,
        method "pathFormat" (1) => format_operation,
        method "pathMatchesGlob" (2) => matches_glob_operation,
    }
    family crate::modules::domain_trampoline {
        method "domainTrampolineCall" (0) => call,
    }
    family crate::modules::os_binding_shared_vm {
        #[cfg(unix)]
        method "osAvailableParallelism" (0) => available_parallelism,
        #[cfg(unix)]
        method "osBindingCpus" (0) => cpus,
        #[cfg(unix)]
        method "osBindingHome" (0) => home,
        #[cfg(unix)]
        method "osBindingHostname" (0) => hostname,
        #[cfg(unix)]
        method "osBindingInterfaces" (0) => interfaces,
        #[cfg(unix)]
        method "osBindingLoadavg" (0) => loadavg,
        #[cfg(unix)]
        method "osBindingGetPriority" (0) => get_priority,
        #[cfg(unix)]
        method "osBindingInformation" (0) => information,
        #[cfg(unix)]
        method "osBindingUserInfo" (0) => user_info,
        #[cfg(unix)]
        method "osBindingSetPriority" (0) => set_priority,
        #[cfg(unix)]
        method "osBindingTempdir" (0) => tempdir,
        #[cfg(unix)]
        method "osBindingUptime" (0) => uptime,
    }
    family crate::modules::os_shared_vm {
        method "osString" (0) => string_operation,
        method "osFreemem" (0) => freemem_operation,
        method "osTotalmem" (0) => totalmem_operation,
        method "osUptime" (0) => uptime_operation,
        method "osNetworkInterfaces" (0) => network_interfaces_operation,
        method "osFact" (0) => fact,
        method "osGetPriority" (1) => get_priority,
        method "osSetPriority" (2) => set_priority,
        method "osUserInfo" (1) => user_info,
    }
    family crate::modules::util_system_error_shared_vm {
        method "systemErrorField" (0) => system_error_field,
        method "systemErrorConstructor" (0) => system_error_constructor,
    }
    family crate::modules::module_shared_vm {
        method "moduleConstruct" (0) => construct,
        method "moduleConstructorGet" (0) => constructor_get,
        method "moduleParentGet" (0) => parent_get,
        method "moduleParentSet" (1) => parent_set,
        method "moduleRequire" (1) => require,
        method "moduleCompile" (3) => compile,
    }
    family commonjs {
        method "moduleRunMain" (1) => module_run_main,
    }
    family crate::modules::net_lookup_shared_vm {
        method "netLookupResult" (3) => result,
        method "netLookupError" (2) => error,
        method "netGetAutoSelectFamily" (0) => get_default,
        method "netSetAutoSelectFamily" (1) => set_default,
    }
    family crate::modules::net_shared_vm {
        method "netGetAutoSelectFamilyAttemptTimeout" (0) => get_timeout,
        method "netSetAutoSelectFamilyAttemptTimeout" (1) => set_timeout,
        method "netIsIP" (1) => is_ip,
        method "netIsIPv4" (1) => is_ipv4,
        method "netIsIPv6" (1) => is_ipv6,
        method "netDeliverConnection" (0) => deliver_connection,
    }
    family crate::modules::net_reference_shared_vm {
        method "netSocketReference" (2, beside) => reference_socket,
        method "netSocketUnrefTimeout" (1) => unref_timeout,
        method "netServerReference" (2) => reference_server,
        method "netListenerHasRef" (0) => handle_has_ref,
    }
    family crate::modules::net_shared_vm {
        method "netListenError" (2) => listen_error,
        method "netDeliverConnect" (0) => deliver_connect,
    }
    family crate::modules::net_socket_options {
        method "netServerInitializeOptions" (2) => initialize_server,
    }
    family crate::modules::net_server_admission {
        method "netServerOnConnection" (3) => on_connection,
    }
    family crate::modules::net_reference_shared_vm {
        method "netSocketCreateHandle" (1) => create_socket_handle,
        method "netHandleClose" (0) => close,
        method "netHandleReadStart" (0) => read_start,
        method "netHandleReadStop" (0) => read_stop,
        method "netHandleHasPendingRead" (0) => has_pending_read,
    }
    family crate::modules::net_socket_address {
        method "netSocketPeerName" (1) => peer,
        method "netSocketLocalName" (1) => local,
        method "netSocketEndpointView" (1) => view,
    }
    family crate::modules::net_socket_read {
        method "netSocketRead" (2, beside) => read,
        method "netSocketReadAfterConnect" (0) => read_after_connect,
        method "netSocketInitializeRead" (2) => initialize,
        method "netParentReadingGet" (0) => parent_reading_get,
        method "netParentReadingSet" (1) => parent_reading_set,
    }
    family crate::modules::net_reference_shared_vm {
        method "netHandleCloseComplete" (0) => close_complete,
    }
    family crate::modules::stream_binding {
        method "nativeStreamConnectWrap" (0) => connect_wrap,
        method "nativeStreamShutdownWrap" (0) => shutdown_wrap,
        method "nativeStreamConnect" (0) => connect4,
        method "nativeStreamConnect6" (0) => connect6,
        method "nativeStreamShutdown" (0) => shutdown,
    }
    family crate::modules::shared_event_loop {
        method "nativeOptionalCallbackSlot" (1) => optional_callback,
    }
    family crate::modules::udp_binding {
        method "udpBroadcast" (1) => broadcast,
        method "udpTtl" (1) => ttl,
        method "udpMulticastTtl" (1) => multicast_ttl,
        method "udpMulticastLoop" (1) => multicast_loop,
        method "udpBufferSize" (3) => buffer_size,
        method "udpDisconnect" (0) => disconnect,
        method "udpOpen" (1) => open,
        method "udpMulticastInterface" (1) => multicast_interface,
        method "udpJoinMembership" (2) => join_membership,
        method "udpLeaveMembership" (2) => leave_membership,
        method "udpJoinSourceMembership" (3) => join_source_membership,
        method "udpLeaveSourceMembership" (3) => leave_source_membership,
    }
    family crate::modules::dgram_shared_vm {
        method "dgramSocketConstruct" (2) => socket_construct,
        method "dgramCreateSocket" (2) => create_socket,
        method "dgramHandleLookup" (2) => handle_lookup,
        method "dgramCloseOnAbort" (0) => close_on_abort,
        method "dgramOnMessage" (4) => on_message,
        method "dgramOnError" (3) => on_error,
        method "dgramListenSuccess" (0) => listen_success,
        method "dgramListenError" (0) => listen_error,
        method "dgramBind" (2) => bind,
        method "dgramBindRemove" (0) => bind_remove,
        method "dgramBindListening" (0) => bind_listening,
        method "dgramAfterBindLookup" (2) => after_bind_lookup,
        method "dgramConnect" (3) => connect,
        method "dgramConnectNow" (0) => connect_now,
        method "dgramAfterConnectLookup" (2) => after_connect_lookup,
        method "dgramConnectFailed" (0) => connect_failed,
        method "dgramEmitEvent" (0) => emit_event,
        method "dgramDisconnect" (0) => disconnect,
        method "dgramSend" (6) => send,
        method "dgramSendTo" (6) => send_to,
        method "dgramAsyncDispose" (0) => async_dispose,
        method "dgramQueuedSend" (0) => queued_send,
        method "dgramAfterSendLookup" (2) => after_send_lookup,
        method "dgramEmitError" (0) => emit_error,
        method "dgramAfterSend" (2) => after_send,
        method "dgramClose" (1) => close,
        method "dgramQueuedClose" (0) => queued_close,
        method "dgramAddress" (0) => address,
        method "dgramRemoteAddress" (0) => remote_address,
        method "dgramSetBroadcast" (1) => set_broadcast,
        method "dgramSetTtl" (1) => set_ttl,
        method "dgramSetMulticastTtl" (1) => set_multicast_ttl,
        method "dgramSetMulticastLoopback" (1) => set_multicast_loopback,
        method "dgramSetMulticastInterface" (1) => set_multicast_interface,
        method "dgramAddMembership" (2) => add_membership,
        method "dgramDropMembership" (2) => drop_membership,
        method "dgramAddSourceMembership" (3) => add_source_membership,
        method "dgramDropSourceMembership" (3) => drop_source_membership,
        method "dgramRef" (0) => reference_method,
        method "dgramUnref" (0) => unreference_method,
        method "dgramSetRecvBufferSize" (1) => set_recv_buffer_size,
        method "dgramSetSendBufferSize" (1) => set_send_buffer_size,
        method "dgramGetRecvBufferSize" (0) => get_recv_buffer_size,
        method "dgramGetSendBufferSize" (0) => get_send_buffer_size,
        method "dgramGetSendQueueSize" (0) => get_send_queue_size,
        method "dgramGetSendQueueCount" (0) => get_send_queue_count,
        method "dgramHealthCheck" (0) => health_check,
    }
    family crate::modules::udp_binding {
        method "udpConstruct" (0) => construct,
        method "udpSendWrap" (0) => send_wrap,
        method "udpBind" (0) => bind4,
        method "udpBind6" (0) => bind6,
        method "udpConnect" (0) => connect4,
        method "udpConnect6" (0) => connect6,
        method "udpRecvStart" (0) => recv_start,
        method "udpRecvStop" (0) => recv_stop,
        method "udpSend" (0) => send4,
        method "udpSend6" (0) => send6,
        method "udpSockName" (0) => sock_name,
        method "udpPeerName" (0) => peer_name,
        method "udpQueueSize" (0) => queue_size,
        method "udpQueueCount" (0) => queue_count,
        method "udpFd" (0) => fd,
        method "udpDeliverMessage" (0) => deliver_message,
        method "udpDeliverSend" (0) => deliver_send,
    }
    family crate::modules::stream_binding {
        method "nativeStreamWriteWrap" (0) => write_wrap,
        method "nativeStreamPrepareCompletion" (2) => prepare_completion,
        method "nativeStreamWriteBuffer" (0) => write_buffer,
        method "nativeStreamReadStart" (0) => read_start,
        method "nativeStreamReadStop" (0) => read_stop,
        method "nativeStreamCopyRead" (1) => copy_read,
        method "nativeStreamDeliverRead" (3) => deliver_read,
    }
    family crate::modules::tcp_binding {
        method "nativeTcpFd" (0) => fd,
    }
    family crate::modules::native_async_wrap {
        method "nativeAsyncWrapConstruct" (0) => abstract_constructor,
        method "nativeAsyncWrapId" (0) => get_id,
        method "nativeAsyncWrapProvider" (0) => get_provider,
        method "nativeAsyncWrapReset" (1) => async_reset,
    }
    family crate::modules::pipe_binding {
        method "nativePipeConstruct" (1) => construct,
        method "nativePipeOpen" (1) => open,
        method "nativePipeBind" (1) => bind,
        method "nativePipeReadStart" (0) => read_start,
        method "nativePipeReadStop" (0) => read_stop,
        method "nativePipeWriteUtf8" (3) => write_utf8,
        method "nativePipeWriteBuffer" (3) => write_buffer,
        method "nativePipeClose" (0) => close,
        method "nativePipeRef" (0) => ref_handle,
        method "nativePipeUnref" (0) => unref_handle,
        method "nativePipeHasRef" (0) => has_ref,
        method "nativePipeFd" (0) => fd,
        method "nativePipeQueue" (0) => queue,
        method "nativePipeWriteComplete" (2) => write_complete,
        method "nativePipePrepareRead" (1) => prepare_read,
        method "nativePipeReadComplete" (1) => read_complete,
    }
    family crate::modules::tcp_binding {
        method "nativeTcpConstruct" (1) => construct,
        method "nativeTcpBind" (0) => bind4,
        method "nativeTcpBind6" (0) => bind6,
        method "nativeTcpListen" (0) => listen,
        method "nativeTcpName" (0) => name,
        method "nativeTcpQueue" (0) => queue,
        method "nativeTcpClose" (0) => close,
        method "nativeTcpRef" (0) => reference_on,
        method "nativeTcpUnref" (0) => reference_off,
        method "nativeTcpHasRef" (0) => has_ref,
    }
    family crate::modules::net_reference_shared_vm {
        method "netHandleGetSockName" (0) => get_sock_name,
        method "netHandleGetPeerName" (0) => get_peer_name,
    }
    family crate::modules::net_server_admission {
        method "netServerGetConnections" (2) => get_connections,
        method "netServerConnectionsResult" (0) => connections_result,
    }
    family crate::modules::net_reference_shared_vm {
        method "netHandleSetNoDelay" (0) => set_no_delay,
        method "netHandleSetKeepAlive" (0) => set_keep_alive,
        method "netHandleSetTypeOfService" (0) => set_type_of_service,
        method "netHandleGetTypeOfService" (0) => get_type_of_service,
    }
    family crate::modules::net_socket_options {
        method "netSocketInitializeOptions" (2) => initialize,
        method "netSocketSetNoDelay" (2) => no_delay,
        method "netSocketSetKeepAlive" (5) => keep_alive,
    }
    family crate::modules::net_shared_vm {
        method "netServerInitEmitter" (1) => initialize_server_emitter,
        method "netSocketInitEnd" (3) => initialize_end,
        method "netSocketReadableEnd" (1) => readable_end,
        method "netSocketWriteAfterFin" (4) => write_after_fin,
    }
    family crate::modules::net_options_shared_vm {
        method "netSocketOptions" (2) => socket_options,
        method "netServerOptions" (1) => server_options,
    }
    family crate::modules::net_endpoint_shared_vm {
        method "netNormalizeEndpoint" (4) => normalize,
    }
    family crate::modules::net_shared_vm {
        method "netConnect" (4) => connect_operation,
    }
    family crate::modules::event_emitter_shared_vm {
        method "emitterRemoveListener" (3, beside) => remove_listener,
        method "emitterEmitListeners" (4, beside) => emit_listeners,
    }
    family crate::modules::event_constructor_shared_vm {
        method "emitterCaptureDefaultGet" (0) => default_get,
        method "emitterCaptureDefaultSet" (1) => default_set,
        method "emitterCaptureRejected" (1) => capture_rejected,
        method "emitterCaptureDeliver" (1) => capture_deliver,
    }
    family crate::modules::event_emitter_shared_vm {
        method "emitterAddListener" (4, beside) => add_listener,
        method "emitterOnce" (4, beside) => once,
        method "emitterOnceInvoke" (0) => once_invoke,
    }
    family crate::modules::event_limits_shared_vm {
        method "eventsDefaultMaxGet" (0) => default_get,
    }
    family crate::modules::events_shared_vm {
        method "eventGlobalsInitialize" (0) => initialize_event_globals,
        method "eventsListenerCount" (2) => listener_count,
        method "eventsGetEventListeners" (2) => get_event_listeners,
        method "eventsAddAbortListener" (2) => add_abort_listener,
        method "abortListenerDispose" (0) => abort_listener_dispose,
        method "abortedListenerJob" (0) => aborted_listener_job,
    }
    family crate::modules::events_once_shared_vm {
        method "eventsOnce" (2) => once,
        method "eventsOnceResolve" (0) => once_resolve,
        method "eventsOnceError" (1) => once_error,
        method "eventsOnceAbort" (0) => once_abort,
        method "eventsOn" (2) => on,
        method "eventsOnNext" (0) => on_next,
        method "eventsOnReturn" (0) => on_return,
        method "eventsOnThrow" (1) => on_throw,
        method "eventsOnEvent" (0) => on_event,
        method "eventsOnError" (1) => on_error,
        method "eventsOnAbort" (0) => on_abort,
        method "eventsOnClose" (0) => on_close,
    }
    family crate::modules::event_target_shared_vm {
        method "eventConstructor" (1) => event_constructor,
        method "eventGet" (0) => event_get,
        method "eventIsTrusted" (0) => event_is_trusted,
        method "eventSetReturnValue" (1) => event_set_return_value,
        method "eventSetCancelBubble" (1) => event_set_cancel_bubble,
        method "eventPreventDefault" (0) => event_prevent_default,
        method "eventStopPropagation" (0) => event_stop_propagation,
        method "eventStopImmediatePropagation" (0) => event_stop_immediate_propagation,
        method "eventComposedPath" (0) => event_composed_path,
        method "eventInitEvent" (1) => event_init_event,
        method "eventInspect" (2) => event_inspect,
        method "customEventConstructor" (1) => custom_event_constructor,
        method "customEventDetail" (0) => custom_event_detail,
        method "eventTargetConstructor" (0) => event_target_constructor,
        method "eventTargetAddEventListener" (2) => add_event_listener,
        method "eventTargetRemoveEventListener" (2) => remove_event_listener,
        method "eventTargetDispatchEvent" (1) => dispatch_event,
        method "eventTargetSignalRemove" (0) => signal_remove,
        method "eventTargetInspect" (2) => event_target_inspect,
        method "eventTargetQueueError" (1) => queue_listener_error,
        method "eventTargetRethrow" (0) => rethrow_listener_error,
    }
    family crate::modules::abort_controller_shared_vm {
        method "abortSignalConstructor" (0) => signal_constructor,
        method "abortSignalAborted" (0) => signal_aborted,
        method "abortSignalReason" (0) => signal_reason,
        method "abortSignalThrowIfAborted" (0) => signal_throw_if_aborted,
        method "abortSignalGetOnabort" (0) => signal_get_onabort,
        method "abortSignalSetOnabort" (1) => signal_set_onabort,
    }
    family crate::modules::event_target_shared_vm {
        method "eventHandlerInvoke" (0) => event_handler_invoke,
    }
    family crate::modules::abort_controller_shared_vm {
        method "abortSignalStaticAbort" (0) => static_abort,
        method "abortSignalStaticTimeout" (1) => static_timeout,
        method "abortSignalTimeoutFire" (0) => timeout_fire,
        method "abortSignalStaticAny" (1) => static_any,
        method "abortSignalInspect" (2) => signal_inspect,
        method "abortSignalAbort" (2) => abort_operation,
        method "abortControllerConstructor" (0) => controller_constructor,
        method "abortControllerSignal" (0) => controller_get_signal,
        method "abortControllerAbort" (0) => controller_abort,
        method "abortControllerInspect" (2) => controller_inspect,
    }
    family crate::modules::dom_exception_shared_vm {
        method "domExceptionConstructor" (0) => constructor,
        method "domExceptionGet" (0) => getter,
    }
    family crate::modules::event_limits_shared_vm {
        method "eventsDefaultMaxSet" (1) => default_set,
        method "eventsMaxGet" (1) => global_get,
        method "eventsMaxSet" (1) => global_set,
    }
    family crate::modules::event_emitter_shared_vm {
        method "emitterListenerCount" (3, beside) => count,
    }
    family crate::modules::zlib_native_shared_vm {
        method "BrotliEncoder" (0) => create_brotli_encoder,
        method "BrotliDecoder" (0) => create_brotli_decoder,
        method "ZstdCompress" (0) => create_zstd_compress,
        method "ZstdDecompress" (0) => create_zstd_decompress,
        method "Zlib" (0) => create,
        method "zlibNativeParams" (0) => params,
        method "zlibNativeReset" (0) => reset,
        method "zlibNativeCrc32" (2) => crc32,
        method "zlibNativeInit" (0) => initialize,
        method "zlibNativeWrite" (0) => write,
        method "zlibNativeWriteSync" (0) => write_sync,
        method "zlibNativeClose" (0) => close,
        method "zlibNativePoll" (0) => poll,
    }
    family crate::modules::zlib_shared_vm {
        method "zlibConstruct" (1) => construct,
        method "zlibAbstract" (0) => construct_abstract,
        method "zlibProcessCallback" (0) => process_callback,
        method "zlibResumeOnRead" (1) => resume_on_read,
        method "zlibOnError" (3) => on_error,
        method "zlibSyncOnError" (1) => sync_on_error,
        method "zlibTransform" (3) => transform,
        method "zlibProcessChunk" (3) => process_chunk_method,
        method "zlibFlushLast" (1) => flush_last,
        method "zlibFinal" (1) => final_,
        method "zlibFlush" (2) => flush,
        method "zlibClose" (1) => close,
        method "zlibDestroy" (2) => destroy,
        method "zlibReset" (0) => reset,
        method "zlibParams" (3) => params,
        method "zlibParamsAfterFlush" (0) => params_after_flush,
        method "zlibClosed" (0) => closed,
        method "zlibBytesRead" (0) => bytes_read,
        method "zlibSetBytesRead" (1) => set_bytes_read,
        method "zlibSyncWrapper" (2) => sync_wrapper,
        method "zlibAsyncWrapper" (3) => async_wrapper,
        method "zlibBufferOnData" (1) => buffer_on_data,
        method "zlibBufferOnError" (1) => buffer_on_error,
        method "zlibBufferOnEnd" (0) => buffer_on_end,
        method "zlibFactory" (1) => factory,
        method "zlibCrc32" (1) => crc32,
    }
    family crate::modules::readline_shared_vm {
        method "readlineSetRawMode" (1) => set_raw_mode,
        method "readlineQuestionInternal" (2) => question_internal,
        method "readlineOnLine" (1) => on_line,
        method "readlineQuestionCancel" (0) => question_cancel,
        method "readlineWriteToOutput" (1) => write_to_output,
        method "readlineAddHistory" (0) => add_history,
        method "readlineRefreshLine" (0) => refresh_line,
        method "readlineNormalWrite" (1) => normal_write,
        method "readlineInsertString" (1) => insert_string,
        method "readlineDeleteLeft" (0) => delete_left,
        method "readlineDeleteRight" (0) => delete_right,
        method "readlineDeleteLineLeft" (0) => delete_line_left,
        method "readlineDeleteLineRight" (0) => delete_line_right,
        method "readlineLine" (0) => line,
        method "readlineHistoryNext" (0) => history_next,
        method "readlineHistoryPrev" (0) => history_prev,
        method "readlineGetDisplayPos" (1) => get_display_pos,
        method "readlineMoveCursor" (1) => move_cursor_by,
        method "readlineTtyWrite" (2) => tty_write,
        method "readlineKeypressData" (1) => keypress_data,
        method "readlineKeypressNewListener" (1) => keypress_new_listener,
        method "readlineInputError" (1) => input_error,
        method "readlineInputKeypress" (2) => input_keypress,
        method "readlineInputTermEnd" (0) => input_term_end,
        method "readlineOutputResize" (0) => output_resize,
        method "readlineDetach" (0) => detach,
        method "readlineInputData" (1) => input_data,
        method "readlineInputEnd" (0) => input_end,
        method "readlineAborted" (0) => aborted,
        method "readlineUnlistenAbort" (0) => unlisten_abort,
        method "readlineInterfaceConstructor" (4) => interface_constructor,
        method "readlineLegacyConstructor" (4) => legacy_constructor,
        method "readlineCompleterAdapter" (2) => completer_adapter,
        method "readlinePromisesConstructor" (4) => promises_constructor,
        method "readlineColumns" (0) => columns,
        method "readlineSetPrompt" (1) => set_prompt,
        method "readlineGetPrompt" (0) => get_prompt,
        method "readlinePrompt" (1) => prompt,
        method "readlineClose" (0) => close,
        method "readlinePause" (0) => pause,
        method "readlineResume" (0) => resume,
        method "readlineWrite" (2) => write,
        method "readlineClearCurrentLine" (0) => clear_current_line,
        method "readlineGetCursorPos" (0) => get_cursor_pos,
        method "readlineAsyncIterator" (0) => async_iterator,
        method "readlineDispose" (0) => dispose,
        method "readlineIteratorLine" (1) => iterator_line,
        method "readlineIteratorError" (1) => iterator_error,
        method "readlineIteratorClose" (0) => iterator_close,
        method "readlineIteratorNext" (0) => iterator_next,
        method "readlineIteratorReturn" (0) => iterator_return,
        method "readlineIteratorThrow" (1) => iterator_throw,
        method "readlineIteratorSelf" (0) => iterator_self,
        method "readlineQuestion" (3) => question,
        method "readlineQuestionPromise" (1) => question_promise,
        method "readlineQuestionAbort" (0) => question_abort,
        method "readlineQuestionAnswered" (1) => question_answered,
        method "readlineQuestionResolve" (1) => question_resolve,
        method "readlineQuestionReject" (1) => question_reject,
        method "readlineQuestionAbortReject" (0) => question_abort_reject,
        method "readlineAliasGet" (0) => alias_get,
        method "readlineFieldGet" (0) => field_get,
        method "readlineFieldSet" (1) => field_set,
        method "readlineCreateInterface" (4) => create_interface,
        method "readlineClearLine" (3) => clear_line,
        method "readlineClearScreenDown" (2) => clear_screen_down,
        method "readlineCursorTo" (4) => cursor_to,
        method "readlineEmitKeypressEvents" (1) => emit_keypress_events,
        method "readlineMoveCursorCommand" (4) => move_cursor,
        method "readlineReadline" (1) => readline_constructor,
        method "readlineReadlineCursorTo" (1) => readline_cursor_to,
        method "readlineReadlineMoveCursor" (2) => readline_move_cursor,
        method "readlineReadlineClearLine" (1) => readline_clear_line,
        method "readlineReadlineClearScreenDown" (0) => readline_clear_screen_down,
        method "readlineReadlineCommit" (0) => readline_commit,
        method "readlineReadlineRollback" (0) => readline_rollback,
    }
    family crate::modules::tty_shared_vm {
        method "ttyReadStream" (2) => read_stream,
        method "ttyWriteStream" (1) => write_stream,
        method "ttySetRawMode" (1) => set_raw_mode,
        method "ttyRead" (1) => read,
        method "ttyReadRetry" (0) => read_retry,
        method "ttyWrite" (3) => write,
        method "ttyGetColorDepth" (0) => get_color_depth,
        method "ttyHasColors" (2) => has_colors,
        method "ttyRefreshSize" (0) => refresh_size,
        method "ttyGetWindowSize" (0) => get_window_size,
        method "ttyCursorHelper" (3) => cursor_helper,
    }
    family crate::modules::fs_shared_vm {
        method "fsStreamComplete" (0) => streams::complete_operation,
        method "fsStreamFlushed" (1) => streams::flushed,
        method "fsStreamClosed" (1) => streams::closed,
        method "fsStreamIoDone" (1) => streams::io_done,
        method "fsStreamsDestroy" (2) => streams::destroy,
        method "fsStreamsReadConstruct" (1) => streams::read_construct,
        method "fsStreamsWriteConstruct" (1) => streams::write_construct,
        method "fsStreamOpened" (2) => streams::opened,
        method "fsStreamCustomOpened" (0) => streams::custom_opened,
        method "fsStreamCustomFailed" (1) => streams::custom_failed,
        method "fsStreamDeprecatedOpen" (0) => streams::deprecated_open,
        method "fsStreamsRead" (2) => streams::read_stream,
        method "fsStreamsReadRead" (1) => streams::read,
        method "fsStreamsReadChunk" (3) => streams::read_chunk,
        method "fsStreamsReadClose" (1) => streams::read_close,
        method "fsStreamPending" (0) => streams::pending,
        method "fsStreamsReadAutoClose" (0) => streams::read_auto_close,
        method "fsStreamsReadSetAutoClose" (1) => streams::set_read_auto_close,
        method "fsStreamsWriteAutoClose" (0) => streams::write_auto_close,
        method "fsStreamsWriteSetAutoClose" (1) => streams::set_write_auto_close,
        method "fsStreamsWrite" (2) => streams::write_stream,
        method "fsStreamsWriteWritten" (3) => streams::written,
        method "fsStreamsWriteDone" (1) => streams::write_done,
        method "fsStreamsWriteWrite" (3) => streams::write,
        method "fsStreamsWriteWritev" (2) => streams::writev,
        method "fsStreamsWriteClose" (1) => streams::write_close,
    }
    family crate::modules::napi {
        method "processDlopen" (0) => dlopen,
        method "napiCallback" (0) => invoke,
        method "napiDrain" (0) => drain,
        method "napiPromiseExecutor" (2) => promise_executor,
    }
    family crate::modules::worker_shared_vm {
        method "messagingGlobalsInitialize" (0) => initialize_globals,
        method "messagingDrain" (0) => drain,
        method "workerCaptureError" (0) => capture_error,
        method "messagingPortConstructor" (0) => port_constructor,
        method "messagingPortPostMessage" (1) => port_post_message,
        method "messagingPortStart" (0) => port_start,
        method "messagingPortClose" (0) => port_close,
        method "messagingPortRef" (0) => port_ref,
        method "messagingPortUnref" (0) => port_unref,
        method "messagingPortHasRef" (0) => port_has_ref,
        method "messagingPortListenerHook" (2) => port_listener_hook,
        method "messagingHandlerGet" (0) => handler_get,
        method "messagingHandlerSet" (1) => handler_set,
        method "messagingChannelConstructor" (0) => channel_constructor,
        method "messagingMessageEventConstructor" (1) => message_event_constructor,
        method "messagingMessageEventField" (0) => message_event_field,
        method "messagingReceiveMessageOnPort" (1) => receive_message_on_port,
        method "messagingBroadcastConstructor" (1) => broadcast_constructor,
        method "messagingBroadcastName" (0) => broadcast_name,
        method "messagingBroadcastInspect" (2) => broadcast_inspect,
        method "messagingBroadcastClose" (0) => broadcast_close,
        method "messagingBroadcastPostMessage" (1) => broadcast_post_message,
        method "messagingBroadcastRef" (0) => broadcast_ref,
        method "messagingBroadcastUnref" (0) => broadcast_unref,
        method "workerConstructor" (1) => worker_constructor,
        method "workerPostMessage" (1) => worker_post_message,
        method "workerThreadTerminate" (1) => worker_terminate,
        method "workerThreadRef" (0) => worker_ref,
        method "workerThreadUnref" (0) => worker_unref,
        method "workerGetter" (0) => worker_getter,
        method "workerNotRunning" (0) => worker_not_running,
        method "workerResourceHasRef" (0) => worker_resource_has_ref,
        method "workerForward" (1) => worker_forward,
        method "workerResolveExit" (1) => worker_resolve_exit,
        method "workerTerminateCallback" (1) => worker_terminate_callback,
        method "workerEnvironmentSet" (2) => set_environment_data,
        method "workerEnvironmentGet" (1) => get_environment_data,
        method "workerMoveMessagePortToContext" (0) => move_message_port_to_context,
        method "workerPostMessageToThread" (0) => post_message_to_thread,
    }
    family crate::modules::event_target_shared_vm {
        method "nodeEventTargetConstructor" (0) => node_event_target_constructor,
        method "nodeEventTargetMethod" (0) => node_event_target_method,
    }
    family crate::modules::net_shared_vm {
        method "netSocketEndStream" (4) => end_stream,
        method "netSocketAccountWrite" (4, beside) => account_write_operation,
        method "netSocketWrite" (3, beside) => write_operation,
        method "netSocketEnd" (1) => end_operation,
        method "netSocketCloseCompleted" (2) => close_completed,
        method "netSocketDestroy" (3) => destroy_operation,
        method "netSocketSetEncoding" (2) => set_encoding_operation,
    }
    family crate::modules::net_server_listen {
        method "netServerListening" (0) => listening,
        method "netServerLookupCompleted" (2) => lookup_completed,
        method "netServerClosePending" (1) => close_pending,
        method "netServerCloseCallback" (0) => close_callback,
        method "netServerListen" (0) => listen,
        method "netServerClose" (1) => close,
    }
    family crate::modules::net_shared_vm {
        method "netServerAddress" (0) => server_address_operation,
    }
    family crate::modules::net_internal_shared_vm {
        method "netReceiverCall" (0) => receiver_call,
    }
    family crate::modules::net_class_shared_vm {
        method "netSocketConstruct" (1) => socket_construct,
        method "netSocketPending" (0) => socket_pending,
        method "netSocketResetTimeout" (0) => socket_reset_timeout,
        method "netSocketTimeoutFire" (0) => socket_timeout_fire,
        method "netSocketEmit" (1) => socket_emit,
        method "netSocketSetEncodingMethod" (1) => socket_set_encoding,
        method "netSocketReadyState" (0) => socket_ready_state,
        method "netSocketBufferSize" (0) => socket_buffer_size,
        method "netSocketWritableLength" (0) => socket_writable_length,
        method "netSocketUnrefTimer" (0) => socket_unref_timer,
        method "netSocketAddress" (0) => socket_address,
        method "netSocketSetTimeout" (2) => socket_set_timeout,
        method "netSocketWriteChunk" (3) => socket_write_chunk,
        method "netSocketWriteChunks" (2) => socket_write_chunks,
        method "netSocketWritevPart" (1) => socket_writev_part,
        method "netSocketFinal" (1) => socket_final,
        method "netSocketDestroyHandle" (2) => socket_destroy_handle,
        method "netSocketWriteMethod" (3) => socket_write,
        method "netSocketEndMethod" (3) => socket_end,
        method "netSocketReportError" (0) => socket_report_error,
        method "netSocketConnectMethod" (0) => socket_connect,
        method "netSocketRef" (0) => socket_ref,
        method "netSocketUnref" (0) => socket_unref,
        method "netSocketSetTypeOfService" (1) => socket_set_type_of_service,
        method "netSocketGetTypeOfService" (0) => socket_get_type_of_service,
        method "netSocketResetAndDestroy" (0) => socket_reset_and_destroy,
        method "netSocketReset" (0) => socket_reset,
        method "netServerConstruct" (2) => server_construct,
        method "netServerAbortClose" (0) => server_abort_close,
        method "netServerAbortDetach" (0) => server_abort_detach,
        method "netServerListenMethod" (0) => server_listen,
        method "netServerGetConnectionsMethod" (1) => server_get_connections,
        method "netServerAddressMethod" (0) => server_address,
        method "netServerEmit" (1) => server_emit,
        method "netServerCloseMethod" (1) => server_close,
        method "netServerEmitCloseIfDrained" (0) => server_emit_close_if_drained,
        method "netServerAnnounceClose" (0) => server_announce_close,
        method "netServerRejection" (3) => server_rejection,
        method "netServerAsyncDispose" (0) => server_async_dispose,
        method "netServerRef" (0) => server_ref,
        method "netServerUnref" (0) => server_unref,
        method "netConnectFactory" (0) => connect_factory,
        method "netCreateServer" (2) => create_server,
        method "netNormalizeArgs" (1) => normalize_args_export,
    }
    family crate::modules::net_block_list {
        method "netSocketAddressConstruct" (0) => socket_address_construct,
        method "netSocketAddressAddress" (0) => socket_address_address,
        method "netSocketAddressPort" (0) => socket_address_port,
        method "netSocketAddressFamily" (0) => socket_address_family,
        method "netSocketAddressFlowlabel" (0) => socket_address_flowlabel,
        method "netSocketAddressToJson" (0) => socket_address_to_json,
        method "netSocketAddressInspect" (2) => socket_address_inspect,
        method "netIsSocketAddress" (1) => is_socket_address,
        method "netSocketAddressParse" (1) => socket_address_parse,
        method "netBlockListConstruct" (0) => block_list_construct,
        method "netBlockListAddAddress" (1) => add_address,
        method "netBlockListAddRange" (2) => add_range,
        method "netBlockListAddSubnet" (2) => add_subnet,
        method "netBlockListCheck" (1) => check,
        method "netBlockListRules" (0) => rules_getter,
        method "netBlockListInspect" (2) => block_list_inspect,
        method "netIsBlockList" (1) => is_block_list,
        method "netBlockListToJson" (0) => to_json,
        method "netBlockListFromJson" (1) => from_json,
    }
    family commonjs {
        method "_resolveFilename" (4) => resolve_from_parent,
    }
    family crate::modules::http_shared_vm {
        method "httpModule" (2) => module_member,
        method "httpOutgoing" (2) => outgoing::member,
        method "httpIncoming" (1) => incoming::member,
        method "httpServer" (2) => server::member,
        method "httpClient" (3) => client::member,
        method "httpAgent" (2) => agent::member,
    }
    family crate::modules::tls_shared_vm {
        method "tlsSurface" (2) => surface::member,
    }
    family crate::modules::https_shared_vm {
        method "httpsMembers" (2) => member,
    }
    family crate::modules::http2_shared_vm {
        method "http2Module" (2) => module_member,
        method "http2Session" (2) => session_member,
        method "http2Stream" (2) => stream_member,
        method "http2Server" (2) => server_member,
        method "http2Compat" (2) => compat_member,
    }
    family crate::modules::webstreams_shared_vm {
        method "webReadable" (0) => readable::member,
        method "webByteStream" (0) => byte::member,
        method "webWritable" (0) => writable::member,
        method "webTransform" (0) => transform::member,
        method "webPipe" (0) => pipe::member,
        method "webStrategy" (0) => strategies::member,
        method "webCodecs" (0) => codecs::member,
        method "webAdapters" (0) => adapters::member,
    }
    family crate::modules::blob_shared_vm {
        method "blobMembers" (0) => member,
    }
    family crate::modules::fetch_shared_vm {
        method "fetchHeaders" (0) => headers::member,
        method "fetchFormData" (0) => form_data::member,
        method "fetchBody" (0) => body::member,
        method "fetchRequest" (0) => request::member,
        method "fetchResponse" (0) => response::member,
        method "fetchNetwork" (0) => fetch::member,
    }
    family crate::modules::message_event_shared_vm {
        method "messageEvent" (0) => member,
    }
    family crate::modules::web_stream_consumers_shared_vm {
        method "streamConsumers" (0) => member,
    }
    family crate::modules::websocket_shared_vm {
        method "webSocket" (0) => member,
        method "webSocketInitialize" (0) => initialize_global,
    }
    family crate::modules::assert_shared_vm {
        method "assertCall" (0) => call,
        method "assertAssertionError" (1) => error_constructor,
        method "assertAssert" (1) => assert_constructor,
        method "assertErrorToString" (0) => error_to_string,
        method "assertSettled" (1) => settled,
        method "assertRejected" (1) => rejected,
    }
    family crate::modules::util_shared_vm {
        method "utilExternalValue" (0) => external_value,
    }
    family crate::modules::crypto_node {
        #[cfg(quench_openssl_provider)]
        method "cryptoStructuredClone" (1) => clone::structured_clone,
    }
    family crate::modules::tls_shared_vm {
        method "tlsReusableHandle" (1) => handle::reusable_handle,
        method "tlsStartForWrite" (1) => socket::start_for_write_operation,
    }
    family crate::modules::crypto_secret_job_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfJobNew" (6) => create_hkdf,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2JobNew" (6) => create_pbkdf2,
        #[cfg(quench_openssl_provider)]
        method "cryptoArgon2JobNew" (10) => create_argon2,
        #[cfg(quench_openssl_provider)]
        method "cryptoHashJobNew" (3) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoAesJobNew" (8) => create_aes,
        #[cfg(quench_openssl_provider)]
        method "cryptoChaChaJobNew" (6) => create_chacha,
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaCipherJobNew" (7) => create_rsa_cipher,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhBitsJobNew" (11) => create_dh_bits,
        #[cfg(quench_openssl_provider)]
        method "cryptoKmacJobNew" (8) => create_kmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoKemEncapsulateJobNew" (6) => create_kem_encapsulate,
        #[cfg(quench_openssl_provider)]
        method "cryptoKemDecapsulateJobNew" (7) => create_kem_decapsulate,
    }
    family crate::modules::crypto_hash_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashNew" (0) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoHashBinding" (0) => binding,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHmacNew" (0) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHmacInit" (0) => init_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashUpdate" (0) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashDigest" (0) => digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeOneShotDigest" (0) => one_shot,
    }
    family crate::modules::crypto_signature_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureNew" (0) => new,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureInit" (1) => init,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureUpdate" (2) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignFinal" (8) => sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeVerifyFinal" (9) => verify,
    }
    family crate::modules::crypto_rsa_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaNative" (10) => operation,
    }
    family crate::modules::crypto_secret_job_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomJobNew" (4) => create_random,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignJobNew" (14) => create_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoHmacJobNew" (6) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaKeyPairJobNew" (0) => create_rsa_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcKeyPairJobNew" (0) => create_ec_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoDsaKeyPairJobNew" (0) => create_dsa_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhKeyPairJobNew" (0) => create_dh_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoNamedKeyPairJobNew" (0) => create_named_pair,
        method "cryptoSecretJobNew" (5) => create,
        method "cryptoSecretJobRun" (0) => run,
        method "cryptoSecretJobExecutor" (2) => executor,
        method "cryptoSecretJobPoll" (0) => poll,
        method "cryptoSecretJobComplete" (0) => complete,
    }
    family crate::modules::crypto_provider_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoProviderFacts" (1) => operation,
    }
    family crate::modules::dom_exception_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "webDomExceptionInitialize" (0) => initialize,
    }
    family crate::modules::crypto_key_shared_vm {
        method "cryptoKeySlots" (0) => operation,
    }
    family crate::modules::eval_globals_shared_vm {
        method "nodeEvalBuiltinGet" (0) => load,
        method "nodeEvalBuiltinCachedGet" (0) => cached,
        method "nodeEvalBuiltinSet" (1) => replace,
    }
    family crate::modules::fs_shared_vm {
        method "fsCall" (0) => api::call,
        method "fsHandleCall" (0) => file_handle::call,
        method "fsSettle" (2) => api::settle,
        method "fsTemporaryRemove" (0) => ops::remove_temporary,
        method "fsPromisesGlob" (2) => glob::promise_glob,
        method "fsAbortGuard" (0) => api::abort_guard,
        method "fsPromisesGet" (0) => promises_get,
        method "fsStreamClassGet" (0) => stream_class_get,
        method "fsStreamClassSet" (1) => stream_class_set,
        method "fsCreateStream" (2) => create_stream,
        method "fsToUnixTimestamp" (1) => to_unix_timestamp,
        method "fsStatsBase" (10) => stats::construct_base,
        method "fsStatsConstruct" (14) => stats::construct,
        method "fsStatsDeprecated" (14) => stats::construct_deprecated,
        method "fsBigIntStatsConstruct" (14) => stats::construct_bigint,
        method "fsStatFsConstruct" (7) => stats::construct_statfs,
        method "fsStatsIsType" (0) => stats::is_type,
        method "fsStatsCheckMode" (1) => stats::check_mode,
        method "fsStatsTimeGet" (0) => stats::time_get,
        method "fsStatsTimeSet" (1) => stats::time_set,
        method "fsDirentConstruct" (3) => dir::construct_dirent,
        method "fsDirentIs" (0) => dir::dirent_is,
        method "fsDirConstruct" (3) => dir::construct_dir,
        method "fsDirPath" (0) => dir::path,
        method "fsDirRead" (1) => dir::read,
        method "fsDirDeliverRead" (0) => dir::deliver_read,
        method "fsDirReadSync" (0) => dir::read_sync,
        method "fsDirClose" (1) => dir::close,
        method "fsDirCloseSync" (0) => dir::close_sync,
        method "fsDirEntries" (0) => dir::iterate,
        method "fsDirDispose" (0) => dir::dispose,
        method "fsDirAsyncDispose" (0) => dir::async_dispose,
        method "fsDirIteratorNext" (0) => dir::iterator_next,
        method "fsDirIteratorReturn" (1) => dir::iterator_return,
        method "fsDirIteratorSelf" (0) => dir::iterator_self,
        method "fsFileHandleConstruct" (1) => file_handle::construct,
        method "fsHandleFd" (0) => file_handle::fd,
        method "fsHandleAsyncId" (0) => file_handle::async_id,
        method "fsHandleClose" (0) => file_handle::close,
        method "fsHandleDispose" (0) => file_handle::dispose,
        method "fsHandleClosed" (2) => file_handle::closed,
        method "fsHandleReadLines" (0) => file_handle::read_lines,
        method "fsHandleCreateReadStream" (0) => file_handle::create_read_stream,
        method "fsHandleCreateWriteStream" (0) => file_handle::create_write_stream,
        method "fsHandleStreamClose" (2) => file_handle::stream_close,
        method "fsHandleStreamClosed" (1) => file_handle::stream_closed,
    }
    family crate::modules::fs_watch_shared_vm {
        method "fsWatchReceiverCall" (0) => facade::receiver_call,
        method "fsWatchBoundCall" (0) => facade::bound_call,
        method "fsWatchBind" (0) => facade::bind,
        method "fsWatchMakeIterator" (0) => facade::make_iterator,
        method "fsWatcherConstruct" (0) => facade::construct_watcher,
        method "fsEventConstruct" (0) => facade::construct_event,
        method "fsStatWatcherConstruct" (0) => facade::construct_stat_watcher,
        method "fsRecursiveWatcherConstruct" (0) => facade::construct_recursive_watcher,
        method "fsRecursiveMethod" (0) => facade::recursive_method,
        method "fsWatchNoop" (0) => facade::noop,
        method "fsWatchIgnore" (1) => ignore,
        method "fsWatchIgnorePattern" (1) => ignore_pattern,
        method "fsWatchIgnoreRegExp" (1) => ignore_regexp,
        method "fsWatch" (3) => watch,
    }
    family crate::modules::fs_stat_watch_shared_vm {
        method "fsStatWatch" (3) => watch,
        method "fsStatUnwatch" (2) => unwatch,
        method "fsStatWatchStop" (1) => stop,
        method "fsStatWatchRef" (2) => reference,
        method "fsStatWatchStopNT" (1) => stop_event,
        method "fsStatWatchDispatch" (0) => dispatch,
    }
    family crate::modules::fs_watch_shared_vm {
        method "fsWatchClose" (1) => close,
        method "fsWatchRef" (2) => reference,
        method "fsWatchHandleClose" (1) => handle_close,
        method "fsWatchHandleRef" (2) => handle_ref,
        method "fsWatchHandleHasRef" (1) => handle_has_ref,
        method "fsWatchHandleInitialized" (1) => handle_initialized,
        method "fsWatchAbort" (0) => abort,
        method "fsWatchDetachAbort" (0) => detach_abort,
        method "fsWatchCloseNT" (1) => close_event,
        method "fsWatchDispatch" (0) => dispatch,
        method "fsRecursiveStart" (3) => recursive::start,
        method "fsRecursiveClose" (2) => recursive::close,
        method "fsRecursiveRef" (2) => recursive::reference,
        method "fsRecursiveNotify" (6) => recursive::notify,
        method "fsRecursiveIterate" (2) => recursive::iterator::iterate,
        method "fsRecursiveNext" (2) => recursive::iterator::next,
        method "fsRecursiveReturn" (2) => recursive::iterator::finish,
        method "fsRecursiveIteratorExecutor" (2) => recursive::iterator::executor,
        method "fsRecursiveIteratorChange" (2) => recursive::iterator::change,
        method "fsRecursiveIteratorAbort" (0) => recursive::iterator::abort,
        method "fsRecursivePromiseWatch" (2) => recursive::promise_watch,
        method "fsPromiseWatchNext" (1) => promise::next,
        method "fsPromiseWatchReturn" (1) => promise::finish,
        method "fsPromiseWatchExecutor" (2) => promise::executor,
        method "fsPromiseWatchEvent" (3) => promise::event,
        method "fsPromiseWatchCancel" (0) => promise::cancel,
    }
    family crate::modules::url_shared_vm {
        method "toPathIfFileURL" (1) => to_path_if_file_url,
    }
    family crate::modules::cli_options_shared_vm {
        method "cliOptionsInfo" (0) => info,
        method "cliOptionsFlags" (0) => flags,
        method "cliOptionsValues" (0) => values,
        method "cliEmbedderOptions" (0) => embedder_options,
        method "cliParseNodeOptions" (0) => parse_environment,
    }
    family crate::modules::fs_directory_shared_vm {
        method "fsBindingWriteFileUtf8" (4) => write_file_utf8,
        method "fsBindingInternalModuleStat" (0) => internal_module_stat,
        method "fsBindingReaddir" (0) => readdir,
        method "fsBindingReaddirRecursive" (0) => readdir_recursive,
    }
    family crate::modules::tls_shared_vm {
        method "tlsServerConnection" (1) => server::connection,
        method "tlsServerSocketError" (1) => server::socket_error,
        method "tlsSocketTransportError" (1) => socket::transport_error,
        method "tlsSocketInitRead" (2) => socket::init_read,
    }
    family crate::modules::net_shared_vm {
        method "netDeliverData" (4) => deliver_data,
        method "netDeliverEof" (2) => deliver_eof,
    }
    family crate::modules::tls_shared_vm {
        method "tlsSocketSecure" (0) => socket::secure,
        method "tlsSocketUpgrade" (3) => socket::upgrade,
        method "tlsHandleVerifyError" (0) => handle::verify_error,
        method "tlsMatchName" (1) => identity::match_name,
        method "tlsCollectAltName" (1) => identity::collect_alt_name,
    }
    family crate::modules::webidl_shared_vm {
        method "byteStringEnd" (1, beside) => byte_string_end,
        method "headerFields" (2, beside) => header_fields,
    }
    family crate::modules::encoding_binding_shared_vm {
        method "encodingUtf8" (0, beside) => encode,
        method "encodingInto" (0) => encode_into,
        method "encodingDecodeUtf8" (0) => decode,
    }
    family crate::modules::util_shared_vm {
        method "utilPromiseDetails" (0) => promise_details,
    }
    family crate::modules::util_lazy_shared_vm {
        method "utilDefineLazyProperties" (0) => define_lazy_properties,
        method "utilLazyPropertyInitialize" (0) => initialize_lazy_property,
    }
    family crate::modules::util_shared_vm {
        method "utilMarkPromiseHandled" (0) => mark_promise_handled,
        method "utilOwnNonIndexProperties" (0) => own_non_index_properties,
    }
    family crate::modules::crypto_engine_shared_vm {
        method "cryptoSetEngineBinding" (0) => set_engine_binding,
    }
    family crate::modules::tls_shared_vm {
        method "tlsBundledRoots" (0) => bundled::bundled,
        method "tlsContextConfigure" (0) => configuration::method,
        method "tlsContextInit" (0) => contexts::initialize,
        method "tlsContextSetOptions" (0) => contexts::set_options,
        method "tlsContextGetMinProto" (0) => contexts::minimum,
        method "tlsContextGetMaxProto" (0) => contexts::maximum,
    }
    family crate::modules::crypto_node {
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicDecrypt" (2) => sign::public_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicEncrypt" (2) => sign::public_encrypt,
    }
    family crate::modules::crypto_hash_source_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHash" (2) => hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicOneShot" (3) => one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmac" (3) => hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicCreateHash" (2) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicCreateHmac" (3) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashCopy" (1) => copy,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashUpdate" (2) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashDigest" (1) => hash_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmacDigest" (1) => hmac_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashTransform" (3) => transform,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashFlush" (1) => hash_flush,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmacFlush" (1) => hmac_flush,
    }
    family crate::modules::crypto_lazy_transform {
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyTransform" (1) => construct,
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyStateGet" (0) => get,
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyStateSet" (1) => set,
    }
    family crate::modules::crypto_node {
        #[cfg(quench_openssl_provider)]
        method "get crypto" (0) => webcrypto_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoCheckPrime" (1) => random::check_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoCheckPrimeSync" (1) => random::check_prime_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateCipheriv" (4) => cipher::create_cipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDecipheriv" (4) => cipher::create_decipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDiffieHellman" (4) => dh::create_diffie_hellman,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDiffieHellmanGroup" (1) => dh::create_diffie_hellman_group,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateEcdh" (1) => dh::create_ecdh,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreatePrivateKey" (1) => keys::create_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreatePublicKey" (1) => keys::create_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateSecretKey" (2) => keys::create_secret_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoIsKeyObject" (1) => keys::is_key_object,
        #[cfg(quench_openssl_provider)]
        method "cryptoIsCryptoKey" (1) => web::is_crypto_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateSign" (2) => sign::create_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateVerify" (2) => sign::create_verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanStateless" (1) => dh::stateless,
        #[cfg(quench_openssl_provider)]
        method "cryptoGeneratePrime" (3) => random::generate_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoGeneratePrimeSync" (1) => random::generate_prime_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCiphers" (0) => cipher::get_ciphers,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCipherInfo" (2) => cipher::get_cipher_info,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCurves" (0) => dh::get_curves,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetHashes" (0) => hash::get_hashes,
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfAsync" (6) => kdf::hkdf,
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfSync" (5) => kdf::hkdf_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2Async" (6) => kdf::pbkdf2,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2Sync" (5) => kdf::pbkdf2_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeyPair" (3) => keys::generate_key_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeyPairSync" (2) => keys::generate_key_pair_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKey" (3) => keys::generate_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeySync" (2) => keys::generate_key_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoPrivateDecrypt" (2) => sign::private_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoPrivateEncrypt" (2) => sign::private_encrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomBytesApi" (2) => random::random_bytes,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomFill" (4) => random::random_fill,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomFillSync" (1) => random::random_fill_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomInt" (3) => random::random_int,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomUuid" (1) => random::random_uuid,
        #[cfg(quench_openssl_provider)]
        method "cryptoScryptAsync" (4) => kdf::scrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoScryptSync" (3) => kdf::scrypt_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignOneShot" (4) => sign::sign_one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoSetEngineApi" (2) => set_engine,
        #[cfg(quench_openssl_provider)]
        method "cryptoTimingSafeEqual" (0) => random::timing_safe_equal,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetFips" (0) => get_fips,
        #[cfg(quench_openssl_provider)]
        method "cryptoSetFips" (1) => set_fips,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyOneShot" (5) => sign::verify_one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoSecureHeapUsed" (0) => secure_heap_used,
        #[cfg(quench_openssl_provider)]
        method "cryptoAliasGet" (0) => alias_get,
        #[cfg(quench_openssl_provider)]
        method "cryptoAliasSet" (1) => alias_set,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebcryptoGetter" (0) => webcrypto_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleGetter" (0) => subtle_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetRandomValuesGetter" (0) => get_random_values_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetRandomValuesUnbound" (1) => random::get_random_values_unbound,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebClassGlobals" (0) => web_class_globals,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipheriv" (4) => cipher::cipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoDecipheriv" (4) => cipher::decipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherTransform" (3) => cipher::transform,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherFlush" (1) => cipher::flush,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherUpdate" (3) => cipher::update,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherFinal" (1) => cipher::final_,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAutoPadding" (1) => cipher::set_auto_padding,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherGetAuthTag" (0) => cipher::get_auth_tag,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAuthTag" (2) => cipher::set_auth_tag,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAad" (2) => cipher::set_aad,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignConstructor" (2) => sign::sign_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyConstructor" (2) => sign::verify_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignWrite" (3) => sign::write,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignUpdate" (2) => sign::update,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignSign" (2) => sign::sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyVerify" (3) => sign::verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectConstructor" (2) => keys::constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectType" (0) => keys::get_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectEquals" (1) => keys::equals,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectFrom" (1) => keys::from,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectSymmetricKeySize" (0) => keys::symmetric_key_size,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectExportSecret" (1) => keys::export_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectExportAsymmetric" (1) => keys::export_asymmetric,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectToCryptoKey" (3) => keys::to_crypto_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectAsymmetricKeyType" (0) => keys::asymmetric_key_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectAsymmetricKeyDetails" (0) => keys::asymmetric_key_details,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhConstructor" (1) => dh::ecdh_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhComputeSecret" (3) => dh::ecdh_compute_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhSetPrivateKey" (2) => dh::ecdh_set_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhSetPublicKey" (2) => dh::ecdh_set_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGetPrivateKey" (1) => dh::ecdh_get_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGenerateKeys" (2) => dh::ecdh_generate_keys,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGetPublicKey" (2) => dh::ecdh_get_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhConvertKey" (5) => dh::ecdh_convert_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanConstructor" (4) => dh::diffie_hellman_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanGroupConstructor" (1) => dh::diffie_hellman_group_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGenerateKeys" (1) => dh::dh_generate_keys,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhComputeSecret" (3) => dh::dh_compute_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPrime" (1) => dh::dh_get_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetGenerator" (1) => dh::dh_get_generator,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPublicKey" (1) => dh::dh_get_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPrivateKey" (1) => dh::dh_get_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhSetPublicKey" (2) => dh::dh_set_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhSetPrivateKey" (2) => dh::dh_set_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Constructor" (1) => x509::constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Field" (0) => x509::field,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509ToString" (0) => x509::to_string,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckHostApi" (2) => x509::check_host,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckEmail" (2) => x509::check_email,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckIp" (2) => x509::check_ip,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckIssued" (1) => x509::check_issued,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckPrivateKey" (1) => x509::check_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Verify" (1) => x509::verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509ToLegacyObject" (0) => x509::to_legacy_object,
        #[cfg(quench_openssl_provider)]
        method "cryptoCertificate" (0) => x509::certificate_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacVerify" (2) => x509::verify_spkac,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacExportPublicKey" (2) => x509::spkac_public_key_pem,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacExportChallenge" (2) => x509::spkac_challenge,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebIllegalConstructor" (0) => web::illegal_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebSubtle" (0) => web::subtle,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebGetRandomValues" (1) => web::get_random_values,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebRandomUuid" (0) => web::random_uuid,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyType" (0) => web::key_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyExtractable" (0) => web::key_extractable,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyAlgorithm" (0) => web::key_algorithm,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyUsages" (0) => web::key_usages,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyInspect" (2) => web::key_inspect,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleEncrypt" (3) => web::subtle_encrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDecrypt" (3) => web::subtle_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleSign" (3) => web::subtle_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleVerify" (4) => web::subtle_verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDigest" (2) => web::subtle_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleGenerateKey" (3) => web::subtle_generate_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDeriveKey" (5) => web::subtle_derive_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDeriveBits" (2) => web::subtle_derive_bits,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleImportKey" (5) => web::subtle_import_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleExportKey" (2) => web::subtle_export_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleWrapKey" (4) => web::subtle_wrap_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleUnwrapKey" (7) => web::subtle_unwrap_key,
    }
    family crate::modules::async_hooks_public {
        method "asyncPublicResource" (1) => resource,
        method "asyncPublicResourceRun" (2) => resource_run,
        method "asyncPublicResourceDestroy" (0) => resource_destroy,
        method "asyncPublicResourceId" (0) => resource_id,
        method "asyncPublicResourceTrigger" (0) => resource_trigger,
        method "asyncPublicResourceBind" (2) => resource_bind,
        method "asyncPublicResourceStaticBind" (3) => resource_static_bind,
        method "asyncPublicResourceFinalize" (1) => resource_finalize,
    }
    family crate::modules::async_local_storage_public {
        method "asyncPublicStorage" (0) => storage,
        method "asyncPublicStorageName" (0) => storage_name,
        method "asyncPublicStorageGet" (0) => storage_get,
        method "asyncPublicStorageRun" (2) => storage_run,
        method "asyncPublicStorageExit" (1) => storage_exit,
        method "asyncPublicStorageScope" (1) => storage_scope,
        method "asyncPublicStorageBind" (1) => storage_bind,
        method "asyncPublicStorageSnapshot" (0) => storage_snapshot,
        method "asyncPublicScope" (2) => scope,
        method "asyncPublicScopeDispose" (0) => scope_dispose,
        method "asyncPublicScopeSymbolDispose" (0) => scope_symbol_dispose,
    }
    family crate::modules::async_hooks_public {
        method "asyncBoundDynamic" (0) => bound_dynamic,
        method "asyncBoundFixed" (0) => bound_fixed,
    }
    family crate::modules::async_local_storage_public {
        method "asyncSnapshotInvoke" (1) => snapshot_invoke,
    }
    family crate::modules::async_hooks_public {
        method "asyncPublicHook" (1) => hook,
        method "asyncPublicCreateHook" (1) => create_hook,
        method "asyncPublicHookEnable" (0) => hook_enable,
        method "asyncPublicHookDisable" (0) => hook_disable,
    }
    family crate::modules::async_hooks_shared_vm {
        method "asyncResourceInit" (2, beside) => initialize_resource,
        method "asyncResourceEnterScope" (1, beside) => enter_async_scope,
        method "asyncResourceExitScope" (0, beside) => exit_async_scope,
    }
    family crate::modules::async_local_storage_shared_vm {
        method "asyncLocalStorageEnterWith" (1) => enter_with,
        method "asyncLocalStorageGetStore" (0) => get_store,
        method "asyncLocalStorageDisable" (0) => disable_storage,
        method "asyncLocalStorageRun" (2) => run_storage,
    }
    family crate::modules::async_hooks_module_shared_vm {
        method "asyncLocalStorageConstructor" (0) => storage_constructor,
        method "asyncLocalStorageExit" (1) => storage_exit,
        method "asyncLocalStorageBind" (1) => storage_bind,
        method "asyncLocalStorageSnapshot" (0) => storage_snapshot,
        method "asyncLocalStorageSnapshotRun" (1) => snapshot_run,
        method "asyncResourceConstructor" (1) => resource_constructor,
        method "asyncResourceCollected" (1) => resource_collected,
        method "asyncResourceRunInAsyncScope" (1) => run_in_async_scope,
        method "asyncResourceDestroy" (0) => resource_destroy,
        method "asyncResourceAsyncId" (0) => resource_async_id,
        method "asyncResourceTriggerAsyncId" (0) => resource_trigger_async_id,
        method "asyncResourceBind" (1) => resource_bind,
        method "asyncResourceBound" (0) => resource_bound,
        method "asyncResourceStaticBind" (1) => resource_static_bind,
        method "asyncHookConstructor" (1) => hook_constructor,
        method "asyncCreateHook" (1) => create_hook,
        method "asyncHookEnableMethod" (0) => hook_enable,
        method "asyncHookDisableMethod" (0) => hook_disable,
    }
    family crate::modules::diagnostics_channel_shared_vm {
        method "diagnosticsChannel" (1) => channel,
        method "diagnosticsSubscribe" (2) => subscribe,
        method "diagnosticsUnsubscribe" (2) => unsubscribe,
        method "diagnosticsHasSubscribers" (1) => has_subscribers,
        method "diagnosticsInertConstructor" (0) => inert_constructor,
        method "diagnosticsChannelConstructor" (1) => channel_constructor,
        method "diagnosticsChannelHasInstance" (1) => channel_has_instance,
        method "diagnosticsChannelSubscribe" (1) => channel_subscribe,
        method "diagnosticsChannelUnsubscribe" (1) => channel_unsubscribe,
        method "diagnosticsChannelBindStore" (2) => channel_bind_store,
        method "diagnosticsChannelUnbindStore" (1) => channel_unbind_store,
        method "diagnosticsChannelHasSubscribers" (0) => channel_has_subscribers_getter,
        method "diagnosticsChannelPublish" (1) => channel_publish,
        method "diagnosticsChannelRunStores" (3) => channel_run_stores,
        method "diagnosticsRunStoresNext" (0) => run_stores_next,
        method "diagnosticsTracingChannel" (1) => tracing_channel,
        method "diagnosticsTracingConstructor" (1) => tracing_constructor,
        method "diagnosticsTracingHasSubscribers" (0) => tracing_has_subscribers,
        method "diagnosticsTracingSubscribe" (1) => tracing_subscribe,
        method "diagnosticsTracingUnsubscribe" (1) => tracing_unsubscribe,
        method "diagnosticsTraceSync" (1) => trace_sync,
        method "diagnosticsTraceSyncBody" (0) => trace_sync_body,
        method "diagnosticsTracePromise" (1) => trace_promise,
        method "diagnosticsTracePromiseBody" (0) => trace_promise_body,
        method "diagnosticsTraceResolve" (1) => trace_resolve,
        method "diagnosticsTraceReject" (1) => trace_reject,
        method "diagnosticsTraceCallback" (1) => trace_callback,
        method "diagnosticsTraceCallbackBody" (0) => trace_callback_body,
        method "diagnosticsTraceWrappedCallback" (2) => trace_wrapped_callback,
        method "diagnosticsTraceCallbackContinue" (0) => trace_callback_continue,
    }
    family crate::modules::performance_binding_shared_vm {
        method "performanceNativeNow" (0) => now,
        method "performanceUvMetricsInfo" (0) => uv_metrics_info,
        method "performanceLoopIdleTime" (0) => loop_idle_time,
        method "performanceGcTracking" (0) => gc_tracking,
        method "performanceNotify" (0) => notify,
        method "performanceBootstrapMark" (0) => bootstrap_mark,
    }
    family crate::modules::perf_hooks {
        method "perfConstructor" (0) => performance_constructor,
        method "perfClearMarks" (0) => clear_marks,
        method "perfClearMeasures" (0) => clear_measures,
        method "perfClearResourceTimings" (0) => clear_resource_timings,
        method "perfGetEntries" (0) => get_entries,
        method "perfGetEntriesByName" (1) => get_entries_by_name,
        method "perfGetEntriesByType" (1) => get_entries_by_type,
        method "perfMark" (1) => mark,
        method "perfMeasure" (1) => measure,
        method "perfNow" (0) => performance_now,
        method "perfSetResourceTimingBufferSize" (1) => set_resource_timing_buffer_size,
        method "perfTimeOrigin" (0) => time_origin,
        method "perfToJson" (0) => to_json,
        method "perfGetBufferFullHandler" (0) => get_buffer_full_handler,
        method "perfSetBufferFullHandler" (1) => set_buffer_full_handler,
        method "perfInspect" (2) => performance_inspect,
        method "perfEventLoopUtilization" (2) => event_loop_utilization,
        method "perfMarkResourceTiming" (7) => mark_resource_timing,
        method "perfTimerify" (1) => timerify,
        method "perfTimerified" (0) => timerified,
        method "perfTimedComplete" (0) => timed_complete,
        method "perfNodeTimingConstructor" (0) => node_timing_constructor,
        method "perfNodeTimingNow" (0) => node_timing_now,
        method "perfNodeTimingMilestone" (0) => node_timing_milestone,
        method "perfNodeTimingIdleTime" (0) => node_timing_idle_time,
        method "perfNodeTimingUvMetrics" (0) => node_timing_uv_metrics,
        method "perfNodeTimingToJson" (0) => node_timing_to_json,
        method "perfNodeTimingInspect" (2) => node_timing_inspect,
    }
    family crate::modules::perf_timeline {
        method "perfEntryConstructor" (0) => entry_constructor,
        method "perfEntryName" (0) => entry_name,
        method "perfEntryType" (0) => entry_type,
        method "perfEntryStartTime" (0) => entry_start_time,
        method "perfEntryDuration" (0) => entry_duration,
        method "perfEntryDetail" (0) => entry_detail,
        method "perfEntryToJson" (0) => entry_to_json,
        method "perfEntryInspect" (2) => entry_inspect,
        method "perfMarkConstructor" (1) => mark_constructor,
        method "perfResourceName" (0) => resource_name,
        method "perfResourceStartTime" (0) => resource_start_time,
        method "perfResourceDuration" (0) => resource_duration,
        method "perfResourceField" (0) => resource_field,
        method "perfResourceTiming" (0) => resource_timing,
        method "perfResourceTransferSize" (0) => resource_transfer_size,
        method "perfResourceToJson" (0) => resource_to_json,
        method "perfResourceBufferFull" (0) => resource_buffer_full,
        method "perfObserverConstructor" (1) => observer_constructor,
        method "perfObserverSupportedTypes" (0) => observer_supported_types,
        method "perfObserverObserve" (0) => observer_observe,
        method "perfObserverDisconnect" (0) => observer_disconnect,
        method "perfObserverTakeRecords" (0) => observer_take_records,
        method "perfObserverInspect" (2) => observer_inspect,
        method "perfObserversDispatch" (0) => dispatch_observers,
        method "perfListGetEntries" (0) => list_get_entries,
        method "perfListGetEntriesByType" (1) => list_get_entries_by_type,
        method "perfListGetEntriesByName" (1) => list_get_entries_by_name,
        method "perfListInspect" (2) => list_inspect,
    }
    family crate::modules::perf_histogram {
        method "perfHistogramConstructor" (0) => histogram_constructor,
        method "perfHistogramStatistic" (0) => statistic,
        method "perfHistogramPercentile" (1) => percentile,
        method "perfHistogramPercentileBigInt" (1) => percentile_big_int,
        method "perfHistogramPercentiles" (0) => percentiles,
        method "perfHistogramReset" (0) => reset,
        method "perfHistogramToJson" (0) => to_json,
        method "perfHistogramInspect" (2) => inspect,
        method "perfHistogramRecord" (1) => record,
        method "perfHistogramRecordDelta" (0) => record_delta,
        method "perfHistogramAdd" (1) => add,
        method "perfCreateHistogram" (0) => create_histogram,
        method "perfMonitorEventLoopDelay" (0) => monitor_event_loop_delay,
        method "perfEldEnable" (0) => eld_enable,
        method "perfEldDisable" (0) => eld_disable,
        method "perfEldTick" (0) => eld_tick,
    }
    family crate::modules::serdes_shared_vm {
        method "serdesSerializer" (0) => serializer,
        method "serdesDeserializer" (1) => deserializer,
        method "serdesPrune" (0) => prune_collected,
        method "serdesWriteHeader" (0) => write_header,
        method "serdesWriteValue" (1) => write_value,
        method "serdesReleaseBuffer" (0) => release_buffer,
        method "serdesTransferArrayBuffer" (2) => transfer_array_buffer,
        method "serdesWriteUint32" (1) => write_uint32,
        method "serdesWriteUint64" (2) => write_uint64,
        method "serdesWriteDouble" (1) => write_double,
        method "serdesWriteRawBytes" (1) => write_raw_bytes,
        method "serdesTreatViewsAsHostObjects" (1) => treat_views_as_host_objects,
        method "serdesReadHeader" (0) => read_header,
        method "serdesReadValue" (0) => read_value,
        method "serdesReceiveArrayBuffer" (2) => receive_array_buffer,
        method "serdesWireFormatVersion" (0) => wire_format_version,
        method "serdesReadUint32" (0) => read_uint32,
        method "serdesReadUint64" (0) => read_uint64,
        method "serdesReadDouble" (0) => read_double,
        method "serdesReadRawBytes" (1) => read_raw_bytes,
    }
    family crate::modules::v8_shared_vm {
        method "v8GetHeapStatistics" (0) => get_heap_statistics,
        method "v8GetHeapSpaceStatistics" (0) => get_heap_space_statistics,
        method "v8GetHeapCodeStatistics" (0) => get_heap_code_statistics,
        method "v8GetCppHeapStatistics" (0) => get_cpp_heap_statistics,
        method "v8SetFlagsFromString" (1) => set_flags_from_string,
        method "v8SetHeapSnapshotNearHeapLimit" (1) => set_heap_snapshot_near_heap_limit,
        method "v8Coverage" (0) => coverage,
        method "v8GetHeapSnapshot" (1) => get_heap_snapshot,
        method "v8WriteHeapSnapshot" (2) => write_heap_snapshot,
        method "v8QueryObjectsPublic" (1) => query_objects_public,
        method "v8IsBuildingSnapshot" (0) => is_building_snapshot,
        method "v8NotBuildingSnapshot" (2) => not_building_snapshot,
        method "v8AddPromiseHook" (1) => add_promise_hook,
        method "v8PromiseHookStop" (0) => stop_promise_hook,
        method "v8PromiseHooksEmit" (0) => emit_promise_hooks,
        method "v8CreatePromiseHook" (0) => create_promise_hook,
        method "v8PromiseHooksStopAll" (0) => stop_all_promise_hooks,
        method "v8GcProfiler" (0) => gc_profiler,
        method "v8GcProfilerStart" (0) => gc_profiler_start,
        method "v8GcProfilerStop" (0) => gc_profiler_stop,
        method "v8DefaultSerializer" (0) => default_serializer,
        method "v8DefaultDeserializer" (0) => default_deserializer,
        method "v8WriteHostObject" (1) => write_host_object,
        method "v8ReadHostObject" (0) => read_host_object,
        method "v8ReadRawBytes" (1) => read_raw_bytes,
        method "v8Serialize" (1) => serialize,
        method "v8Deserialize" (1) => deserialize,
        method "v8CachedDataVersionTag" (0) => cached_data_version_tag,
        method "v8IsStringOneByteRepresentation" (1) => is_string_one_byte_representation,
    }
    family crate::modules::dns_shared_vm {
        method "caresCanonicalizeIp" (0) => canonicalize_ip,
        method "caresIpv6Buffer" (0) => ipv6_buffer,
        method "caresStrerror" (0) => strerror,
        method "caresChannelRelease" (0) => channel_release,
        method "caresDrain" (0) => drain,
    }
    family crate::modules::cares_binding {
        method "dnsAddressArray" (0) => address_array,
        method "dnsRequestConstruct" (0) => construct,
    }
    family crate::modules::dns_shared_vm {
        method "caresChannelConstruct" (3) => channel_construct,
        method "caresChannelQuery" (2) => channel_query,
        method "caresChannelGetServers" (0) => channel_get_servers,
        method "caresChannelSetServers" (1) => channel_set_servers,
        method "caresChannelSetLocalAddress" (2) => channel_set_local_address,
        method "caresChannelCancel" (0) => channel_cancel,
    }
    family crate::modules::dns_module_shared_vm {
        method "dnsResolverBase" (0) => resolver_base,
        method "dnsResolverConstruct" (0) => resolver_construct,
        method "dnsResolverCancel" (0) => resolver_cancel,
        method "dnsResolverGetServers" (0) => resolver_get_servers,
        method "dnsResolverSetServers" (1) => resolver_set_servers,
        method "dnsResolverSetLocalAddress" (2) => resolver_set_local_address,
        method "dnsResolverQuery" (2) => resolver_query,
        method "dnsOnResolve" (3) => on_resolve,
        method "dnsResolverResolve" (3) => resolver_resolve,
        method "dnsOnLookup" (2) => on_lookup,
        method "dnsOnLookupService" (3) => on_lookup_service,
        method "dnsLookup" (3) => lookup_callback,
        method "dnsLookupPromise" (2) => lookup_promise,
        method "dnsLookupService" (3) => lookup_service_callback,
        method "dnsLookupServicePromise" (2) => lookup_service_promise,
        method "dnsGetDefaultResultOrder" (0) => get_default_result_order,
        method "dnsSetDefaultResultOrder" (1) => set_default_result_order,
        method "dnsSetDefaultServers" (1) => set_default_servers,
    }
    family crate::modules::cares_binding {
        method "dnsGetNameInfo" (3) => getnameinfo,
        method "dnsGetAddrInfo" (5) => getaddrinfo,
    }
    family crate::modules::icu_binding_shared_vm {
        #[cfg(quench_icu)]
        method "icuGetConverter" (2) => get_converter,
        #[cfg(quench_icu)]
        method "icuDecode" (4) => decode,
        #[cfg(quench_icu)]
        method "icuStringWidth" (3) => string_width,
        #[cfg(quench_icu)]
        method "icuTranscode" (3) => transcode,
        #[cfg(quench_icu)]
        method "icuErrorName" (1) => error_name,
    }
    family crate::modules::text_decoder_shared_vm {
        method "textDecoderDecode" (4, beside) => decode,
        method "textDecoderInitialize" (0) => initialize,
    }
    family crate::modules::text_encoder_shared_vm {
        method "textEncoderInitialize" (0) => initialize,
        method "textEncoderConstruct" (0) => construct,
        method "textEncoderEncoding" (0) => encoding,
        method "textEncoderEncode" (0) => encode,
        method "textEncoderEncodeInto" (2) => encode_into,
        method "textEncoderInspect" (2) => inspect,
    }
    family crate::modules::string_decoder_shared_vm {
        method "stringDecoderDecode" (0, beside) => decode,
        method "stringDecoderFlush" (0) => flush,
    }
    family crate::modules::url_whatwg_shared_vm {
        method "urlConstruct" (1) => construct,
        method "urlToString" (0) => to_string,
        method "urlGet" (0) => get_component,
        method "urlSet" (1) => set_component,
        method "urlInspect" (2) => inspect,
        method "urlParseStatic" (1) => parse_static,
        method "urlCanParse" (1) => can_parse,
        method "urlParamsConstruct" (0) => construct_params,
        method "urlParamsSize" (0) => size,
        method "urlParamsAppend" (2) => append,
        method "urlParamsDelete" (1) => delete,
        method "urlParamsGet" (1) => get_value,
        method "urlParamsGetAll" (1) => get_all,
        method "urlParamsHas" (1) => has,
        method "urlParamsSet" (2) => set,
        method "urlParamsSort" (0) => sort,
        method "urlParamsEntries" (0) => entries,
        method "urlParamsForEach" (1) => for_each,
        method "urlParamsKeys" (0) => keys,
        method "urlParamsValues" (0) => values,
        method "urlParamsToString" (0) => params_to_string,
        method "urlParamsInspect" (2) => params_inspect,
        method "urlParamsIteratorNext" (0) => iterator_next,
        method "urlParamsIteratorInspect" (2) => iterator_inspect,
    }
    family crate::modules::url_legacy_shared_vm {
        method "urlLegacyConstruct" (0) => construct,
        method "urlLegacyParseMethod" (3) => parse_method,
        method "urlLegacyFormatMethod" (0) => format_method,
        method "urlLegacyResolveMethod" (1) => resolve_method,
        method "urlLegacyResolveObjectMethod" (1) => resolve_object_method,
        method "urlLegacyParseHostMethod" (0) => parse_host_method,
        method "urlLegacyParse" (3) => parse_function,
        method "urlLegacyResolve" (2) => resolve_function,
        method "urlLegacyResolveObject" (2) => resolve_object_function,
        method "urlLegacyFormat" (2) => format_function,
    }
    family crate::modules::url_shared_vm {
        method "urlDomainToASCII" (1) => domain_to_ascii,
        method "urlDomainToUnicode" (1) => domain_to_unicode,
        method "urlPathToFileURL" (2) => path_to_file_url,
        method "urlToHttpOptions" (1) => url_to_http_options,
        method "urlIsURL" (1) => is_url_operation,
    }
    family crate::modules::punycode_shared_vm {
        method "punycodeDecode" (1) => decode,
    }
    family crate::modules::stream_wrap_shared_vm {
        method "streamWrapSocket" (2) => member,
    }
    family crate::modules::test_runner {
        method "nodeTestReporters" (2) => reporters::member,
    }
    family crate::modules::punycode_shared_vm {
        method "punycodeEncode" (1) => encode,
        method "punycodeToASCII" (1) => to_ascii,
        method "punycodeToUnicode" (1) => to_unicode,
        method "punycodeUcs2Decode" (1) => ucs2_decode_operation,
        method "punycodeUcs2Encode" (1) => ucs2_encode_operation,
    }
    family crate::modules::querystring_shared_vm {
        method "querystringUnescapeBuffer" (2) => unescape_buffer,
        method "querystringUnescape" (2) => unescape,
        method "querystringEscape" (1) => escape,
        method "querystringStringify" (4) => stringify,
        method "querystringParse" (4) => parse,
    }
    family crate::modules::string_decoder_shared_vm {
        method "stringDecoderConstruct" (1) => construct,
        method "stringDecoderWrite" (1) => write,
        method "stringDecoderEnd" (1) => end,
        method "stringDecoderText" (2) => text,
        method "stringDecoderField" (0) => field,
    }
    family crate::modules::fetch_shared_vm {
        method "fetch" (1) => fetch::fetch,
        method "webFetchFunctionInitialize" (0) => initialize_fetch,
    }
    family crate::modules::timers_shared_vm {
        global "queueMicrotask" (1) => queue_microtask,
        global "setImmediate" (1, beside) => set_immediate,
        global "clearImmediate" (1) => clear_immediate,
        global "setTimeout" (1) => set_timeout,
        global "clearTimeout" (1, beside) => clear_timer,
        global "setInterval" (1) => set_interval,
        global "clearInterval" (1) => clear_timer,
        method "timerPromisifyGet" (0) => promisify_get,
        method "timerLibuvNow" (0) => libuv_now,
        method "internalSetUnrefTimeout" (2) => set_unref_timeout,
        method "timerRefresh" (0) => refresh,
        method "timerInvoke" (0) => invoke_timeout,
        method "timerRepeatDelay" (0) => repeat_delay,
        method "timerToPrimitive" (0) => to_primitive,
        method "timerPrimitiveCleanup" (2) => primitive_cleanup,
        method "timerDispose" (0) => timer_dispose,
        method "immediateDispose" (0) => immediate_dispose,
        method "timerClose" (0) => timer_close,
        method "timerRef" (0) => timer_ref,
        method "timerUnref" (0) => timer_unref,
        method "immediateRef" (0) => immediate_ref,
        method "immediateUnref" (0) => immediate_unref,
        method "timerHasRef" (0) => handle_has_ref,
        method "immediateHasRef" (0) => handle_has_ref,
        method "timersPromiseSetTimeout" (2) => promise_set_timeout,
        method "timersPromiseSetImmediate" (1) => promise_set_immediate,
        method "timersPromiseSchedulerWait" (1) => scheduler_wait,
        method "timersPromiseSchedulerYield" (0) => scheduler_yield,
        method "timersPromiseSchedulerConstructor" (0) => scheduler_constructor,
        method "timersPromiseSchedule" (2) => schedule_promise_timeout,
        method "timersPromiseComplete" (0) => complete_promise_operation,
        method "timersPromiseAbort" (0) => abort_promise_operation,
    }
    family crate::modules::timers_interval_shared_vm {
        method "timersIntervalCreate" (2) => set_interval,
        method "timersIntervalNext" (0) => next,
        method "timersIntervalReturn" (1) => finish_with_return,
        method "timersIntervalThrow" (1) => finish_with_throw,
        method "timersIntervalIterator" (0) => iterator,
        method "timersIntervalTick" (0) => tick,
        method "timersIntervalAbort" (0) => abort,
    }
    family crate::modules::module_shared_vm {
        method "isBuiltin" (1) => is_builtin,
        method "createRequire" (1) => create_require,
        method "moduleNodePaths" (1) => node_module_paths,
        method "findPackageJSON" (1) => find_package_json,
    }
    family crate::modules::url_shared_vm {
        method "fileURLToPath" (1) => file_url_to_path,
        method "fileURLToPathBuffer" (2) => file_url_to_path_buffer,
    }
    family crate::modules::clone_shared_vm {
        global "structuredClone" (1) => structured_clone,
    }
    family crate::modules::tty_shared_vm {
        method "ttyIsatty" (1) => isatty,
    }
    family crate::modules::process_lazy_shared_vm {
        method "processGetActiveResourcesInfo" (0) => active_resources_info,
        method "processGetActiveRequests" (0) => active_requests,
        method "processSetSourceMapsEnabled" (1) => set_source_maps_enabled,
        method "processSourceMapsEnabled" (0) => source_maps_enabled,
        method "processAbort" (0) => abort,
        method "processGetBuiltinModule" (1) => get_builtin_module,
        method "processRef" (1) => ref_object,
        method "processUnref" (1) => unref_object,
        method "processAllowedFlagsGet" (0) => allowed_flags_get,
        method "processAllowedFlagsSet" (1) => allowed_flags_set,
        method "processFlagsAdd" (0) => flags_add,
        method "processFlagsDelete" (0) => flags_delete,
        method "processFlagsClear" (0) => flags_clear,
        method "processFlagsHas" (1) => flags_has,
        method "processFlagsEntries" (0) => flags_entries,
        method "processFlagsForEach" (1) => flags_for_each,
        method "processFlagsValues" (0) => flags_values,
        method "processFlagsSize" (0) => flags_size,
        method "processFinalizationGet" (0) => finalization_get,
        method "processFinalizationSet" (1) => finalization_set,
        method "processFinalizationRegister" (2) => finalization_register,
        method "processFinalizationRegisterBeforeExit" (2) => finalization_register_before_exit,
        method "processFinalizationUnregister" (1) => finalization_unregister,
        method "processFinalizationRun" (0) => finalization_run,
    }
    family crate::modules::process_metrics_shared_vm {
        #[cfg(unix)]
        method "processCpuUsage" (1) => public_process_cpu,
        #[cfg(unix)]
        method "processThreadCpuUsage" (1) => public_thread_cpu,
        #[cfg(unix)]
        method "processMemoryUsage" (0) => public_memory_usage,
        #[cfg(unix)]
        method "processResourceUsage" (0) => public_resource_usage,
        #[cfg(unix)]
        method "processExecvePublic" (1) => public_execve,
    }
    family crate::modules::bootstrap_realm_shared_vm {
        method "realmBuiltinByUsers" (1) => can_be_required_by_users,
        method "realmBuiltinWithoutScheme" (1) => can_be_required_without_scheme,
        method "realmBuiltinNormalize" (1) => normalize_requirable_id,
        method "realmBuiltinIsBuiltin" (1) => is_builtin,
        method "realmBuiltinSchemeOnly" (0) => scheme_only_names,
        method "realmBuiltinAll" (0) => all_ids,
    }
    family crate::modules::process_permission_shared_vm {
        method "permissionHas" (2) => has,
        method "permissionDrop" (2) => drop_permission,
    }
    family crate::modules::domain_shared_vm {
        method "domainConstruct" (0) => construct,
        method "domainCreate" (0) => create,
        method "domainErrorHandler" (1) => error_handler_method,
        method "domainEnter" (0) => enter_method,
        method "domainExit" (0) => exit_method,
        method "domainAdd" (1) => add,
        method "domainRemove" (1) => remove,
        method "domainRun" (1) => run,
        method "domainIntercept" (1) => intercept,
        method "domainBind" (1) => bind,
        method "domainRunBound" (0) => run_bound,
        method "domainRunIntercepted" (0) => run_intercepted,
        method "domainEmitterInit" (1) => emitter_init,
        method "domainEmitterEmit" (0) => emitter_emit,
        method "domainCapture" (1) => capture,
        method "domainClear" (0) => clear_operation,
        method "domainUpdateCapture" (0) => update_capture_operation,
        method "domainProcessNewListener" (2) => process_new_listener,
        method "domainProcessRemoveListener" (2) => process_remove_listener,
        method "domainRefuseCapture" (1) => refuse_capture,
        method "domainHookInit" (4) => hook_init,
        method "domainHookBefore" (1) => hook_before,
        method "domainHookAfter" (1) => hook_after,
        method "domainHookDestroy" (1) => hook_destroy,
        method "domainTopLevelCallback" (1) => top_level_callback,
    }
    family crate::modules::domain_trampoline {
        method "asyncGetOrSetAsyncId" (1) => get_or_set_async_id,
        method "asyncUseDomainTrampoline" (1) => use_domain_trampoline,
    }
    family crate::modules::source_map_shared_vm {
        method "sourceMapFind" (1) => find_source_map,
        method "sourceMapsSupportGet" (0) => get_support,
        method "sourceMapsSupportSet" (1) => set_support_operation,
        method "sourceMapConstruct" (1) => construct,
        method "sourceMapClassExport" (0) => class_export,
        method "sourceMapPayload" (0) => payload,
        method "sourceMapLineLengths" (0) => line_lengths_getter,
        method "sourceMapFindEntry" (2) => find_entry,
        method "sourceMapFindOrigin" (2) => find_origin,
    }
    family crate::modules::sea_shared_vm {
        method "seaIsSea" (0) => is_sea,
        method "seaGetAsset" (2) => get_asset,
        method "seaGetRawAsset" (1) => get_raw_asset,
        method "seaGetAssetAsBlob" (2) => get_raw_asset,
        method "seaGetAssetKeys" (0) => get_asset_keys,
    }
    family crate::modules::sqlite_shared_vm {
        method "sqliteDatabase" (2) => database::member,
        method "sqliteStatement" (2) => statement::member,
    }
    family crate::modules::trace_shared_vm {
        method "traceInitialize" (2) => initialize,
        method "traceInspect" (3) => inspect,
        method "traceInternal" (1) => internal_binding,
        #[cfg(unix)]
        method "binding:os" (0) => binding_os,
        #[cfg(unix)]
        method "binding:credentials" (0) => binding_credentials,
        method "binding:fs" (0) => binding_fs,
        method "binding:errors" (0) => binding_errors,
        method "binding:report" (0) => binding_report,
        #[cfg(unix)]
        method "binding:process_methods" (0) => binding_process_methods,
        method "binding:modules" (0) => binding_modules,
        method "binding:stream_wrap" (0) => binding_stream_wrap,
        method "binding:tty_wrap" (0) => binding_tty_wrap,
        method "binding:udp_wrap" (0) => binding_udp_wrap,
        method "binding:pipe_wrap" (0) => binding_pipe_wrap,
        method "binding:tcp_wrap" (0) => binding_tcp_wrap,
        method "binding:contextify" (0) => binding_contextify,
        method "binding:types" (0) => binding_types,
        method "binding:messaging" (0) => binding_messaging,
        method "binding:crypto_keys" (0) => binding_crypto_keys,
        method "binding:util" (0) => binding_util,
        method "binding:options" (0) => binding_options,
        method "binding:string_decoder" (0) => binding_string_decoder,
        method "binding:zlib" (0) => binding_zlib,
        method "binding:serdes" (0) => binding_serdes,
        method "binding:ipc_serdes" (0) => binding_ipc_serdes,
        method "binding:v8" (0) => binding_v8,
        method "binding:heap_utils" (0) => binding_heap_utils,
        method "binding:internal_only_v8" (0) => binding_internal_only_v8,
        method "binding:encoding_binding" (0) => binding_encoding_binding,
        #[cfg(quench_icu)]
        method "binding:icu" (0) => binding_icu,
        method "binding:config" (0) => binding_config,
        method "binding:symbols" (0) => binding_symbols,
        method "binding:cares_wrap" (0) => binding_cares_wrap,
        method "binding:http_parser" (0) => binding_http_parser,
        method "binding:http2" (0) => binding_http2,
        method "binding:buffer" (0) => binding_buffer,
        method "binding:url" (0) => binding_url,
        method "binding:blob" (0) => binding_blob,
        method "binding:crypto" (0) => binding_crypto,
        method "binding:timers" (0) => binding_timers,
        method "binding:performance" (0) => binding_performance,
        method "binding:uv" (0) => binding_uv,
        method "binding:fs_event_wrap" (0) => binding_fs_event_wrap,
        method "binding:trace_events" (0) => binding_trace_events,
        method "binding:cjs_lexer" (0) => binding_cjs_lexer,
        method "binding:constants" (0) => binding_constants,
        method "cjsLexerParse" (1) => cjs_lexer_parse,
        method "traceRecord" (5) => record,
        method "traceCategoryBuffer" (1) => category_buffer,
        method "traceCategoryEnabled" (1) => category_enabled,
        method "traceCreate" (1) => create,
        method "ttyWrapConstructor" (2) => tty_wrap_constructor,
        method "ttyWrapGetWindowSize" (1) => tty_wrap_get_window_size,
        method "ttyWrapSetRawMode" (1) => tty_wrap_set_raw_mode,
        method "traceEnable" (0) => enable,
        method "traceDisable" (0) => disable,
        method "traceCategories" (0) => categories,
        method "traceEnabled" (0) => enabled,
        method "traceGetEnabledCategories" (0) => get_enabled_categories,
    }
    family crate::modules::cli_options_shared_vm {
        method "cliModuleInfo" (0) => internal::get_info,
        method "cliModuleValue" (1) => internal::get_value,
        method "cliModuleFlags" (0) => internal::get_flags,
        method "cliModuleAllowUnauthorized" (0) => internal::allow_unauthorized,
        method "cliModuleEmbedder" (0) => internal::get_embedder,
        method "cliModuleSchema" (0) => internal::generate_schema,
        method "cliModuleRefresh" (0) => internal::refresh,
    }
    // Each builtin module's builder (`commonjs::builtin!`).
    family commonjs::builders {
        method "builtin:internal/options" (0) => internal_options,
        method "builtin:_http_agent" (0) => http_agent,
        method "builtin:_http_client" (0) => http_client,
        method "builtin:_http_incoming" (0) => http_incoming,
        method "builtin:_http_outgoing" (0) => http_outgoing,
        method "builtin:_http_server" (0) => http_server,
        method "builtin:_tls_common" (0) => tls_common,
        method "builtin:_tls_wrap" (0) => tls_wrap,
        #[cfg(quench_openssl_provider)]
        method "builtin:internal/crypto/keys" (0) => internal_crypto_keys,
        method "builtin:internal/source_map/source_map_cache" (0) => internal_source_map_cache,
        method "builtin:internal/worker/io" (0) => internal_worker_io,
        method "builtin:internal/worker" (0) => internal_worker,
        method "builtin:internal/abort_controller" (0) => internal_abort_controller,
        method "builtin:internal/process/task_queues" (0) => internal_task_queues,
        method "builtin:internal/streams/readable" (0) => internal_streams_readable,
        method "builtin:internal/streams/writable" (0) => internal_streams_writable,
        method "builtin:internal/streams/duplex" (0) => internal_streams_duplex,
        method "builtin:internal/streams/transform" (0) => internal_streams_transform,
        method "builtin:internal/streams/passthrough" (0) => internal_streams_passthrough,
        method "builtin:internal/streams/end-of-stream" (0) => internal_streams_end_of_stream,
        method "builtin:internal/streams/legacy" (0) => internal_streams_legacy,
        method "builtin:internal/streams/state" (0) => internal_streams_state,
        method "builtin:internal/streams/utils" (0) => internal_streams_utils,
        method "builtin:internal/streams/destroy" (0) => internal_streams_destroy,
        method "builtin:internal/streams/pipeline" (0) => internal_streams_pipeline,
        method "builtin:internal/streams/add-abort-signal" (0) => internal_streams_add_abort_signal,
        method "builtin:internal/net" (0) => internal_net,
        method "builtin:_http_common" (0) => http_common,
        method "builtin:punycode" (0) => punycode,
        method "builtin:readline/promises" (0) => readline_promises,
        method "builtin:constants" (0) => constants,
        method "builtin:inspector/promises" (0) => inspector_promises,
        method "builtin:inspector" (0) => inspector,
        method "builtin:wasi" (0) => wasi,
        method "builtin:sqlite" (0) => sqlite,
        method "builtin:node:test/reporters" (0) => node_test_reporters,
        method "builtin:_stream_wrap" (0) => stream_wrap,
        method "builtin:fs" (0) => fs,
        method "builtin:internal/url" (0) => internal_url,
        method "builtin:util/types" (0) => util_types,
        method "builtin:fs/promises" (0) => fs_promises,
        method "builtin:net" (0) => net,
        method "builtin:http" (0) => http,
        method "builtin:os" (0) => os,
        method "builtin:buffer" (0) => buffer,
        method "builtin:stream" (0) => stream,
        method "builtin:stream/promises" (0) => stream_promises,
        method "builtin:stream/web" (0) => web_streams,
        method "builtin:string_decoder" (0) => string_decoder,
        method "builtin:timers" (0) => timers,
        method "builtin:timers/promises" (0) => timers_promises,
        method "builtin:internal/timers" (0) => internal_timers,
        method "builtin:node:test" (0) => node_test,
        method "builtin:vm" (0) => vm,
        method "builtin:worker_threads" (0) => worker_threads,
        method "builtin:url" (0) => url,
        method "builtin:querystring" (0) => querystring,
        method "builtin:assert" (0) => assert,
        method "builtin:assert/strict" (0) => assert_strict,
        method "builtin:path" (0) => path,
        method "builtin:path/posix" (0) => path_posix,
        method "builtin:path/win32" (0) => path_win32,
        method "builtin:async_hooks" (0) => async_hooks,
        method "builtin:internal/async_hooks" (0) => internal_async_hooks,
        method "builtin:diagnostics_channel" (0) => diagnostics_channel,
        method "builtin:internal/dgram" (0) => internal_dgram,
        method "builtin:internal/blocklist" (0) => internal_blocklist,
        method "builtin:internal/socketaddress" (0) => internal_socketaddress,
        method "builtin:readline" (0) => readline,
        method "builtin:stream/consumers" (0) => stream_consumers,
        method "builtin:events" (0) => events,
        method "builtin:console" (0) => console,
        method "builtin:tty" (0) => tty,
        method "builtin:dns" (0) => dns,
        method "builtin:dgram" (0) => dgram,
        method "builtin:perf_hooks" (0) => perf_hooks,
        method "builtin:zlib" (0) => zlib,
        method "builtin:crypto" (0) => crypto,
        method "builtin:domain" (0) => domain,
        method "builtin:tls" (0) => tls,
        method "builtin:v8" (0) => v8,
        method "builtin:module" (0) => module,
        method "builtin:util" (0) => util,
        method "builtin:sys" (0) => sys,
        method "builtin:child_process" (0) => child_process,
        method "builtin:internal/child_process" (0) => internal_child_process,
        method "builtin:https" (0) => https,
        method "builtin:trace_events" (0) => trace_events,
        method "builtin:dns/promises" (0) => dns_promises,
        method "builtin:internalBinding/cares_wrap" (0) => cares_binding,
        method "builtin:http2" (0) => http2,
        method "builtin:internalBinding/http2" (0) => http2_binding,
        method "builtin:cluster" (0) => cluster,
        method "builtin:repl" (0) => repl,
        method "builtin:sea" (0) => sea,
    }
}

/// The file a directory's `package.json` `main` names, which Node suggests importing
/// instead of the directory (`ERR_UNSUPPORTED_DIR_IMPORT`).
fn esm_directory_import_suggestion(directory: &std::path::Path) -> Option<String> {
    let manifest = std::fs::read_to_string(directory.join("package.json")).ok()?;
    let package = serde_json::from_str::<serde_json::Value>(&manifest).ok()?;
    let main = package.get("main")?.as_str()?;
    let target = directory.join(main);
    let candidates = if target.extension().is_some() {
        vec![target]
    } else {
        ["js", "mjs", "cjs", "json"]
            .into_iter()
            .map(|extension| target.with_extension(extension))
            .collect()
    };
    candidates
        .into_iter()
        .find(|candidate| candidate.is_file())
        .and_then(|candidate| url::Url::from_file_path(candidate).ok())
        .map(|url| url.to_string())
}

impl quench_runtime::Host for NodeHost {
    fn observes_promise_lifecycle(&self) -> bool {
        self.shared_state.borrow().async_hooks.tracks_promises()
    }

    /// A job boundary prunes tracked Promise resources and runs before/after hooks; with
    /// no Promise tracked and no hook tracking them, it does neither
    /// (`async_hooks_shared_vm::promise_job_boundary`).
    fn observes_promise_job_boundaries(&self) -> bool {
        self.shared_state.borrow().async_hooks.observes_job_boundaries()
    }

    /// A collection boundary's releases (`resident_pages::release_at_collection`): under
    /// memory-first the code a run touched and the system allocator's free pages leave at
    /// every boundary; the default keeps the code, which the run executes again right after,
    /// and paces the system allocator's trim. Under every policy the small-object allocator's
    /// empty pages leave too, past what its recent intervals took, at most once per its purge
    /// delay (`quench_alloc::release_empty_pages`): a server's collections empty pages of every
    /// phase's short-lived objects, which otherwise stayed resident beside the heap's next
    /// peak (board load, glibc production, same host, 3 runs each, 2026-10-27, final peak
    /// RSS: fastify 41.7-45.3 -> 39.4-40.8 MB, hono 43.0-49.4 -> 38.4-41.1 MB, throughput
    /// within noise). Every policy counts the collection for the release before output
    /// (`resident_pages::note_collection`).
    fn at_collection_boundary(&mut self, policy: quench_runtime::MemoryPolicy) {
        crate::host::resident_pages::release_at_collection(policy.returns_pages_at_collections());
        quench_alloc::release_empty_pages();
        crate::host::resident_pages::note_collection();
    }

    fn after_collection(context: &mut quench_runtime::CollectionContext<'_>) {
        let shared = context.host_as::<crate::host::NodeHost>().shared_state();
        let hooks: Vec<_> = shared.borrow().armed_hooks().collect();
        for hooks in hooks {
            (hooks.prune_at_collection)(context);
        }
    }

    /// The pages the program touched leave the resident set before the code generator's join
    /// it, as compiling a module's bytecode does (`compile_wasm`): loading, linking and
    /// instantiating a WebAssembly module, or the interpreter and the builtins a JavaScript
    /// program ran. A JavaScript compile is the peak of a short numeric program (V8-v7
    /// NavierStokes `--jit` under MemoryFirst, plain x86_64 build, 2026-10-22: max RSS
    /// 10.84-10.94 -> 8.80-8.89 MB, Score within noise).
    fn before_native_compilation(&mut self) {
        crate::host::resident_pages::at_native_compilation(crate::host::resident_pages::NativeCompilation::Before);
    }

    /// The code generator's pages, and the allocator's pages its scratch memory freed, leave
    /// the resident set before the program runs on (V8-v7 Crypto `--jit` under MemoryFirst,
    /// plain x86_64 build, 2026-10-22: max RSS 6.82-6.84 -> 5.91 MB with the release before).
    fn after_native_compilation(&mut self) {
        crate::host::resident_pages::at_native_compilation(crate::host::resident_pages::NativeCompilation::After);
    }

    /// Snapshots and compile-cache entries are tracked read-only mappings
    /// (`startup_snapshot::load_or_schedule`, `CacheEntry::load`).
    fn kept_bytes_read(bytes: &[u8]) {
        crate::host::resident_pages::release_tracked_bytes(bytes);
    }

    #[cfg(feature = "native-execution")]
    fn kept_native_program(&mut self, name: &str, parts: &[&str]) -> Result<Option<quench_runtime::NativeJsProgram>, quench_runtime::NativeSourceError> {
        match self.native_program_resolver.as_mut() {
            Some(resolve) => resolve(name, parts),
            None => Ok(None),
        }
    }

    fn kept_compiled_program(&mut self, name: &str, parts: &[&str]) -> Option<quench_runtime::KeptBytes> {
        crate::host::resident_pages::release_at_module_load();
        self.compile_cache.entry(name, parts)?.load()
    }
    fn keeps_compiled_programs(&self) -> bool {
        self.compile_cache.directory().is_some()
    }
    fn keep_compiled_program(&mut self, name: &str, parts: &[&str], bytes: &[u8]) {
        if let Some(entry) = self.compile_cache.entry(name, parts) {
            entry.store(bytes);
        }
        crate::host::resident_pages::after_program_kept();
    }
    /// A decoded program after bootstrap (the entry and its modules, a builtin or library
    /// module loaded on first use) releases what loading it touched, as its compilation would
    /// have at its phase boundary: with the compile cache warm, a run otherwise reaches no
    /// release between bootstrap and its first collection (CoreMark as a Wasm ES module,
    /// static x86_64 unbolted, 2026-10-21: max RSS 4404 -> 3412 KiB; through
    /// `WebAssembly.instantiate`, 4920 -> 4016). Bootstrap's own programs decode back to back,
    /// where a release after each only refaulted the same loader code (an empty script's run
    /// 11 -> 18 ms). Decodes after bootstrap release at most once per interval, as code
    /// generation does (`resident_pages::at_compile_phase`): an npm package decodes hundreds
    /// of modules back to back, and a release after each paged out every mapping again
    /// (lodash scenario, x86_64 VM, 2026-10-22: 45,700 madvise calls, 87 -> 372 ms).
    fn cached_program_decoded(&mut self) {
        if self.bootstrapped {
            crate::host::resident_pages::at_compile_phase(quench_runtime::CompilePhase::CodeGeneration);
        }
    }

    fn proper_tail_calls(&self) -> bool {
        false
    }

    fn allows_natives_syntax(&self) -> bool {
        self.shared_state.borrow().exec_argv.iter().any(|flag| matches!(flag.as_str(), "--allow-natives-syntax" | "--allow_natives_syntax"))
    }

    fn nonextensible_applies_to_private(&self) -> bool {
        false
    }

    /// Node agents (the main thread and workers) may block in `Atomics.wait`.
    fn can_block(&self) -> bool {
        true
    }

    fn write_line(&mut self, text: &str) {
        let output = self.shared_state().borrow().output.clone();
        match output {
            Some(output) => output(&format!("{text}\n")),
            None => quench_runtime::Host::write_line(&mut SystemHost, text),
        }
    }

    fn clock_millis(&mut self) -> f64 {
        quench_runtime::Host::clock_millis(&mut SystemHost)
    }

    fn validate_wasm(&mut self, bytes: &[u8], mode: quench_runtime::ExecutionMode) -> bool {
        WASM_ROUTES.get().is_some_and(|routes| (routes.validate)(bytes, mode))
    }

    fn compile_wasm(
        &mut self,
        bytes: &[u8],
        mode: quench_runtime::ExecutionMode,
    ) -> Result<quench_runtime::WasmModule, String> {
        let routes = WASM_ROUTES.get().ok_or("WebAssembly compilation is not available in this host")?;
        (routes.compile)(bytes, mode)
    }

    fn resolve_dynamic_import(
        &mut self, referrer: &str, specifier: &str,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        self.resolve_module_request(referrer, specifier, false)
    }

    fn validate_module_type(
        &mut self,
        module: &quench_runtime::ModuleSource,
        module_type: &str,
    ) -> Result<(), quench_runtime::ModuleLoadError> {
        let url = self.import_meta_url(&module.name);
        esm_errors::validate_type(&url, module_type)
    }

    fn import_meta_url(&mut self, source_name: &str) -> String {
        if source_name.starts_with("node:")
            || source_name.starts_with("file:")
            || source_name.starts_with("<")
        {
            return source_name.to_owned();
        }
        let path = std::path::Path::new(source_name);
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        url::Url::from_file_path(absolute)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| source_name.to_owned())
    }

    fn import_meta_filename(&mut self, source_name: &str) -> Option<String> {
        let path = if source_name.starts_with("file:") {
            url::Url::parse(source_name).ok()?.to_file_path().ok()?
        } else if source_name.starts_with("node:") || source_name.starts_with('<') {
            return None;
        } else {
            std::path::PathBuf::from(source_name)
        };
        let absolute = if path.is_absolute() {
            path
        } else {
            std::env::current_dir().ok()?.join(path)
        };
        let canonical = std::fs::canonicalize(&absolute).unwrap_or(absolute);
        Some(canonical.to_string_lossy().into_owned())
    }

    fn initializes_import_meta(&self) -> bool {
        self.shared_state.borrow().hmr.is_some()
    }

    fn initialize_import_meta(
        context: &mut NativeContext<'_>,
        source_name: &str,
        import_meta: quench_runtime::RootId,
    ) -> Result<(), RootedError> {
        crate::host::hmr::initialize_import_meta(context, source_name, import_meta)
    }

    fn stack_source_name(&mut self, source_name: &str, is_module: bool) -> String {
        if is_module {
            self.import_meta_url(source_name)
        } else if self.eval_builtin_globals && source_name == self.inline_source.compilation_name()
        {
            self.inline_source.label().to_owned()
        } else {
            source_name.to_owned()
        }
    }

    fn create_promise_context(
        &mut self,
        parent: Option<quench_runtime::HostExecutionContext>,
    ) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::create_promise_context(&self.shared_state, parent)
    }

    fn initialize_promise(
        context: &mut NativeContext<'_>,
        promise: quench_runtime::RootId,
        resource: quench_runtime::HostExecutionContext,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::initialize_promise(context, promise, resource)
    }

    fn promise_job_boundary(
        context: &mut NativeContext<'_>,
        resource: quench_runtime::HostExecutionContext,
        before: bool,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::promise_job_boundary(context, resource, before)
    }

    fn promise_settled(
        context: &mut NativeContext<'_>,
        resource: quench_runtime::HostExecutionContext,
    ) -> Result<(), RootedError> {
        crate::modules::async_hooks_shared_vm::promise_settled(context, resource)
    }

    fn capture_job_context(
        &mut self,
        resource: Option<quench_runtime::HostExecutionContext>,
    ) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::capture_job_context(&self.shared_state, resource)
            .map(quench_runtime::HostExecutionContext)
    }

    fn enter_job_context(
        &mut self,
        context: quench_runtime::HostExecutionContext,
    ) -> Option<quench_runtime::HostExecutionContext> {
        let previous =
            crate::modules::async_hooks_shared_vm::enter_job_context(&self.shared_state, context.0);
        Some(quench_runtime::HostExecutionContext(previous))
    }

    fn restore_job_context(&mut self, previous: Option<quench_runtime::HostExecutionContext>) {
        if let Some(previous) = previous {
            crate::modules::async_hooks_shared_vm::restore_job_context(
                &self.shared_state,
                previous.0,
            );
        }
    }

    fn enter_unobserved_job(&mut self, entered: bool) -> Option<quench_runtime::HostExecutionContext> {
        crate::modules::async_hooks_shared_vm::enter_unobserved_job(&self.shared_state, entered)
            .map(quench_runtime::HostExecutionContext)
    }

    #[inline]
    fn end_unobserved_job(&mut self) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::end_unobserved_job(&self.shared_state)
    }

    fn leave_unobserved_job(&mut self) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::leave_unobserved_job(&self.shared_state)
    }

    fn release_job_context(
        &mut self,
        context: quench_runtime::HostExecutionContext,
    ) -> Vec<quench_runtime::RootId> {
        crate::modules::async_hooks_shared_vm::release_job_context(&self.shared_state, context.0)
    }

    fn release_promise_contexts(&mut self, contexts: &[quench_runtime::HostExecutionContext]) {
        crate::modules::async_hooks_shared_vm::release_promise_contexts(&self.shared_state, contexts);
    }

    fn function_count(&self) -> usize {
        OPERATION_DESCRIPTORS.len()
    }

    fn global_functions(&self) -> Vec<quench_runtime::HostFunctionId> {
        global_operations()
    }

    fn function_descriptor(&self, index: usize) -> Option<HostFunctionDescriptor> {
        OPERATION_DESCRIPTORS.get(index).copied()
    }

    fn function_callback(&self, index: usize) -> Option<HostCallback> {
        // A build-time evaluation runs only the operations its gate admits (`aot::prefix`).
        if crate::aot::prefix::armed() {
            let name = OPERATION_DESCRIPTORS.get(index)?.name;
            if !crate::aot::prefix::admits(name) {
                crate::aot::prefix::refuse(crate::aot::prefix::input_of(name));
                return Some(crate::aot::prefix::refused);
            }
        }
        self.capabilities.operations.get(index).copied()
    }

    /// A build-time run saved at rest settles only the lazy globals whose initializers its
    /// gate admits (`aot::prefix`): any other initializer is an input the image reads as it runs.
    fn settles_at_rest(&self, index: usize) -> bool {
        !crate::aot::prefix::armed() || OPERATION_DESCRIPTORS.get(index).is_some_and(|descriptor| crate::aot::prefix::admits(descriptor.name))
    }

    fn function_row(&self, index: usize) -> Option<quench_runtime::staged::host_rows::HostRow> {
        OPERATION_ROWS.get(index).copied().flatten()
    }

    /// The host operations a lane calls beside its frameless activations: each reads no
    /// frame, only argument values and host state, and enters guest code, if at all, through
    /// the runtime's calls (`Host::host_function_runs_beside_activations`).
    fn host_function_runs_beside_activations(&self, index: usize) -> bool {
        BESIDE_OPERATIONS.get(index / u64::BITS as usize)
            .is_some_and(|word| word & (1 << (index % u64::BITS as usize)) != 0)
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        crate::host::resident_pages::release_read_only_pages();
        // Each step stores what it builds in the heap or retains it, so its own handles are
        // released as it ends (`scoped`) instead of piling up for the whole bootstrap.
        context.scoped(crate::modules::text_decoder_shared_vm::install_global)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_text_decoder");
        context
            .host_as::<crate::host::NodeHost>()
            .shared_state()
            .borrow_mut()
            .reset_cached_vm_roots();
        context.scoped(crate::modules::process_shared_vm::initialize)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_process");
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(|context| {
            crate::modules::events_shared_vm::initialize_targets(context)?;
            crate::modules::async_hook_registry_shared_vm::initialize(context).map(|_| ())
        })?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_event_target_polyfill");
        context.scoped(install_event_emitter)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_event_emitter_polyfill");
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(install_gc_global)?;
        context.scoped(crate::modules::timers_shared_vm::install_promisify_globals)?;
        commonjs::initialize(context)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_commonjs");
        context.host_as::<crate::host::NodeHost>().bootstrapped = true;
        Ok(())
    }

    fn resume(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        Self::resume_at_rest(context)?;
        if !context.host_as::<crate::host::NodeHost>().bootstrapped {
            commonjs::finish_initialize(context)?;
            context.host_as::<crate::host::NodeHost>().bootstrapped = true;
        }
        Ok(())
    }

    /// A run saved at its wait for input (`aot::prefix::reach_wait`) finished installing
    /// before it was saved: only the process's own inputs are bound again.
    fn resume_at_rest(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        crate::host::resident_pages::release_read_only_pages();
        context.scoped(crate::modules::process_shared_vm::refresh_identity)?;
        context.scoped(commonjs::refresh_module_paths)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_resume_identity");
        context.scoped(crate::modules::performance_binding_shared_vm::refresh_time_origins)?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_resume_time_origins");
        Ok(())
    }
}

/// The shared EventEmitter, and the process streams that take part in its protocol.
fn install_event_emitter(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let event_data = context
        .host_as::<crate::host::NodeHost>()
        .shared_state()
        .borrow()
        .event_targets_api
        .ok_or_else(|| RootedError::host("event listener configuration missing"))?;
    let shape_key = crate::modules::js::get(context, event_data, "shapeKey")?;
    let capture_key =
        crate::modules::js::get(context, event_data, "captureKey")?;
    let _ = (shape_key, capture_key);
    crate::modules::event_emitter_shared_vm::install_class(context, event_data)?;
    crate::modules::event_constructor_shared_vm::install(context)?;
    crate::modules::event_emitter_shared_vm::initialize(context)?;
    crate::modules::event_limits_shared_vm::initialize(context)?;
    // Native stdio writes still participate in the shared EventEmitter
    // protocol; consumers such as util.styleText validate that protocol.
    let global = context.global_root()?;
    let key = context.string_rooted("__nodeEventEmitter");
    let emitter = context.get_property_rooted(global, key)?;
    let key = context.string_rooted("prototype");
    let prototype = context.get_property_rooted(emitter, key)?;
    let key = context.string_rooted("process");
    let process = context.get_property_rooted(global, key)?;
    for name in ["stdout", "stderr"] {
        let key = context.string_rooted(name);
        let stream = context.get_property_rooted(process, key)?;
        context.set_prototype_rooted(stream, prototype)?;
    }
    crate::modules::process_prototype::inherit_emitter(context, process, prototype)?;
    context.call_rooted(emitter, process, &[])?;
    let key = context.string_rooted("on");
    let on = context.get_property_rooted(process, key)?;
    for (event, operation_name, name) in [
        (
            "newListener",
            crate::host::shared_vm::operation!("processStartListeningSignal"),
            "startListeningIfSignal",
        ),
        (
            "removeListener",
            crate::host::shared_vm::operation!("processStopListeningSignal"),
            "stopListeningIfSignal",
        ),
    ] {
        let event = context.string_rooted(event);
        let function = context.host_constructor_named(operation_name, name)?;
        context.call_rooted(on, process, &[event, function])?;
    }
    Ok(())
}

/// `globalThis.gc` under `--expose-gc`.
fn install_gc_global(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let shared = context.host_as::<crate::host::NodeHost>().shared_state();
    let shared = shared.borrow();
    let expose_gc = shared.cli_options.expose_gc;
    drop(shared);
    if expose_gc {
        // `gc()` collects at once; Node's `{ execution: 'async' }` form is not implemented.
        let gc = context.host_function(crate::host::shared_vm::operation!("gc"))?;
        let key = context.string_rooted("gc");
        let global = context.global_root()?;
        context.define_data_property_rooted(global, key, gc, true, true, false)?;
    }
    Ok(())
}

/// One export-name authority for Node's ESM facade generation and AOT SDK staging.
pub(crate) fn builtin_export_names(name: &str) -> &'static [String] {
    static EXPORTS: std::sync::OnceLock<std::collections::BTreeMap<String, Vec<String>>> = std::sync::OnceLock::new();
    EXPORTS.get_or_init(|| serde_json::from_str(include_str!("builtin_esm_exports.json"))
        .expect("generated Node builtin export names are valid JSON"))
        .get(name).map(Vec::as_slice).unwrap_or(&[])
}

impl NodeHost {
    /// The module `require(esm)` loads for `url`, a file the require resolved: an unknown
    /// extension loads as `.js` here, where an import would refuse it.
    pub(crate) fn resolve_required_module(
        &mut self, referrer: &str, specifier: &str,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        self.resolve_module_request(referrer, specifier, true)
    }

    fn resolve_module_request(
        &mut self, referrer: &str, specifier: &str, from_require: bool,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        #[cfg(feature = "native-execution")]
        if let Some(module) = self.embedded_import(referrer, specifier)? { return Ok(Some(module)); }
        // A binary whose program makes no code resolves only what it embeds (`enable_dynamic_source`).
        let Some(filesystem_import) = source_route(|routes| routes.filesystem_import) else {
            return Err(format!("module {specifier} cannot load: this executable compiles no source").into());
        };
        let module = filesystem_import(self, referrer, specifier, from_require)?;
        if let Some(module) = &module { self.record_import(referrer, specifier, module)?; }
        Ok(module)
    }

    /// Node's source/interop policy for a resolved import; frozen images use its
    /// compiler-captured result through the same host contract.
    fn resolve_filesystem_import(
        &mut self, referrer: &str, specifier: &str, from_require: bool,
    ) -> Result<Option<quench_runtime::ModuleSource>, quench_runtime::ModuleLoadError> {
        if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
            return Err("native guest code required: module source resolution is unavailable".into());
        }
        let builtin_name = specifier.strip_prefix("node:").unwrap_or(specifier);
        let builtin = crate::host::shared_vm::commonjs::is_builtin_specifier(specifier);
        if !builtin && specifier.starts_with("node:") {
            return Err(esm_errors::unknown_builtin(specifier));
        }
        if let Some(error) = esm_errors::unsupported_scheme(specifier) {
            return Err(error);
        }
        if builtin {
            let exports = builtin_export_names(builtin_name);
            let require_specifier = format!("node:{builtin_name}");
            let mut source = format!(
                "const __quenchModule = globalThis[\"\\0quench:require\"]({});\nexport default __quenchModule;\n",
                serde_json::to_string(&require_specifier).map_err(|error| error.to_string())?
            );
            // lib/internal/bootstrap/realm.js `syncExports`: each name is read with `getOwn`,
            // in the order the module lists its own keys (`builtin_export_values`). A member
            // still a pending lazy data property is bound to its pending value instead, and
            // the listener gives the binding the member's value when its group materializes.
            let assignments: String = exports
                .iter()
                .enumerate()
                .map(|(index, name)| format!("case {index}: {name} = value; break; "))
                .collect();
            source.push_str(&format!(
                "const __quenchExports = globalThis[{}](__quenchModule, {}, (index, value) => {{ switch (index) {{ {assignments}}} }});\n",
                serde_json::to_string(crate::host::shared_vm::commonjs::BUILTIN_EXPORT_VALUES)
                    .map_err(|error| error.to_string())?,
                serde_json::to_string(exports).map_err(|error| error.to_string())?
            ));
            for (index, name) in exports.iter().enumerate() {
                source.push_str(&format!("export let {name} = __quenchExports[{index}];\n"));
            }
            return Ok(Some(quench_runtime::ModuleSource::text(
                format!("node:quench-builtin/{builtin_name}"),
                source,
            )));
        }

        // Each (referrer, specifier) resolves to one location, as Node's loader caches a
        // resolution (`ModuleLoader#resolveCache`); module linking asks for each request in
        // several of its phases.
        let location = match self
            .resolved_imports
            .get(referrer)
            .and_then(|imports| imports.get(specifier))
        {
            Some(location) => std::rc::Rc::clone(location),
            None => {
                let Some(location) = self.import_location(referrer, specifier, from_require)? else {
                    return Ok(None);
                };
                let location = std::rc::Rc::new(location);
                self.resolved_imports
                    .entry(referrer.into())
                    .or_default()
                    .insert(specifier.into(), std::rc::Rc::clone(&location));
                location
            }
        };
        let (path, name) = (location.path.clone(), location.name.clone());
        let bytes = std::fs::read(&path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => match referrer_location(referrer) {
                Ok((_, referrer_path)) => esm_errors::module_not_found(&path, &referrer_path),
                Err(error) => error,
            },
            _ => format!("module {}: {error}", path.display()).into(),
        })?;
        if from_require {
            self.esm_required.insert(path.clone());
        }
        if let Some(state) = self.shared_state.borrow_mut().hmr.as_mut() {
            match referrer_location(referrer) {
                Ok((_, importer)) => state.record_dependency(&importer, &path, Some(specifier)),
                Err(_) => state.record_module(&path),
            }
            state.record_source_name(&path, &name);
        }
        self.module_source(&path, name, bytes).map(Some)
    }

    /// The module `name` compiles from `path`'s `bytes`: its text, or the facade over a
    /// CommonJS, JSON or WebAssembly file.
    pub(crate) fn module_source(
        &mut self, path: &std::path::Path, name: String, bytes: Vec<u8>,
    ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
        // A binary whose program makes no code reads no module's source (`enable_dynamic_source`).
        match source_route(|routes| routes.module_source) {
            Some(module_source) => module_source(self, path, name, bytes),
            None => Err(format!("module {} cannot load: this executable compiles no source", path.display()).into()),
        }
    }

    fn module_source_text(
        &mut self, path: &std::path::Path, name: String, bytes: Vec<u8>,
    ) -> Result<quench_runtime::ModuleSource, quench_runtime::ModuleLoadError> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if extension == "wasm" {
            self.record_module_bytes(path, quench_runtime::SourceKind::Module, &bytes).map_err(|error| error.to_string())?;
            // Node's `wasm` format: the module record is a facade over the instance.
            let source = esm_wasm::facade(&name, path, &bytes)?;
            return Ok(quench_runtime::ModuleSource::text(name, source));
        }
        // Detection-first on purpose: a CommonJS file's module source is a facade over
        // `require`, so its goal is needed before anything is compiled (compile-first would
        // change the graph's shape: live ES bindings vs the facade). This costs one parse of
        // the file beyond the loader's own compile; the loader's compile is single-parse.
        let kind = if extension == "json" { quench_runtime::SourceKind::Script }
            else { commonjs::source_kind_of_real_bytes(path, &bytes)? };
        self.record_module_bytes(path, kind, &bytes).map_err(|error| error.to_string())?;
        let source = if extension == "json" {
            commonjs::source_text(&bytes).into_owned()
        } else if kind == quench_runtime::SourceKind::Module {
            let source = String::from_utf8(bytes)
                .map_err(|error| format!("module {} is not UTF-8: {error}", path.display()))?;
            if TypeScriptFile::of_extension(extension).is_some_and(TypeScriptFile::loads_as_module) {
                crate::host::ts_checker::prepare(path, &source, 0..source.len(), 0);
            }
            source
        } else {
            self.record_module_resolution(path, &path.to_string_lossy(), path)?;
            let filename = serde_json::to_string(&path.to_string_lossy())
                .map_err(|error| error.to_string())?;
            let mut source = format!(
                "import {{ createRequire as __quenchCreateRequire }} from 'node:module';\nconst __quenchRequire = __quenchCreateRequire({filename});\nconst __quenchModule = __quenchRequire({filename});\nexport default __quenchModule;\n"
            );
            source.push_str("export { __quenchModule as 'module.exports' };\n");
            for (index, export) in
                commonjs_exports::names(path, &commonjs::source_text(&bytes))
                    .into_iter()
                    .enumerate()
            {
                let local = format!("__quenchExport{index}");
                source.push_str("const ");
                source.push_str(&local);
                source.push_str(" = __quenchModule[");
                source.push_str(
                    &serde_json::to_string(&export).map_err(|error| error.to_string())?,
                );
                source.push_str("];\n");
                source.push_str("export { ");
                source.push_str(&local);
                source.push_str(" as ");
                source.push_str(
                    &serde_json::to_string(&export).map_err(|error| error.to_string())?,
                );
                source.push_str(" };\n");
            }
            source
        };
        // Node exposes no module's bytes: it rejects `type: "bytes"` and has source-phase
        // objects only for WebAssembly. So a CommonJS or JSON interop wrapper keeps only the
        // text it compiles, never the file it wraps.
        Ok(quench_runtime::ModuleSource::text(name, source).with_typescript(
            kind == quench_runtime::SourceKind::Module && TypeScriptFile::of_extension(extension).is_some_and(TypeScriptFile::loads_as_module),
        ))
    }
}

/// Where an import loads from (`NodeHost::import_location`).
pub(crate) struct ImportLocation {
    path: std::path::PathBuf,
    name: String,
}

/// An import referrer's file URL, when it is one, and its path: Node resolves filesystem
/// specifiers as URLs before accessing a file.
pub(crate) fn referrer_location(
    referrer: &str,
) -> Result<(Option<url::Url>, std::path::PathBuf), quench_runtime::ModuleLoadError> {
    let Some(url) = referrer
        .starts_with("file:")
        .then(|| url::Url::parse(referrer))
        .transpose()
        .map_err(|error| error.to_string())?
    else {
        return Ok((None, std::path::PathBuf::from(referrer)));
    };
    let path = url
        .to_file_path()
        .map_err(|_| "invalid file URL referrer".to_owned())?;
    Ok((Some(url), path))
}

impl NodeHost {
    /// Where an import of `specifier` from `referrer` loads from: the file and the module's
    /// name, which keeps a file URL's query and fragment.
    fn import_location(
        &mut self,
        referrer: &str,
        specifier: &str,
        from_require: bool,
    ) -> Result<Option<ImportLocation>, quench_runtime::ModuleLoadError> {
        use std::path::Path;

        // Node resolves filesystem specifiers as URLs before accessing a file.
        // The URL suffix belongs to module identity, never to the disk path.
        let (referrer_url, referrer_path) = referrer_location(referrer)?;
        // Eval and stdin scripts have synthetic names (`[eval1]`, `<stdin>`); Node resolves
        // their imports from the guest `process.cwd()`.
        let referrer_path = if referrer_url.is_none() && (referrer.starts_with('<') || referrer.starts_with('[')) {
            let cwd = self.shared_state.borrow().cwd.clone();
            cwd.query_path().map_err(|error| error.to_string())?.join(referrer)
        } else {
            referrer_path
        };
        let base = referrer_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        let file_url = if specifier
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file:"))
        {
            Some(url::Url::parse(specifier).map_err(|error| error.to_string())?)
        } else if specifier.starts_with("./")
            || specifier.starts_with("../")
            || Path::new(specifier).is_absolute()
        {
            let base_url = match referrer_url {
                Some(url) => url,
                None => {
                    let absolute = if referrer_path.is_absolute() {
                        referrer_path.clone()
                    } else {
                        std::env::current_dir()
                            .map_err(|error| error.to_string())?
                            .join(&referrer_path)
                    };
                    url::Url::from_file_path(absolute)
                        .map_err(|_| "invalid file module referrer".to_owned())?
                }
            };
            Some(
                base_url
                    .join(specifier)
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        let path = if let Some(url) = &file_url {
            let encoded = url.path().to_ascii_lowercase();
            if encoded.contains("%2f") || (cfg!(windows) && encoded.contains("%5c")) {
                return Err("File URL path must not include encoded path separators".into());
            }
            Some(
                url.to_file_path()
                    .map_err(|_| "invalid file module URL".to_owned())?,
            )
        } else {
            commonjs::exact_file_path(&base, specifier)
        };
        let path = match path {
            Some(path) => path,
            None => {
                let resolved = with_import_resolver(|resolver| {
                    match commonjs::resolve_kept(resolver, |resolver| resolver.resolve(&base, specifier)) {
                        Ok(resolution) => Ok(Some(resolution.full_path())),
                        Err(oxc_resolver::ResolveError::Specifier(_)) => Ok(None),
                        Err(error) => Err(esm_errors::unresolved(resolver, error, specifier, &base, &referrer_path)),
                    }
                })?;
                let Some(path) = resolved else {
                    return Ok(None);
                };
                path
            }
        };
        let path = self.real_path(path);
        if path.is_dir() {
            let mut message = format!(
                "Directory import '{}' is not supported resolving ES modules imported from {referrer}",
                path.display()
            );
            if let Some(suggestion) = esm_directory_import_suggestion(&path) {
                message.push_str(&format!("\nDid you mean to import \"{suggestion}\"?"));
            }
            return Err(quench_runtime::ModuleLoadError::new(
                quench_runtime::ModuleLoadErrorKind::Error,
                "ERR_UNSUPPORTED_DIR_IMPORT",
                message,
            ));
        }
        if let Some(error) = esm_errors::unloadable(&path, from_require, self.esm_required.contains(&path)) {
            return Err(error);
        }
        let name = if let Some(original) = file_url.as_ref().filter(|url| {
            url.query().is_some_and(|value| !value.is_empty())
                || url.fragment().is_some_and(|value| !value.is_empty())
        }) {
            let mut canonical = url::Url::from_file_path(&path)
                .map_err(|_| "invalid canonical module path".to_owned())?;
            canonical.set_query(original.query().filter(|value| !value.is_empty()));
            canonical.set_fragment(original.fragment().filter(|value| !value.is_empty()));
            canonical.to_string()
        } else {
            path.to_string_lossy().into_owned()
        };
        Ok(Some(ImportLocation { path, name }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn operation_names_are_unique() {
        let mut names = std::collections::HashSet::new();
        let host = super::NodeHost::new(Vec::new());
        assert_eq!(super::OPERATION_DESCRIPTORS.len(), super::OPERATION_CALLBACKS.len());
        for (index, binding) in super::OPERATION_DESCRIPTORS.iter().enumerate() {
            let callback = quench_runtime::Host::function_callback(&host, index).expect("every operation is linked");
            assert!(std::ptr::fn_addr_eq(super::OPERATION_CALLBACKS[index], callback));
            assert_eq!(super::OPERATION_CALLBACK_PATHS.len(), super::OPERATION_CALLBACKS.len());
            assert_eq!(quench_runtime::Host::function_descriptor(&host, index), Some(*binding));
            assert!(names.insert(binding.name), "Node operation {} is registered twice", binding.name);
            assert_eq!(super::static_operation(binding.name), quench_runtime::HostFunctionId(index as u32));
        }
        for index in [super::OPERATION_DESCRIPTORS.len(), usize::MAX] {
            assert!(quench_runtime::Host::function_descriptor(&host, index).is_none());
            assert!(quench_runtime::Host::function_callback(&host, index).is_none());
            assert!(!quench_runtime::Host::host_function_runs_beside_activations(&host, index));
        }
        const FIRST: quench_runtime::HostFunctionId = crate::host::shared_vm::static_operation("streamConstant");
        assert_eq!(FIRST, quench_runtime::HostFunctionId(0));
    }
}
