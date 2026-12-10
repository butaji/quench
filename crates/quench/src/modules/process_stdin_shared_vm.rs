//! Lazily created stdin and nonblocking host-loop admission of OS input.
#[cfg(unix)]
mod platform {
    use crate::host::NodeHost;
    use crate::modules::js::node_state;
    use quench_runtime::{NativeContext, RootId, RootedError, Runtime, Value};

    const STDIN_FD: libc::c_int = 0;
    use crate::modules::tty_shared_vm::READ_CHUNK_BYTES;

    #[derive(Default)]
    enum Stdin {
        #[default]
        Idle,
        Wanted,
        InFlight(std::io::Result<Vec<u8>>),
        Ended,
    }

    #[derive(Default)]
    pub(crate) struct State {
        stream: Option<RootId>,
        pump: Option<RootId>,
        phase: Stdin,
        referenced: bool,
    }

    impl State {
        /// A snapshot keeps the stream and whether a read is wanted, but nothing read: a
        /// startup snapshot is taken before anything reads stdin, and a build-time evaluation
        /// stops where the event loop would first wait for it (`aot::prefix::reach_wait`).
        pub(crate) fn write_snapshot(
            &self,
            writer: &mut quench_runtime::SnapshotWriter<'_>,
        ) -> Result<(), String> {
            use crate::host::startup_snapshot::HostSnap;
            let Self {
                stream,
                pump,
                phase,
                referenced,
            } = self;
            crate::host::startup_snapshot::require_quiescent(
                matches!(phase, Stdin::Idle | Stdin::Wanted),
                "stdin input",
            )?;
            stream.write(writer)?;
            pump.write(writer)?;
            matches!(phase, Stdin::Wanted).write(writer)?;
            referenced.write(writer)
        }
        pub(crate) fn read_snapshot(
            &mut self,
            reader: &mut quench_runtime::SnapshotReader<'_, '_>,
        ) -> Result<(), String> {
            use crate::host::startup_snapshot::HostSnap;
            self.stream = HostSnap::read(reader)?;
            self.pump = HostSnap::read(reader)?;
            let requested: bool = HostSnap::read(reader)?;
            self.phase = if requested {
                Stdin::Wanted
            } else {
                Stdin::Idle
            };
            self.referenced = HostSnap::read(reader)?;
            Ok(())
        }
    }

    pub(crate) fn install(
        context: &mut NativeContext<'_>,
        process: RootId,
    ) -> Result<(), RootedError> {
        let open = context.host_function_named_with_data(
            crate::host::shared_vm::operation!("processOpenStdin"),
            "openStdin",
            process,
        )?;
        set(context, process, "openStdin", open)?;
        let getter = context.host_function(crate::host::shared_vm::operation!("processStdin"))?;
        let global = context.global_root()?;
        let key = context.string_rooted("Object");
        let object = context.get_property_rooted(global, key)?;
        let key = context.string_rooted("defineProperty");
        let define = context.get_property_rooted(object, key)?;
        let descriptor = context.object_rooted()?;
        set(context, descriptor, "get", getter)?;
        let yes = context.boolean(true);
        set(context, descriptor, "configurable", yes)?;
        set(context, descriptor, "enumerable", yes)?;
        let key = context.string_rooted("stdin");
        context.call_rooted(define, object, &[process, key, descriptor])?;
        Ok(())
    }

    pub(crate) fn open(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        let process = context.host_function_data()?;
        let key = context.string_rooted("stdin");
        let stream = context.get_property_rooted(process, key)?;
        let key = context.string_rooted("resume");
        let resume = context.get_property_rooted(stream, key)?;
        context.call_rooted(resume, stream, &[])?;
        let key = context.string_rooted("stdin");
        context.get_property_rooted(process, key)
    }

    pub(crate) fn get(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        let state = node_state(context);
        if let Some(stream) = state.borrow().stdin.stream {
            return Ok(stream);
        }
        let stream = stdin_stream(context)?;
        let pump = context.host_function_with_data(
            crate::host::shared_vm::operation!("processStdinPump"),
            stream,
        )?;
        let stream = context.retain(stream)?;
        let pump = context.retain(pump)?;
        state.borrow_mut().stdin = State {
            stream: Some(stream),
            pump: Some(pump),
            referenced: true,
            ..State::default()
        };
        Ok(stream)
    }

    /// The `Readable` over descriptor 0, with its pause and ref/unref overridden.
    fn stdin_stream(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
        let module = crate::host::shared_vm::commonjs::stream_module(context)?;
        let key = context.string_rooted("Readable");
        let readable = context.get_property_rooted(module, key)?;
        let options = context.object_rooted()?;
        let read = context.host_function(crate::host::shared_vm::operation!("processStdinRead"))?;
        set(context, options, "read", read)?;
        let destroy =
            context.host_function(crate::host::shared_vm::operation!("processStdinDestroy"))?;
        set(context, options, "destroy", destroy)?;
        let stream = context.construct_rooted(readable, readable, &[options])?;
        let fd = context.number(f64::from(STDIN_FD));
        set(context, stream, "fd", fd)?;
        let key = context.string_rooted("pause");
        let pause = context.get_property_rooted(stream, key)?;
        let pause = context.host_function_with_data(
            crate::host::shared_vm::operation!("processStdinPause"),
            pause,
        )?;
        set(context, stream, "pause", pause)?;
        for (name, reference) in [("ref", true), ("unref", false)] {
            let data = context.boolean(reference);
            let function = context.host_function_with_data(
                crate::host::shared_vm::operation!("processStdinRef"),
                data,
            )?;
            set(context, stream, name, function)?;
        }
        Ok(stream)
    }

    pub(crate) fn read(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        {
            let shared = node_state(context);
            let mut state = shared.borrow_mut();
            if matches!(state.stdin.phase, Stdin::Idle) {
                state.stdin.phase = Stdin::Wanted;
            }
        }
        // A build-time evaluation saves the run at its wait for this read (`aot::prefix`): the
        // Buffer constructor every chunk is delivered through is built now, into the saved
        // runtime, not on the image's first chunk.
        if crate::aot::prefix::armed() {
            crate::host::shared_vm::commonjs::buffer_module(context)?;
        }
        Ok(context.undefined())
    }

    pub(crate) fn pause(
        context: &mut NativeContext<'_>,
        receiver: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        {
            let shared = node_state(context);
            let mut state = shared.borrow_mut();
            if matches!(state.stdin.phase, Stdin::Wanted) {
                state.stdin.phase = Stdin::Idle;
            }
        }
        let operation = context.host_function_data()?;
        context.call_rooted(operation, receiver, args)
    }

    pub(crate) fn reference(
        context: &mut NativeContext<'_>,
        receiver: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        let data = context.host_function_data()?;
        let referenced = context.truthy_rooted(data)?;
        node_state(context).borrow_mut().stdin.referenced = referenced;
        Ok(receiver)
    }

    pub(crate) fn destroy(
        context: &mut NativeContext<'_>,
        _: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        {
            let shared = node_state(context);
            let mut state = shared.borrow_mut();
            state.stdin.phase = Stdin::Ended;
        }
        let undefined = context.undefined();
        let error = args.first().copied().unwrap_or(undefined);
        if let Some(callback) = args.get(1).copied() {
            context.call_rooted(callback, undefined, &[error])?;
        }
        Ok(undefined)
    }

    pub(crate) fn has_work(state: &State) -> bool {
        matches!(state.phase, Stdin::Wanted) && state.referenced
    }

    /// Whether stdin is readable now, without blocking; an interrupted poll is not readable.
    fn stdin_ready() -> Result<bool, String> {
        let mut descriptor = libc::pollfd {
            fd: STDIN_FD,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut descriptor, 1, 0) };
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                return Ok(false);
            }
            return Err(error.to_string());
        }
        Ok(ready != 0)
    }

    /// One read into spare capacity, after a readiness notification. `None` when the
    /// descriptor would block. Zeroing the whole chunk first costs more than a typical read.
    fn read_stdin_chunk() -> Option<std::io::Result<Vec<u8>>> {
        let mut bytes = Vec::<u8>::with_capacity(READ_CHUNK_BYTES);
        loop {
            // SAFETY: `read` writes at most `READ_CHUNK_BYTES` into the vector's spare capacity.
            let length =
                unsafe { libc::read(STDIN_FD, bytes.as_mut_ptr().cast(), READ_CHUNK_BYTES) };
            if length >= 0 {
                // SAFETY: `read` initialized the first `length` bytes.
                unsafe { bytes.set_len(length as usize) };
                bytes.shrink_to_fit();
                return Some(Ok(bytes));
            }
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if error.kind() == std::io::ErrorKind::WouldBlock {
                return None;
            }
            return Some(Err(error));
        }
    }

    pub(crate) fn poll(runtime: &mut Runtime<NodeHost>) -> Result<bool, String> {
        let state = runtime.host_mut().shared_state();
        let callback = {
            let state = state.borrow();
            if !matches!(state.stdin.phase, Stdin::Wanted) {
                return Ok(false);
            }
            state.stdin.pump
        };
        let Some(callback) = callback else {
            return Ok(false);
        };
        if !stdin_ready()? {
            return Ok(false);
        }
        // One queued read per readiness notification. Callbacks and errors are
        // routed by the same checkpoint authority as timers and network callbacks.
        let Some(pending) = read_stdin_chunk() else {
            return Ok(false);
        };
        state.borrow_mut().stdin.phase = Stdin::InFlight(pending);
        let callback = runtime.root(
            runtime
                .rooted_value(callback)
                .ok_or("stdin pump root missing")?,
        );
        let receiver = runtime.root(Value::UNDEFINED);
        state.borrow_mut().scheduler.queue_shared_next_tick(
            crate::modules::shared_event_loop::SharedCallback {
                execution: None,
                callback,
                receiver,
                args: Vec::new(),
            },
        );
        Ok(true)
    }

    fn take_in_flight(
        context: &mut NativeContext<'_>,
    ) -> Result<std::io::Result<Vec<u8>>, RootedError> {
        let shared = node_state(context);
        let mut state = shared.borrow_mut();
        match std::mem::replace(&mut state.stdin.phase, Stdin::Idle) {
            Stdin::InFlight(pending) => Ok(pending),
            other => {
                state.stdin.phase = other;
                Err(RootedError::host("stdin completion has no pending input"))
            }
        }
    }

    pub(crate) fn pump(
        context: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        let stream = context.host_function_data()?;
        let key = context.string_rooted("destroyed");
        let destroyed = context.get_property_rooted(stream, key)?;
        if context.truthy_rooted(destroyed)? {
            node_state(context).borrow_mut().stdin.phase = Stdin::Ended;
            return Ok(context.undefined());
        }
        let pending = take_in_flight(context)?;
        match pending {
            Ok(bytes) => {
                let value = chunk_value(context, bytes)?;
                let key = context.string_rooted("push");
                let push = context.get_property_rooted(stream, key)?;
                context.call_rooted(push, stream, &[value])?;
            }
            Err(error) => {
                node_state(context).borrow_mut().stdin.phase = Stdin::Ended;
                destroy_with_read_error(context, stream, &error)?;
            }
        }
        Ok(context.undefined())
    }

    /// The bytes as the chunk pushed downstream; an empty read is end of input (`null`).
    fn chunk_value(context: &mut NativeContext<'_>, bytes: Vec<u8>) -> Result<RootId, RootedError> {
        if bytes.is_empty() {
            node_state(context).borrow_mut().stdin.phase = Stdin::Ended;
            return Ok(context.null());
        }
        // One copy of the bytes, in a Uint8Array's store, which `Buffer.from(arrayBuffer)`
        // shares: no array of numbers, one element per byte.
        let view = context.uint8_array_from_rooted(bytes)?;
        let key = context.string_rooted("buffer");
        let store = context.get_property_rooted(view, key)?;
        let buffer = crate::host::shared_vm::commonjs::buffer_module(context)?;
        let key = context.string_rooted("Buffer");
        let buffer = context.get_property_rooted(buffer, key)?;
        let key = context.string_rooted("from");
        let from = context.get_property_rooted(buffer, key)?;
        context.call_rooted(from, buffer, &[store])
    }

    /// A failed read destroys the stream with a `read <code>` error carrying the errno.
    fn destroy_with_read_error(
        context: &mut NativeContext<'_>,
        stream: RootId,
        error: &std::io::Error,
    ) -> Result<(), RootedError> {
        let code = error.raw_os_error().map(|errno| {
            super::super::util_system_error_shared_vm::system_error_name(-f64::from(errno))
        });
        let message = code
            .as_ref()
            .map_or_else(|| error.to_string(), |code| format!("read {code}"));
        let exception = context.error_rooted(&message)?;
        if let Some(code) = code {
            let value = context.string_rooted(&code);
            set(context, exception, "code", value)?;
            let value = context.number(-f64::from(error.raw_os_error().unwrap()));
            set(context, exception, "errno", value)?;
            let value = context.string_rooted("read");
            set(context, exception, "syscall", value)?;
        }
        let key = context.string_rooted("destroy");
        let destroy = context.get_property_rooted(stream, key)?;
        context.call_rooted(destroy, stream, &[exception])?;
        Ok(())
    }

    fn set(
        context: &mut NativeContext<'_>,
        object: RootId,
        name: &str,
        value: RootId,
    ) -> Result<(), RootedError> {
        let key = context.string_rooted(name);
        if context.set_property_rooted(object, key, value, object)? {
            Ok(())
        } else {
            Err(RootedError::host(format!("cannot install stdin {name}")))
        }
    }
}
#[cfg(unix)]
pub(crate) use platform::*;

#[cfg(not(unix))]
mod platform {
    use crate::host::NodeHost;
    use quench_runtime::{NativeContext, RootId, RootedError, Runtime};
    #[derive(Default)]
    pub(crate) struct State;
    impl State {
        pub(crate) fn write_snapshot(
            &self,
            _: &mut quench_runtime::SnapshotWriter<'_>,
        ) -> Result<(), String> {
            Ok(())
        }
        pub(crate) fn read_snapshot(
            &mut self,
            _: &mut quench_runtime::SnapshotReader<'_, '_>,
        ) -> Result<(), String> {
            Ok(())
        }
    }
    pub(crate) fn install(_: &mut NativeContext<'_>, _: RootId) -> Result<(), RootedError> {
        Ok(())
    }
    pub(crate) fn has_work(_: &State) -> bool {
        false
    }
    pub(crate) fn poll(_: &mut Runtime<NodeHost>) -> Result<bool, String> {
        Ok(false)
    }
    pub(crate) fn unsupported(
        _: &mut NativeContext<'_>,
        _: RootId,
        _: &[RootId],
    ) -> Result<RootId, RootedError> {
        Err(RootedError::host(
            "native stdin polling is unavailable on this platform",
        ))
    }
    pub(crate) use unsupported as open;
    pub(crate) use unsupported as get;
    pub(crate) use unsupported as read;
    pub(crate) use unsupported as pause;
    pub(crate) use unsupported as reference;
    pub(crate) use unsupported as pump;
    pub(crate) use unsupported as destroy;
}
#[cfg(not(unix))]
pub(crate) use platform::*;
