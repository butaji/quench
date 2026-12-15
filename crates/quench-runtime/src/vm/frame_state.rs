//! Frames: the frame record, its Wasm register window, and the capture caches of its closures.

use super::*;
use crate::bytecode::Function;

/// A native's callback prepared for a loop of calls (`Vm::with_prepared_callback`): the
/// callee and receiver every call passes, and how its calls run (`CallbackProof`).
pub(crate) struct PreparedCallback {
    pub(in crate::vm) callee: Value,
    pub(in crate::vm) this: Value,
    pub(in crate::vm) proof: CallbackProof,
}

/// The life of a prepared callback's proof, one transition per loop: its first call runs as
/// `call_value` runs it, so a loop of one call pays for no proof; the second proves what
/// the loop's calls share once, in the lane that called the native (`Lane`) or not at all
/// (`General`), and every later call reads that proof. Held in place for one loop, so the
/// lane proof's size costs no allocation.
#[allow(clippy::large_enum_variant)]
pub(in crate::vm) enum CallbackProof {
    First,
    Second,
    /// The lane proof, and the call roots from `roots` on that keep the callee, the receiver
    /// and, in the `PREPARED_ARGUMENT_ROOTS` after them, each call's arguments.
    Lane {
        roots: usize,
        lane: engine_types::PreparedLaneCallback,
    },
    General,
}

#[quench_macros::test_visible]
#[derive(Clone)]
pub struct Frame {
    // Actual callable identity is distinct from the code ID and captured environment.
    pub context: CallContext,
    /// Leading actual arguments that legacy `f.arguments` reflects live from the parameter
    /// storage; `original_arguments` holds the arguments after them.
    pub(in crate::vm) reflected_parameters: u16,
    pub original_arguments: Vec<Value>,
    pub program: ProgramId,
    pub function: u32,
    pub pc: usize,
    /// Whether pc is a saved continuation after a call rather than the executing operation.
    pub pc_is_resume: bool,
    /// Skip one function-entry tier attempt after a native continuation stopped
    /// on an already-executed backedge to PC zero.
    pub js_jit_skip_entry_once: bool,
    pub(in crate::vm) source_field: Option<(usize, crate::bytecode::FieldPart)>,
    // The current operation's lexical projection, independent of the PC
    // published for GC roots or saved as the continuation after a call.
    pub(in crate::vm) binding_site_pc: Option<u32>,
    pub env: Value,
    pub this: Value,
    pub locals: Vec<Value>,
    pub(in crate::vm) dynamic_bindings: Vec<(Atom, Value)>,
    pub captured: bool,
    pub registers: register_file::RegisterFile,
    pub(in crate::vm) capture_cache: CaptureCache,
    /// How many leading register slots hold values, whatever the current length: below it a
    /// root-mapped activation can take the file without rewriting it.
    pub(in crate::vm) initialized_registers: usize,
    pub active_iterators: Vec<ActiveIterator>,
    // Empty while active; owns the transferred scope stack while detached.
    pub with_objects: Vec<Value>,
    pub with_base: usize,
    /// Opt-in interpreter time for a synchronous JIT-diagnostic activation.
    /// Excludes compile work, native execution, suspended and exceptional exits.
    pub js_jit_interpreter_started: Option<std::time::Instant>,
    /// The frame pushed its own `this` binding with a live value. Only `super()` rebinds
    /// `this`, and only in derived constructors, whose binding starts deleted; so for these
    /// frames `this` is authoritative and the binding lookup can be skipped.
    pub fixed_this: bool,
    /// The region records the activation's region begins at (`Vm::enter_region`): what its return frees above.
    pub(in crate::vm) region_base: crate::vm::placements::RegionMark,
}

/// A frame's innermost capture slots, valid for `env` until the next collection, which clears
/// every one (`Vm::forget_capture_walks`, `Vm::cached_direct_capture`).
#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub(crate) struct CaptureCache {
    pub(in crate::vm) env: Value,
    /// Whether `env` is the frame's own environment, which the walk steps past; a
    /// pooled frame can later run a closure whose parent is that same environment.
    pub(in crate::vm) captured: bool,
    /// The run of the environment's slots (`EnvironmentRuns`), or `None` for no walk's end.
    pub(in crate::vm) slots: Option<crate::heap::EnvironmentRun>,
    /// The program of a root environment, whose projected slots are read elsewhere
    /// (`owned_capture`); `None` for a function's environment.
    pub(in crate::vm) root: Option<Option<u32>>,
}

impl CaptureCache {
    pub(in crate::vm) const EMPTY: Self = Self {
        env: Value::NULL,
        captured: false,
        slots: None,
        root: None,
    };
}

impl Default for CaptureCache {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// Capture walks `Vm::walked_capture_slots` remembers, by start environment and depth: enough
/// for the closures of a few nested scopes reading their outer bindings in turn.
pub(in crate::vm) const CAPTURE_WALKS: usize = 64;

/// Closure templates `Vm::closure_in_realm` remembers, one per function id modulo the count:
/// the nested functions a closure-heavy region makes again on each call of its parent. A
/// conflict overwrites the entry, which costs the displaced function's next closure the
/// lookups the template saves (about 1.6K Ir) and a template recorded again. At 64 the
/// TypeScript compiler's closures took that path 882K times in one run.
pub(in crate::vm) const CLOSURE_TEMPLATES: usize = 1024;

const _: () = assert!(CLOSURE_TEMPLATES.is_power_of_two());

const _: () = assert!(CAPTURE_WALKS.is_power_of_two());

/// The entries a `LazyTable` answers with before its first write, shared by every VM that never
/// fills it.
/// A remembered capture walk: `depth` layers out from `cache.env`, as `CaptureCache` holds
/// the innermost one.
#[quench_macros::test_visible]
#[derive(Clone, Copy, Default)]
pub(crate) struct CaptureWalk {
    pub(in crate::vm) depth: u16,
    pub(in crate::vm) cache: CaptureCache,
}

impl CaptureWalk {
    pub(in crate::vm) const EMPTY: Self = Self {
        depth: 0,
        cache: CaptureCache::EMPTY,
    };
}

impl Frame {
    pub(in crate::vm) fn source_instruction_pc(&self) -> usize {
        if self.pc_is_resume {
            self.pc.saturating_sub(1)
        } else {
            self.pc
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn empty(program: ProgramId, with_base: usize, region_base: crate::vm::placements::RegionMark) -> Self {
        Self {
            context: CallContext::Internal,
            reflected_parameters: 0,
            original_arguments: vec![],
            program,
            function: 0,
            pc: 0,
            pc_is_resume: true,
            js_jit_skip_entry_once: false,
            source_field: None,
            binding_site_pc: None,
            env: Value::NULL,
            this: Value::UNDEFINED,
            locals: vec![],
            dynamic_bindings: vec![],
            captured: false,
            registers: register_file::RegisterFile::new(),
            initialized_registers: 0,
            capture_cache: CaptureCache::default(),
            active_iterators: vec![],
            with_objects: Vec::new(),
            with_base,
            js_jit_interpreter_started: None,
            fixed_this: false,
            region_base,
        }
    }

    /// A Wasm activation's registers: the parameters where the function
    /// keeps them, every other register its default, each written once.
    #[inline(always)]
    pub(in crate::vm) fn prepare_wasm_registers(
        &mut self,
        function: &crate::bytecode::Function,
        arguments: &[Value],
    ) {
        self.js_jit_skip_entry_once = false;
        let initial = function.initial_register.value();
        let count = usize::from(function.registers);
        let (base, parameters) = wasm_parameter_window(function, arguments);
        assert!(
            base + parameters.len() <= count,
            "parameters fit the register file"
        );
        self.registers.clear();
        self.registers.reserve(count);
        self.write_wasm_registers(initial, count, base, parameters);
        self.initialized_registers = self.initialized_registers.max(count);
    }

    /// Writes a Wasm activation's `count` registers into the reserved buffer: `initial` outside
    /// the parameter window `base..base + parameters.len()`, and the parameters inside it.
    #[inline]
    pub(in crate::vm) fn write_wasm_registers(
        &mut self,
        initial: Value,
        count: usize,
        base: usize,
        parameters: &[Value],
    ) {
        let registers = self.registers.as_mut_ptr();
        let window_end = base + parameters.len();
        // SAFETY: capacity holds `count` values; every slot below `count` is
        // written before the length covers it. The fills cover only the slots
        // outside the parameter window, which the copy below writes.
        unsafe {
            for index in 0..base {
                registers.add(index).write(initial);
            }
            // A few values: an inline copy, not a library call.
            for (offset, value) in parameters.iter().enumerate() {
                registers.add(base + offset).write(*value);
            }
            for index in window_end..count {
                registers.add(index).write(initial);
            }
            self.registers.set_len(count);
        }
    }

    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn prepare_registers(
        &mut self,
        count: u16,
        initial: crate::bytecode::InitialRegister,
    ) {
        self.registers.clear();
        self.registers.resize(usize::from(count), initial.value());
        self.initialized_registers = self.initialized_registers.max(usize::from(count));
    }

    /// Gives a generator or async activation's register file room for the environment window
    /// its lane resumes lay after the registers (`open_environment_window`) in one allocation,
    /// not a reallocation at its first resume.
    #[inline(always)]
    pub(in crate::vm) fn reserve_suspension_window(
        &mut self,
        function: &crate::bytecode::Function,
    ) {
        if function.is_generator || function.is_async {
            self.registers.clear();
            self.registers.reserve(
                usize::from(function.registers)
                    + usize::from(engine_types::WINDOW_LOCALS)
                    + usize::from(function.locals),
            );
        }
    }

    /// Sizes the register file for `function`. Compiled code writes every register before
    /// reading it, so stale values from a pooled frame are unobservable to the program; they
    /// matter only to a collector that scans the whole file. A function with a liveness root
    /// map is scanned through it, so only functions without one, and generator or async
    /// activations whose suspended registers are scanned whole, are cleared.
    /// A body whose registers start at a value other than `undefined` (Wasm's i32 zero) relies
    /// on that fill, so it is always cleared.
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn prepare_registers_for(&mut self, function: &crate::bytecode::Function) {
        self.js_jit_skip_entry_once = false;
        let register_count = usize::from(function.registers);
        if !function.register_roots.covered()
            || function.is_generator
            || function.is_async
            || function.initial_register != crate::bytecode::InitialRegister::Undefined
        {
            self.reserve_suspension_window(function);
            self.prepare_registers(function.registers, function.initial_register);
        } else {
            if register_count <= self.initialized_registers {
                // SAFETY: the first `initialized_registers` slots of this buffer hold values
                // (`Value` has no destructor, and shortening the file kept them in place).
                unsafe { self.registers.set_len(register_count) };
            } else {
                self.registers.resize(register_count, Value::UNDEFINED);
                self.initialized_registers = register_count;
            }
            if let Some(register) = function.undefined_register {
                // Validation bounds the register by the function's register count.
                self.registers[usize::from(register)] = Value::UNDEFINED;
            }
        }
    }

    /// Makes the file `registers`, a suspending activation's whole register window, sized as
    /// `prepare_registers_for` sizes it for `function` with every slot then the window's: one
    /// copy, not a fill the copy overwrites.
    #[inline(always)]
    pub(in crate::vm) fn adopt_registers(
        &mut self,
        function: &crate::bytecode::Function,
        registers: &[Value],
    ) {
        debug_assert_eq!(registers.len(), usize::from(function.registers));
        self.js_jit_skip_entry_once = false;
        self.reserve_suspension_window(function);
        self.registers.clear();
        self.registers.extend_from_slice(registers);
        self.initialized_registers = self.initialized_registers.max(registers.len());
    }

    /// Makes `locals` `count` undefined values. A pooled frame usually has the capacity already,
    /// so this is one capacity check and the stores.
    #[inline(always)]
    pub(in crate::vm) fn reset_locals_undefined(&mut self, count: usize) {
        self.locals.clear();
        self.locals.resize(count, Value::UNDEFINED);
    }

    /// `place_parameters` for a plain activation, the in-place case of it: its locals already
    /// start undefined, so none is cleared, and its promoted entries, ordered by local, begin
    /// with every parameter, so validation places promoted entry `i` in register `i` and
    /// parameter `k` (for `k` below the promoted count) is written once to register `k`.
    /// Plain functions take no rest parameter and keep no parameter registers, so the general
    /// rules reduce to this copy.
    #[inline(always)]
    pub(in crate::vm) fn place_plain_parameters(
        &mut self,
        function: &crate::bytecode::Function,
        args: &[Value],
    ) {
        debug_assert_eq!(self.registers.len(), usize::from(function.registers));
        debug_assert!(
            function
                .local_registers
                .iter()
                .enumerate()
                .all(|(index, entry)| usize::from(entry.register) == index)
        );
        let promoted = function.local_registers.len();
        let supplied = usize::from(function.params).min(args.len());
        let registers = self.registers.as_mut_ptr();
        // SAFETY: residual validation bounds every promoted register, hence `promoted`, by
        // the register count the file was sized to, and `supplied` by `args.len()`.
        unsafe {
            for index in 0..supplied {
                *registers.add(index) = *args.get_unchecked(index);
            }
            for index in supplied..promoted {
                *registers.add(index) = Value::UNDEFINED;
            }
        }
    }

    /// Places a general activation's parameters and promoted locals, each register written once.
    /// Parameter `k` lives in its promoted register when it has one, else in register
    /// `parameter_registers + k` when the body keeps its parameters in registers, else in its
    /// local, which `bind_activation_arguments` filled. Its value is `args[k]`, or `undefined`
    /// past the arguments; a promoted rest parameter takes the array its local holds instead. A
    /// promoted parameter's local is cleared, and every other promoted local starts `undefined`.
    /// A body has either `parameter_registers` or `local_registers`, never both: a wasm body
    /// keeps its parameters in registers and promotes nothing, and a compiled body has no
    /// parameter registers.
    pub(super) fn place_parameters(&mut self, function: &Function, args: &[Value]) {
        debug_assert_eq!(self.locals.len(), usize::from(function.locals));
        debug_assert_eq!(self.registers.len(), usize::from(function.registers));
        if let Some(base) = function.parameter_registers {
            self.place_parameter_registers(function, base, args);
        }
        let rest = function.rest.then(|| function.params - 1);
        for entry in &function.local_registers {
            // A promoted parameter starts as its argument, a promoted rest parameter as the
            // array its slot holds (`bind_activation_arguments`), and a promoted `var` as
            // undefined.
            let initial = if Some(entry.local) == rest {
                self.locals[usize::from(entry.local)]
            } else if entry.local < function.params {
                args.get(usize::from(entry.local))
                    .copied()
                    .unwrap_or(Value::UNDEFINED)
            } else {
                Value::UNDEFINED
            };
            // SAFETY: residual validation bounds each promoted entry by the function's local and
            // register counts, which frame setup sized these buffers to.
            unsafe {
                *self.locals.get_unchecked_mut(usize::from(entry.local)) = Value::UNDEFINED;
                *self
                    .registers
                    .get_unchecked_mut(usize::from(entry.register)) = initial;
            }
        }
    }

    /// The parameters a body keeps in registers from `base`, each the argument it takes unless
    /// it is promoted to a local.
    pub(in crate::vm) fn place_parameter_registers(
        &mut self,
        function: &crate::bytecode::Function,
        base: u16,
        args: &[Value],
    ) {
        for offset in 0..function.params {
            if function.promoted_register(offset).is_none() {
                self.registers[usize::from(base + offset)] = args
                    .get(usize::from(offset))
                    .copied()
                    .unwrap_or(Value::UNDEFINED);
            }
        }
    }
}

/// The register a Wasm body's parameters start at, and the arguments they take from `arguments`.
#[inline]
pub(in crate::vm) fn wasm_parameter_window<'a>(
    function: &crate::bytecode::Function,
    arguments: &'a [Value],
) -> (usize, &'a [Value]) {
    match function.parameter_registers {
        Some(base) => (
            usize::from(base),
            &arguments[..arguments.len().min(usize::from(function.params))],
        ),
        None => (0, &[][..]),
    }
}
