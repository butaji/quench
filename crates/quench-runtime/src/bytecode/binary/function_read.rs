//! A function's record as the decoder reads it: the parts `write_function` writes, in its order,
//! and the function they assemble into.

use super::*;

/// The parts of a function's identity and parameters, read first (`write_function`).
struct Head {
    parent: Option<u32>,
    name: Option<crate::bytecode::Atom>,
    inferred_name: Option<crate::bytecode::Atom>,
    is_arrow: bool,
    self_binding_slot: Option<u16>,
    source_span: Option<crate::bytecode::SourceSpan>,
    params: u16,
    length: u16,
    parameter_end_pc: u32,
    parameter_atoms: Vec<crate::bytecode::Atom>,
    declared_parameters: Vec<u16>,
}

/// The flags and class fields of a function's signature.
struct Signature {
    rest: bool,
    is_async: bool,
    is_generator: bool,
    is_class_constructor: bool,
    derived_constructor: bool,
    instance_initializer: Option<u32>,
    constant_fields: Vec<crate::bytecode::ConstantField>,
    super_home_atom: Option<crate::bytecode::Atom>,
    constructible: bool,
    class_initializer: bool,
    prototype_unobservable: bool,
    parameter_eval_arguments_error: bool,
    unaliased_arguments: bool,
    rest_alias: bool,
    simple_parameters: bool,
    strict: bool,
}

/// The activation frame of a function: its slots, environment and name bindings.
struct Frame {
    arguments_slot: Option<u16>,
    locals: u16,
    local_atoms: Vec<crate::bytecode::Atom>,
    local_registers: Vec<LocalRegister>,
    environment_atoms: Vec<crate::bytecode::Atom>,
    name_bindings: Vec<EvalBinding>,
    environment_clones: crate::bytecode::EnvironmentClones,
    selective_capture_slots: Option<Vec<u16>>,
    declared_functions: Vec<u16>,
    declared_captures: Vec<u16>,
    inherited_with_scope: bool,
}

/// The lexical and global declarations of a function's scope, and its binding sites.
struct Scope {
    lexical_atoms: Vec<crate::bytecode::Atom>,
    global_lexical_atoms: Vec<crate::bytecode::Atom>,
    global_var_atoms: Vec<crate::bytecode::Atom>,
    global_function_atoms: Vec<crate::bytecode::Atom>,
    global_annex_b_var_atoms: Vec<crate::bytecode::Atom>,
    global_immutable_atoms: Vec<crate::bytecode::Atom>,
    binding_sites: Vec<BindingSite>,
}

/// The registers, code, handlers and source positions of a function.
struct Body {
    registers: u16,
    dispatch: DispatchClass,
    register_roots: crate::bytecode::RegisterRoots,
    undefined_register: Option<crate::bytecode::Register>,
    parameter_registers: Option<u16>,
    initial_register: InitialRegister,
    code: Vec<Instr>,
    wide: Vec<WideInstruction>,
    handlers: Vec<Handler>,
    source_positions: crate::bytecode::SourcePositions,
}

fn read_eval_binding(input: &mut BinaryReader<'_>) -> Result<EvalBinding, String> {
    Ok(EvalBinding {
        atom: input.atom()?,
        location: match input.u8()? {
            EVAL_BINDING_LOCAL => EvalBindingLocation::Local(input.u16()?),
            EVAL_BINDING_CAPTURE => EvalBindingLocation::Capture {
                depth: input.u16()?,
                slot: input.u16()?,
            },
            _ => return Err("invalid eval binding location".into()),
        },
        with_depth: input.u16()?,
        kind: LexicalBindingKind::from_binary_tag(input.u8()?)?,
        declaration: EvalBindingDeclaration::from_binary_tag(input.u8()?)?,
    })
}

fn read_constant_fields(
    input: &mut BinaryReader<'_>,
) -> Result<Vec<crate::bytecode::ConstantField>, String> {
    input.list(|input| {
        let atom = input.atom()?;
        let value = match input.u8()? {
            CONSTANT_FIELD_UNDEFINED => crate::bytecode::FieldConstant::Undefined,
            CONSTANT_FIELD_NULL => crate::bytecode::FieldConstant::Null,
            CONSTANT_FIELD_FALSE => crate::bytecode::FieldConstant::Boolean(false),
            CONSTANT_FIELD_TRUE => crate::bytecode::FieldConstant::Boolean(true),
            CONSTANT_FIELD_NUMBER => {
                crate::bytecode::FieldConstant::Number(f64::from_bits(input.u64()?))
            }
            CONSTANT_FIELD_STRING => crate::bytecode::FieldConstant::String(input.atom()?),
            _ => return Err("invalid constant field tag".to_string()),
        };
        Ok(crate::bytecode::ConstantField { atom, value })
    })
}

/// `write_function`'s record.
/// `header` is a packed record's slot header, which holds the fields `write_function` leaves out
/// of a packed record; a disk record carries them and reads with `None`.
pub(super) fn read_function(
    input: &mut BinaryReader<'_>,
    header: Option<&crate::bytecode::FunctionHeader>,
) -> Result<crate::bytecode::Function, String> {
    debug_assert_eq!(header.is_some(), input.packed);
    let head = read_head(input, header)?;
    let signature = read_signature(input)?;
    let frame = read_frame(input)?;
    let scope = read_scope(input)?;
    let body = read_body(input, header, frame.locals)?;
    let packed = input.packed || input.unlowered;
    let plain_locals = read_plain_locals(input, packed, frame.locals)?;
    let derived_facts = if packed { 0 } else { input.u32()? };
    let function = assemble(head, signature, frame, scope, body, plain_locals);
    if !packed {
        function.seed_derived_facts(derived_facts);
    }
    Ok(function)
}

/// The identity, span, arity and parameters of a record, which a header supplies for a packed one.
fn read_head(
    input: &mut BinaryReader<'_>,
    header: Option<&crate::bytecode::FunctionHeader>,
) -> Result<Head, String> {
    let (parent, name, inferred_name) = match header {
        Some(header) => (header.parent, header.name, header.inferred_name),
        None => (
            input.option_u32()?,
            input.option_atom()?,
            input.option_atom()?,
        ),
    };
    let is_arrow = match header {
        Some(header) => header.is_arrow,
        None => input.flag("arrow function")?,
    };
    let self_binding_slot = read_optional_slot(input)?;
    let source_span = match header {
        Some(header) => header.source_span,
        None => read_flagged_source_span(input)?,
    };
    let params = input.u16()?;
    let length = match header {
        Some(header) => header.length,
        None => input.u16()?,
    };
    let parameter_end_pc = input.u32()?;
    let parameter_atoms = input.list(|input| input.atom())?;
    let declared_parameters = input.list(|input| input.u16())?;
    Ok(Head {
        parent,
        name,
        inferred_name,
        is_arrow,
        self_binding_slot,
        source_span,
        params,
        length,
        parameter_end_pc,
        parameter_atoms,
        declared_parameters,
    })
}

/// A slot that `u16::MAX` leaves out (`write_function`'s `unwrap_or(u16::MAX)`).
fn read_optional_slot(input: &mut BinaryReader<'_>) -> Result<Option<u16>, String> {
    Ok(match input.u16()? {
        u16::MAX => None,
        slot => Some(slot),
    })
}

/// A source span that a flag byte says is present, then its two positions.
fn read_flagged_source_span(
    input: &mut BinaryReader<'_>,
) -> Result<Option<crate::bytecode::SourceSpan>, String> {
    Ok(match input.u8()? {
        0 => None,
        _ => Some(crate::bytecode::SourceSpan {
            start: input.u32()?,
            end: input.u32()?,
        }),
    })
}

/// The flags of a function's signature and its class fields, in the order they are written.
fn read_signature(input: &mut BinaryReader<'_>) -> Result<Signature, String> {
    let rest = input.flag("rest")?;
    let is_async = input.flag("async function")?;
    let is_generator = input.flag("generator function")?;
    let is_class_constructor = input.flag("class constructor")?;
    let derived_constructor = input.flag("derived constructor")?;
    let instance_initializer = input.option_u32()?;
    let constant_fields = read_constant_fields(input)?;
    let super_home_atom = input.option_atom()?;
    let constructible = input.flag("constructible function")?;
    let class_initializer = input.flag("class field initializer")?;
    let prototype_unobservable = input.flag("prototype observability")?;
    let parameter_eval_arguments_error = input.flag("parameter eval")?;
    let (unaliased_arguments, rest_alias) = read_alias_flags(input)?;
    let simple_parameters = input.flag("simple parameters")?;
    let strict = input.flag("strict function")?;
    Ok(Signature {
        rest,
        is_async,
        is_generator,
        is_class_constructor,
        derived_constructor,
        instance_initializer,
        constant_fields,
        super_home_atom,
        constructible,
        class_initializer,
        prototype_unobservable,
        parameter_eval_arguments_error,
        unaliased_arguments,
        rest_alias,
        simple_parameters,
        strict,
    })
}

/// The unaliased-arguments and rest-alias bits of a function's flags byte.
fn read_alias_flags(input: &mut BinaryReader<'_>) -> Result<(bool, bool), String> {
    match input.u8()? {
        flags if flags & !(UNALIASED_ARGUMENTS_BIT | REST_ALIAS_BIT) == 0 => Ok((
            flags & UNALIASED_ARGUMENTS_BIT != 0,
            flags & REST_ALIAS_BIT != 0,
        )),
        _ => Err("invalid unaliased arguments flags".into()),
    }
}

/// The frame of a function: its arguments slot, locals, environment, name bindings and captures.
fn read_frame(input: &mut BinaryReader<'_>) -> Result<Frame, String> {
    let arguments_slot = read_optional_slot(input)?;
    let locals = input.u16()?;
    let local_atoms = input.list(|input| input.atom())?;
    let local_registers = input.list(|input| {
        Ok(LocalRegister {
            local: input.u16()?,
            register: input.u16()?,
        })
    })?;
    let environment_atoms = input.list(|input| input.atom())?;
    let mut name_bindings = input.list(read_eval_binding)?;
    input.restore_atom_order(&mut name_bindings);
    let environment_clones = crate::bytecode::EnvironmentClones::read(input)?;
    let selective_capture_slots = match input.u8()? {
        0 => None,
        1 => Some(input.u16s()?),
        _ => return Err("invalid selective capture layout".into()),
    };
    let declared_functions = input.u16s()?;
    let declared_captures = input.u16s()?;
    let inherited_with_scope = input.flag("inherited with-scope")?;
    Ok(Frame {
        arguments_slot,
        locals,
        local_atoms,
        local_registers,
        environment_atoms,
        name_bindings,
        environment_clones,
        selective_capture_slots,
        declared_functions,
        declared_captures,
        inherited_with_scope,
    })
}

/// The scope of a function: its lexical and global declarations and its binding sites.
fn read_scope(input: &mut BinaryReader<'_>) -> Result<Scope, String> {
    let lexical_atoms = input.list(|input| input.atom())?;
    let global_lexical_atoms = input.list(|input| input.atom())?;
    let global_var_atoms = input.list(|input| input.atom())?;
    let global_function_atoms = input.list(|input| input.atom())?;
    let global_annex_b_var_atoms = input.list(|input| input.atom())?;
    let global_immutable_atoms = input.list(|input| input.atom())?;
    let binding_sites = input.list(read_binding_site)?;
    Ok(Scope {
        lexical_atoms,
        global_lexical_atoms,
        global_var_atoms,
        global_function_atoms,
        global_annex_b_var_atoms,
        global_immutable_atoms,
        binding_sites,
    })
}

/// One binding site: where it resumes, and the bindings it names.
fn read_binding_site(input: &mut BinaryReader<'_>) -> Result<BindingSite, String> {
    let resume_pc = input.u32()?;
    let mut bindings = input.list(read_eval_binding)?;
    input.restore_atom_order(&mut bindings);
    Ok(BindingSite {
        resume_pc,
        bindings,
    })
}

/// The registers, dispatch and register roots of a function, then its code, handlers and source
/// positions. A header supplies the dispatch class of a packed record.
fn read_body(
    input: &mut BinaryReader<'_>,
    header: Option<&crate::bytecode::FunctionHeader>,
    locals: u16,
) -> Result<Body, String> {
    let registers = input.u16()?;
    let dispatch = match header {
        Some(header) => header.dispatch,
        None => input.dispatch_class()?,
    };
    let covered = input.flag("register root coverage")?;
    let register_roots = crate::bytecode::RegisterRoots::new(covered);
    let undefined_register =
        Some(input.u16()?).filter(|register| *register != NO_UNDEFINED_REGISTER);
    let parameter_registers = Some(input.u16()?).filter(|base| *base != NO_PARAMETER_REGISTERS);
    let initial_register = match input.u8()? {
        0 => InitialRegister::Undefined,
        1 => InitialRegister::I32Zero,
        _ => return Err("invalid residual initial register".into()),
    };
    let (code, wide) = read_code(input, locals)?;
    let handlers = input.list(read_handler)?;
    let source_positions = input.source_positions()?;
    Ok(Body {
        registers,
        dispatch,
        register_roots,
        undefined_register,
        parameter_registers,
        initial_register,
        code,
        wide,
        handlers,
        source_positions,
    })
}

/// The code and wide code of a record. A narrow instruction naming an atom whose id no longer
/// fits it is widened, as the compiler widens what does not fit (`Compiler::emit`): its wide
/// entry follows the record's own wide code.
fn read_code(
    input: &mut BinaryReader<'_>,
    locals: u16,
) -> Result<(Vec<Instr>, Vec<WideInstruction>), String> {
    let mut widened = Vec::new();
    let mut pc = 0;
    let mut code = input.list(|input| {
        let at = pc;
        pc += 1;
        read_narrow_instruction(input, at, &mut widened)
    })?;
    let mut wide = input.list(read_wide_instruction)?;
    for (at, instruction) in widened {
        code[at] = Instr::wide(wide.len())
            .ok_or_else(|| String::from("residual wide index exceeds domain"))?;
        wide.push(instruction);
    }
    if !crate::bytecode::local_loads_in_bounds(&code, &wide, locals) {
        return Err("invalid residual local load".into());
    }
    Ok((code, wide))
}

/// One narrow instruction at `at`; one that does not fit is pushed to `widened`, and stands in
/// its place until its wide entry is known.
fn read_narrow_instruction(
    input: &mut BinaryReader<'_>,
    at: usize,
    widened: &mut Vec<(usize, WideInstruction)>,
) -> Result<Instr, String> {
    let (op, a, b, c, imm) = input.instruction()?;
    if op.is_wide_marker() {
        return Instr::wide_from_fields(a, b, c, imm)
            .ok_or_else(|| String::from("residual wide index exceeds domain"));
    }
    Ok(Instr::try_new(op, a, b, c, imm).unwrap_or_else(|| {
        widened.push((at, WideInstruction::new(op, a, b, c, imm)));
        // Replaced by the widened entry's marker below.
        Instr::new(Op::Nop, 0, 0, 0, 0)
    }))
}

/// One wide instruction, which may not itself be a wide marker.
fn read_wide_instruction(input: &mut BinaryReader<'_>) -> Result<WideInstruction, String> {
    let (op, a, b, c, imm) = input.instruction()?;
    if op.is_wide_marker() {
        return Err("invalid residual wide opcode".into());
    }
    Ok(WideInstruction::new(op, a, b, c, imm))
}

/// One exception handler: its range, target, thrown-value slot and return target.
fn read_handler(input: &mut BinaryReader<'_>) -> Result<Handler, String> {
    let start = input.u32()?;
    let end = input.u32()?;
    let target = input.u32()?;
    let kind = input.u8()?;
    let slot = input.u16()?;
    let slot = match kind {
        THROWN_VALUE_DISCARDED => None,
        THROWN_VALUE_IN_LOCAL => Some(crate::bytecode::ThrownValueSlot::Local(slot)),
        THROWN_VALUE_IN_REGISTER => Some(crate::bytecode::ThrownValueSlot::Register(slot)),
        _ => return Err("invalid residual handler slot kind".into()),
    };
    let return_target = input.u32()?;
    let return_slot = input.u16()?;
    let with_depth = input.u16()?;
    Ok(Handler {
        start,
        end,
        target,
        slot,
        return_target: (return_target != u32::MAX).then_some(return_target),
        return_slot: (return_slot != u16::MAX).then_some(return_slot),
        with_depth,
    })
}

/// The plain local slots a lowered record memoizes (`write_function_memos`); a packed record has
/// none, and its first call derives them.
fn read_plain_locals(
    input: &mut BinaryReader<'_>,
    packed: bool,
    locals: u16,
) -> Result<std::cell::OnceCell<crate::heap::ThinBoxSlice<u64>>, String> {
    if packed {
        return Ok(std::cell::OnceCell::new());
    }
    let bytes = (0..usize::from(locals).div_ceil(u8::BITS as usize))
        .map(|_| input.u8())
        .collect::<Result<Vec<_>, _>>()?;
    let words: crate::heap::ThinBoxSlice<u64> =
        crate::bitset::words_from_le_bytes(usize::from(locals), &bytes).into();
    Ok(std::cell::OnceCell::from(words))
}

/// Assembles a decoded function from the parts `read_function` read, in record order.
#[rustfmt::skip]
fn assemble(
    head: Head,
    signature: Signature,
    frame: Frame,
    scope: Scope,
    body: Body,
    plain_locals: std::cell::OnceCell<crate::heap::ThinBoxSlice<u64>>,
) -> crate::bytecode::Function {
    crate::bytecode::Function {
        parent: head.parent, name: head.name, inferred_name: head.inferred_name, is_arrow: head.is_arrow,
        self_binding_slot: head.self_binding_slot, source_span: head.source_span, params: head.params, length: head.length,
        parameter_end_pc: head.parameter_end_pc, parameter_atoms: head.parameter_atoms.into(),
        rare: crate::bytecode::FunctionRare {
            declared_parameters: head.declared_parameters.into(),
            global_declarations: crate::bytecode::GlobalDeclarations::new(
                scope.global_lexical_atoms, scope.global_var_atoms, scope.global_function_atoms,
                scope.global_annex_b_var_atoms, scope.global_immutable_atoms,
            ).boxed(),
            instance_initializer: signature.instance_initializer,
        }.boxed(),
        rest: signature.rest, is_async: signature.is_async, is_generator: signature.is_generator,
        is_class_constructor: signature.is_class_constructor, derived_constructor: signature.derived_constructor,
        constant_fields: signature.constant_fields.into(), super_home_atom: signature.super_home_atom,
        constructible: signature.constructible, prototype_unobservable: signature.prototype_unobservable,
        class_initializer: signature.class_initializer,
        parameter_eval_arguments_error: signature.parameter_eval_arguments_error,
        unaliased_arguments: signature.unaliased_arguments, rest_alias: signature.rest_alias,
        arguments_slot: frame.arguments_slot, simple_parameters: signature.simple_parameters, strict: signature.strict,
        locals: frame.locals, local_atoms: frame.local_atoms.into(), local_registers: frame.local_registers.into(),
        environment_atoms: frame.environment_atoms.into(),
        selective_capture_slots: frame.selective_capture_slots.map(Into::into),
        declared_functions: frame.declared_functions.into(), declared_captures: frame.declared_captures.into(),
        inherited_with_scope: frame.inherited_with_scope, environment_clones: frame.environment_clones,
        name_bindings: crate::bytecode::NameBindings::flat(frame.name_bindings),
        lexical_atoms: scope.lexical_atoms.into(), binding_sites: scope.binding_sites.into(),
        source_positions: body.source_positions, code: body.code, wide: body.wide, registers: body.registers,
        dispatch: body.dispatch, decoded: Default::default(), plain_locals,
        caches: Default::default(), lazy_flags: Default::default(), call_plan: Default::default(),
        handlers: body.handlers.into(), register_roots: body.register_roots,
        undefined_register: body.undefined_register, parameter_registers: body.parameter_registers,
        initial_register: body.initial_register,
    }
}

/// `write_function_header`'s header.
pub(super) fn read_function_header(
    input: &mut BinaryReader<'_>,
) -> Result<crate::bytecode::FunctionHeader, String> {
    let parent = input.option_u32()?;
    let name = input.option_atom()?;
    let inferred_name = input.option_atom()?;
    let source_span = if input.flag("source span")? {
        Some(crate::bytecode::SourceSpan {
            start: input.u32()?,
            end: input.u32()?,
        })
    } else {
        None
    };
    let length = input.u16()?;
    let dispatch = input.dispatch_class()?;
    Ok(crate::bytecode::FunctionHeader {
        parent,
        name,
        inferred_name,
        source_span,
        length,
        dispatch,
        is_arrow: input.flag("arrow function")?,
        is_async: input.flag("async function")?,
        is_generator: input.flag("generator function")?,
        is_class_constructor: input.flag("class constructor")?,
        constructible: input.flag("constructible function")?,
        prototype_unobservable: input.flag("prototype observability")?,
        inherited_with_scope: input.flag("inherited with-scope")?,
    })
}
