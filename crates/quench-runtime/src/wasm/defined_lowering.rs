//! Lowering one defined function of a module, from its streamed source into a function record.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

impl ModuleBindings<'_> {
    /// The layout of an instance's environment (`WasmLayout`): its one constructor, which
    /// `WasmModule::layout` and each lowering read.
    pub(super) fn layout(&self) -> WasmLayout {
        WasmLayout {
            globals: self.globals.len(),
            memories: self.memories.len(),
            data: self.data.len(),
            tables: self.tables.len(),
            elements: self.elements.len(),
            tags: self.tags.len(),
        }
    }

    /// The record of defined function `position`, streamed, inlined, from its source as
    /// `plan` inlines it, its constants interned into `constants`.
    pub(super) fn lower_defined<'s, I: inline::Operators<'s>>(
        &self,
        position: usize,
        plan: &inline::LeafPlan<'_, 's, I>,
        signatures: SignaturePool<'_>,
        constants: &mut ConstantPool,
        settled: &[Constant],
    ) -> Result<Function, Diagnostic> {
        // The body is streamed, inlined, from its source.
        let mut form = plan.lowered(position)?;
        // A literal global uses the constant row and needs no instance register.
        form.globals.retain(|&index| self.globals[index as usize].immutable_i32().is_none());
        let index = u32::try_from(position)
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyFunctions))?;
        let signature = signatures.defined_signature(index).unwrap().clone();
        let params = u16::try_from(signature.params.len())
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyParameters))?;
        let results = u16::try_from(signature.results.len())
            .map_err(|_| Diagnostic::unsupported(self.name, WasmUnsupported::TooManyFunctionResults))?;
        let frame = frame_of(self.name, &form, params, results)?;
        let mut lowering = self.lowering(frame, signatures, constants, settled);
        initialize_frame(&mut lowering, &form, params)?;
        plan.lower(position, &form, &mut |operator| {
            if lowering.controls.is_empty() {
                return Err(Diagnostic::unsupported(
                    self.name,
                    WasmUnsupported::OperatorsAfterFunctionEnd,
                ));
            }
            lowering.operator(operator)
        })?;
        finish_function(lowering, params, &signature.results, settled, constants)
    }

    /// The lowering of a defined function's body in `frame`, against this module's state.
    fn lowering<'a>(
        &'a self,
        frame: Frame,
        signatures: SignaturePool<'a>,
        constants: &mut ConstantPool,
        settled: &'a [Constant],
    ) -> Lowering<'a> {
        Lowering {
            fusion_floor: 0,
            name: self.name,
            locals: frame.locals,
            temporary_base: frame.temporary_base,
            temporary_locals: 0,
            memory_registers: frame.memory_registers,
            global_registers: frame.global_registers,
            local_base: frame.local_base,
            operand_base: frame.reserved,
            aliases: Vec::new(),
            producer: None,
            previous: None,
            code: Vec::new(),
            wide: Vec::new(),
            constants: std::mem::take(constants),
            settled_constants: settled,
            signatures,
            globals: self.globals,
            memories: self.memories,
            data: self.data,
            tables: self.tables,
            elements: self.elements,
            tags: self.tags,
            layout: self.layout(),
            handlers: vec![],
            depth: frame.reserved.raw(),
            // The function base register always exists: it carries a void result.
            registers: frame.reserved.raw() + 1,
            controls: vec![Control::function(frame.reserved, frame.results)],
            path: Reachability::Live,
        }
    }
}

/// A defined function's frame: its locals and results, the registers its instance bindings and
/// its locals occupy, and the first register past them.
struct Frame {
    locals: u16,
    results: u16,
    temporary_base: u16,
    memory_registers: Vec<Option<Register>>,
    global_registers: Vec<(u32, Register)>,
    local_base: Option<Register>,
    reserved: Register,
}

/// The frame of a defined function with `params` parameters and `results` results: its locals
/// are laid out in registers when they fit the register file, after the bindings' registers.
fn frame_of(
    name: &str,
    form: &inline::Form,
    params: u16,
    results: u16,
) -> Result<Frame, Diagnostic> {
    let locals = usize::from(params)
        .checked_add(form.locals.len())
        .and_then(|count| u16::try_from(count).ok())
        .ok_or_else(|| Diagnostic::unsupported(name, WasmUnsupported::TooManyLocals))?;
    let (memory_registers, global_registers, mut reserved) = reserve_bindings(form);
    let local_base =
        (reserved.index() + usize::from(locals) <= MAX_REGISTER_LOCALS).then_some(reserved);
    if local_base.is_some() {
        reserved = reserved.offset(locals);
    }
    Ok(Frame {
        locals,
        results,
        temporary_base: if local_base.is_some() { 0 } else { locals },
        memory_registers,
        global_registers,
        local_base,
        reserved,
    })
}

/// Reserves the registers of the instance bindings a body uses: one per memory it accesses
/// directly, then one per global it accesses. Returns them with the first register past them.
fn reserve_bindings(
    form: &inline::Form,
) -> (Vec<Option<Register>>, Vec<(u32, Register)>, Register) {
    // Instance bindings the body uses get registers loaded once per call.
    let mut reserved = Register::from_raw(0);
    let mut reserve = |used: bool| {
        let register = used.then_some(reserved);
        reserved = reserved.offset(u16::from(used));
        register
    };
    let memory_registers: Vec<_> = (0..form.memories.len())
        .map(|memory| form.memories.contains(memory))
        .map(&mut reserve)
        .collect();
    // The accessed globals, ascending, with their registers, rather than a slot per global
    // of the module: a module of many globals and functions paid globals x functions.
    let global_registers: Vec<_> = form
        .globals
        .iter()
        .map(|&global| (global, reserve(true).expect("a reserved register")))
        .collect();
    (memory_registers, global_registers, reserved)
}

/// Loads a lowered body's frame: its defaultable locals get residual defaults (the frontend
/// proves assignment before non-defaultable local reads), and each instance binding it uses
/// gets its register loaded once per call.
fn initialize_frame(
    lowering: &mut Lowering<'_>,
    form: &inline::Form,
    params: u16,
) -> Result<(), Diagnostic> {
    // Defaultable locals get residual defaults; others remain uninitialized.
    // The frontend proves assignment before non-defaultable local reads.
    if let Some(base) = lowering.local_base {
        lowering.fill_register_locals(base, params, &form.locals, &form.assigned_first)?;
    } else {
        for (index, ty) in form.locals.iter().copied().enumerate() {
            if ty.is_defaultable() {
                let slot = usize::from(params) + index;
                lowering.load_default(Register::from_raw(0), ty)?;
                lowering.emit_emission(wasm_emit::store_local(Register::from_raw(0), slot as u16))?;
            }
        }
    }
    for (slot, register) in binding_slots(lowering) {
        lowering.emit_emission(wasm_emit::instance_binding(register, slot as u32))?;
    }
    Ok(())
}

/// The instance slot and register of each binding a body loads once per call: its globals,
/// then its memories.
fn binding_slots(lowering: &Lowering<'_>) -> Vec<(usize, Register)> {
    let global_slots = lowering
        .global_registers
        .iter()
        .map(|&(global, register)| (global as usize, register));
    let memory_slots =
        lowering
            .memory_registers
            .iter()
            .enumerate()
            .filter_map(|(memory, register)| {
                Some((
                    lowering.layout.slot(WasmBinding::Memory(memory)),
                    (*register)?,
                ))
            });
    global_slots.chain(memory_slots).collect()
}

/// The record of a body whose operators are all lowered: its end must have been reached, and its
/// constants are the lowering's, whose live sets are then solved.
fn finish_function(
    lowering: Lowering<'_>,
    params: u16,
    results: &[WasmType],
    settled: &[Constant],
    constants: &mut ConstantPool,
) -> Result<Function, Diagnostic> {
    if !lowering.controls.is_empty() {
        return Err(Diagnostic::unsupported(
            lowering.name,
            WasmUnsupported::MissingFunctionEnd,
        ));
    }
    let (mut function, lowering_constants) = wasm_function(lowering, params);
    let returns_wide = matches!(results, [WasmType::I64 | WasmType::F64]);
    solve_function(&mut function, &lowering_constants, settled, returns_wide);
    if function.code.len() >= crate::vm::tier_policy::WASM_LARGE_CONTEXT_DROP_INSTS {
        quench_alloc::release_all_empty_pages();
    }
    *constants = lowering_constants;
    Ok(function)
}

/// Solves a lowered function's live sets, builds its root masks from them, and records that
/// every Wasm local is a plain frame slot.
fn solve_function(
    function: &mut Function,
    constants: &ConstantPool,
    settled: &[Constant],
    returns_wide: bool,
) {
    // i64 values no boxed use reaches live in their registers as machine words: their ops
    // then run as the C op plus dispatch and decode (`compile::liveness::raw_webs`).
    let constant_neutral = |index: usize| matches!(constants.get(settled, index), Some(Constant::WasmBits64(bits)) if crate::Value::from_bits64(*bits).is_some());
    // The raw switch solved the function's live sets; its root masks are built from them,
    // so the function is solved once.
    let solved = crate::compile::liveness::raw_webs::use_raw_forms(
        &mut *function,
        &constant_neutral,
        returns_wide,
    );
    let no_method_sites: &[crate::compile::liveness::MethodSite] = &[];
    function.register_roots = crate::compile::liveness::register_roots_from(
        &*function,
        no_method_sites,
        &[],
        &[],
        solved,
    );
    // Every Wasm local is a frame slot by construction: no environment, dead zone or name
    // binding can observe it (`ResidualProgram::validate`). The lowering records that set,
    // as `compile::lower_settled` records a script function's proof, so the first query
    // (`Function::plain_local`, the call plan's `reflects_live_parameters`) does not derive
    // the script rule, which finds no binding atoms for these slots and proves none plain.
    let plain = crate::bitset::BitSet::from_fn(usize::from(function.locals), |_| true);
    let words: crate::heap::ThinBoxSlice<u64> = plain.words().to_vec().into();
    function.plain_locals = quench_stack::lazy::Lazy::ready(words);
}
