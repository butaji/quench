//! Object model tests: spread sources.

use super::*;

#[test]
fn object_spread_of_a_plain_source_adopts_its_shape_in_key_order() {
    // `{...src}` into an empty literal takes the source's shape and slot values in one copy:
    // keys keep their order, values are the source's, and the two objects share a shape id.
    // A rest pattern keeps the per-key path, and its result is a distinct object.
    let source = "var src = { b: 1, a: 'x', c: true }; var out = { ...src };\n\
         var rest = (({ a, ...others }) => others)(src);\n\
         var result = [Object.keys(out).join(), [out.b, out.a, out.c].join(), Object.keys(src).join(), Object.keys(rest).join()].join('|');";
    let program = Engine::specialize(source, "spread-shape.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let globals = vm.realm.globals;
    let src_name = crate::vm::static_atoms::static_atom!("src");
    let out_name = crate::vm::static_atoms::static_atom!("out");
    let result_name = crate::vm::static_atoms::static_atom!("result");
    let src = vm.own_property(globals, src_name).unwrap();
    let out = vm.own_property(globals, out_name).unwrap();
    let result = vm.own_property(globals, result_name).unwrap();
    let src_shape = vm.object_data(src).unwrap().shape();
    let out_shape = vm.object_data(out).unwrap().shape();
    assert_eq!(out_shape, src_shape, "the copy adopts the source's shape");
    assert_eq!(
        vm.to_string(&program, result).unwrap(),
        "b,a,c|1,x,true|b,a,c|b,c"
    );
}

/// The function named `name` in `program`, with its index.
fn function_named<'a>(
    program: &'a ResidualProgram,
    name: &str,
) -> (usize, &'a crate::bytecode::FunctionSlot) {
    program
        .functions
        .iter()
        .enumerate()
        .find(|(_, function)| {
            function
                .name
                .is_some_and(|atom| &program.atoms[atom.index()] == name)
        })
        .unwrap()
}

#[test]
fn spread_sources_stay_rooted_through_the_loop_that_reuses_them() {
    // `AppendArray` reads its optional value register, so a spread source the next iteration
    // reads again is in every root map of the loop, the resume point of the call the spread
    // feeds included: a collection inside that call must not free it. (A call of one spread
    // alone is a `CallSpread`, `call_spread_sources_stay_rooted_through_the_loop`.)
    let source = "function parse(texts, next) { let token; while (token = next(1, ...texts)) {} return token; }";
    let program = Engine::specialize(source, "spread-roots.js").unwrap();
    program.compile_released();
    let (function_id, function) = function_named(&program, "parse");
    let (spread_pc, spread) = function
        .code
        .iter()
        .copied()
        .enumerate()
        .find(|(_, instruction)| instruction.op() == Op::AppendArray)
        .unwrap();
    let register = spread
        .optional_register_b()
        .expect("spread source register");
    let (back_edge, head) = function
        .code
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op() == Op::Jump && instruction.jump_target() as usize <= spread_pc)
                .then(|| (pc, instruction.jump_target() as usize))
        })
        .unwrap();
    assert_loop_roots_hold_register(&program, function_id, head, back_edge, register);
}

fn assert_loop_roots_hold_register(
    program: &crate::ResidualProgram,
    function_id: usize,
    head: usize,
    back_edge: usize,
    register: Register,
) {
    for pc in head..=back_edge {
        let root_map = program.register_root_mask(function_id as u32, pc).unwrap();
        assert_ne!(
            root_map & crate::compile::liveness::register_bit(register.raw()),
            0,
            "pc {pc} drops register {}",
            register.raw()
        );
    }
}

#[test]
fn call_spread_sources_stay_rooted_through_the_loop() {
    // A call of one spread (`CallSpread`) iterates the source a `Move` copies into its call
    // window: the window register is rooted at the call, which may collect while it builds
    // the argument list, and the source, which the next iteration copies again, in every root
    // map of the loop.
    let source = "function parse(texts, next) { let token; while (token = next(...texts)) {} return token; }";
    let program = Engine::specialize(source, "call-spread-roots.js").unwrap();
    program.compile_released();
    let (function_id, function) = program
        .functions
        .iter()
        .enumerate()
        .find(|(_, function)| {
            function
                .name
                .is_some_and(|name| &program.atoms[name.index()] == "parse")
        })
        .unwrap();
    let (call_pc, window, source_register) = spread_call_registers(function);
    let call_roots = program
        .register_root_mask(function_id as u32, call_pc)
        .unwrap();
    assert!(
        crate::compile::liveness::register_in(call_roots, window.index()),
        "the call drops its window register {}",
        window.raw()
    );
    assert_source_rooted_through_loop(&program, function_id, function, call_pc, source_register);
}

/// Requires that `source_register` stays rooted at every pc of the loop that ends at `call_pc`.
fn assert_source_rooted_through_loop(
    program: &crate::ResidualProgram,
    function_id: usize,
    function: &crate::bytecode::Function,
    call_pc: usize,
    source_register: Register,
) {
    let (back_edge, head) = function
        .code
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op() == Op::Jump && instruction.jump_target() as usize <= call_pc)
                .then(|| (pc, instruction.jump_target() as usize))
        })
        .unwrap();
    for pc in head..=back_edge {
        let root_map = program.register_root_mask(function_id as u32, pc).unwrap();
        assert!(
            crate::compile::liveness::register_in(root_map, source_register.index()),
            "pc {pc} drops register {}",
            source_register.raw()
        );
    }
}

/// The spread call's pc, its call window, and the register its window copy reads the source from.
fn spread_call_registers(function: &crate::bytecode::Function) -> (usize, Register, Register) {
    let (call_pc, call) = function
        .code
        .iter()
        .copied()
        .enumerate()
        .find(|(_, instruction)| instruction.op() == Op::CallSpread)
        .unwrap();
    let window = call.call_window().base;
    let copy = function.code[..call_pc]
        .iter()
        .rev()
        .find(|instruction| instruction.op() == Op::Move && instruction.result_register() == window)
        .expect("the call window's copy of the source");
    (call_pc, window, copy.register_b())
}

/// The `source` text of `static_three_field_object_literals_share_the_shape_site`.
const STATIC_THREE_FIELD_OBJECT_LITERALS_SHARE_THE_SHAPE_SITE_SOURCE: &str = r#"
      var order = "";
      function value(item) { order += item; return item * 3; }
      function make() { return { first: value(1), second: value(2), third: value(3) }; }
      var result = make();
      print(order);
      print(Object.keys(result).join(","));
      print(result.first + "," + result.second + "," + result.third);
      print(Object.getOwnPropertyDescriptor(result, "second").enumerable);
    "#;

/// Every register of `window` is in the root map of the instruction at `pc` in `function_id`.
fn assert_window_registers_are_roots(
    program: &ResidualProgram,
    function_id: usize,
    pc: usize,
    window: crate::bytecode::RegisterWindow,
    mode: &str,
) {
    let root_map = program.register_root_mask(function_id as u32, pc).unwrap();
    let first = window.base.raw();
    for register in (first..first + window.count).map(Register::from_raw) {
        assert_ne!(
            root_map & crate::compile::liveness::register_bit(register.raw()),
            0,
            "{mode}: register {}",
            register.raw()
        );
    }
}

#[test]
fn static_three_field_object_literals_share_the_shape_site() {
    let source = STATIC_THREE_FIELD_OBJECT_LITERALS_SHARE_THE_SHAPE_SITE_SOURCE;
    let expected = ["123", "first,second,third", "3,6,9", "true"];
    for (mode, compile) in [
        (crate::vm::static_atoms::static_atom!("specialized"), Engine::specialize as fn(Atom, &str) -> _),
        (crate::vm::static_atoms::static_atom!("unspecialized"), Engine::specialize_unspecialized),
    ] {
        let program = compile(source, "static-object-literal.js").unwrap();
        program.compile_released();
        let (function_id, function) = function_named(&program, "make");
        let (pc, instruction) = function
            .code
            .iter()
            .copied()
            .enumerate()
            .find(|(_, instruction)| instruction.op() == Op::MakeObjectLiteral)
            .unwrap_or_else(|| panic!("{mode} compiler did not select the literal site"));
        let window = instruction.register_window();
        assert_eq!(window.count, 3, "{mode}");
        assert_window_registers_are_roots(&program, function_id, pc, window, mode);
        assert_eq!(
            program.object_sites[instruction.object_site_index()]
                .atoms
                .len(),
            3
        );

        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), expected, "{mode}");
    }
}
