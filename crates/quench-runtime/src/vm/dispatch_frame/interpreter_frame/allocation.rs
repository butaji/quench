use super::*;

/// The value `allocation` makes in the running frame `frame`, or `None` for an array literal, whose
/// elements are defined after it (`DefineElement`), so `decode_literal` never makes it whole.
pub(super) fn make_allocation(
    vm: &mut Vm,
    program: &ResidualProgram,
    call_site: CallSite,
    frame: usize,
    allocation: Allocation,
) -> Option<Result<Value, JsError>> {
    let program_id = vm.call_stack.frames[frame].program;
    Some(match allocation {
        Allocation::Empty => Ok(vm.object()),
        Allocation::Array { length, numbers } => Ok(array_allocation(vm, length, numbers)),
        // A regexp literal that is a call's first argument: the site's shared object while the callee
        // is the realm's String method (`Vm::regexp_literal_argument_of`), else a fresh one.
        Allocation::RegExp { site, callee } => {
            regexp_allocation(vm, program, program_id, frame, site, callee)
        }
        Allocation::ArrayOf { .. } => return None,
        Allocation::ConstArray { constant, count } => {
            const_array_allocation(vm, program_id, constant, count)
        }
        Allocation::ObjectPair {
            site,
            first,
            second,
        } => Ok(object_pair_allocation(
            vm, program, frame, site, first, second,
        )),
        Allocation::ObjectLiteral { site, window } => {
            Ok(object_literal_allocation(vm, program, frame, site, window))
        }
        Allocation::Closure { function } => {
            closure_allocation(vm, program, call_site, frame, function)
        }
        Allocation::Template { template } => vm.literal_template(program, frame, template as usize),
        Allocation::Concat { window } => vm.frame_string_concat(program, frame, window),
    })
}

/// The regexp literal `site` of the running frame: the first argument of a call whose callee is `callee`
/// is the site's shared object while that callee is the realm's String method, else a fresh object.
fn regexp_allocation(
    vm: &mut Vm,
    program: &ResidualProgram,
    program_id: ProgramId,
    frame: usize,
    site: u32,
    callee: Option<Register>,
) -> Result<Value, JsError> {
    match callee {
        Some(callee) => {
            let callee = vm.read(frame, callee);
            vm.regexp_literal_argument_of(program, program_id, frame, site as usize, callee)
        }
        None => vm.regexp_literal(program, frame, site as usize),
    }
}

/// An ordinary object of literal `site`'s shape holding the registers of `window`.
fn object_literal_allocation(
    vm: &mut Vm,
    program: &ResidualProgram,
    frame: usize,
    site: u32,
    window: crate::bytecode::RegisterWindow,
) -> Value {
    let shape = vm.object_site_shape(program, site as usize);
    let prototype = vm.prototypes.object_proto;
    let start = usize::from(window.base);
    let end = start + usize::from(window.count);
    let properties = &vm.call_stack.frames[frame].registers[start..end];
    vm.core
        .heap
        .alloc_object_with_properties(prototype, shape, properties)
}

/// The closure of function `function` over the running frame's environment, captured at the instruction's
/// resume PC as the binding site.
fn closure_allocation(
    vm: &mut Vm,
    program: &ResidualProgram,
    call_site: CallSite,
    frame: usize,
    function: u32,
) -> Result<Value, JsError> {
    let owner = VarOwner::Frame(frame);
    // The closure's environment is captured at the instruction's resume PC, as the binding site.
    let previous = vm.replace_binding_site(owner, Some(call_site.resume as u32));
    let environment = vm.capture_binding_environment(owner);
    vm.replace_binding_site(owner, previous);
    environment.and_then(|env| vm.closure_over_environment(program, owner, function, env))
}

/// The array of the `count` program constants from constant `constant` (`Vm::const_array_value`).
fn const_array_allocation(
    vm: &mut Vm,
    program_id: ProgramId,
    constant: u32,
    count: u16,
) -> Result<Value, JsError> {
    vm.const_array_value(program_id, constant as usize, usize::from(count))
        .ok_or_else(|| JsError::validation("constant array is outside program".into()))
}

/// An ordinary object of literal `site`'s shape holding registers `first` and `second`.
fn object_pair_allocation(
    vm: &mut Vm,
    program: &ResidualProgram,
    frame: usize,
    site: u32,
    first: Register,
    second: Register,
) -> Value {
    let (first, second) = (vm.read(frame, first), vm.read(frame, second));
    vm.object_pair(program, site as usize, first, second)
}

/// An array of `length` holes (`Vm::hole_array`), or with a Number-element backing when `numbers` is set
/// (`Vm::make_array`): the element kind is the allocation's.
fn array_allocation(vm: &mut Vm, length: u32, numbers: bool) -> Value {
    if numbers {
        vm.make_array(length as usize, true)
    } else {
        vm.hole_array(length as usize)
    }
}
