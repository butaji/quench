//! Integration coverage for repeated calls to the generated native Lua compiler.

use ql::{Vm, lua::load};

fn vm() -> Vm {
    let mut vm = Vm::new();
    ql::lib::open_all(&mut vm);
    load::install(&mut vm).expect("install native Lua generator");
    vm
}

fn run(vm: &mut Vm, source: &str) -> i64 {
    let proto = load::compile(vm, source.as_bytes(), "=generated").expect("compile Lua source");
    // SAFETY: compilation built the prototype's constants in this VM, and it is loaded immediately.
    let chunk = unsafe { vm.load_unchecked(Box::new(proto)) };
    // SAFETY: the function was just loaded by this VM and is supplied directly to its call.
    let values = unsafe { vm.call_unchecked(chunk, &[]) }.expect("run generated Lua chunk");
    assert_eq!(values.len(), 1);
    values[0].as_int()
}

#[test]
fn repeated_generation_survives_collection_and_keeps_each_program() {
    let mut vm = vm();
    for i in 1..=40 {
        let source = format!("local x = {i}; return x * 7 + 3");
        assert_eq!(run(&mut vm, &source), i * 7 + 3);
        vm.collect_soon();
    }
}

#[test]
fn nontrivial_generated_program_runs_after_other_generations() {
    let mut vm = vm();
    assert_eq!(run(&mut vm, "return 11"), 11);
    let source = r#"
        local function make(seed)
            local n = seed
            return function(step)
                n = n + step
                return n
            end
        end
        local next = make(4)
        local total = 0
        for i = 1, 5 do
            total = total + next(i)
        end
        return total
    "#;
    assert_eq!(run(&mut vm, source), 55);
    assert_eq!(run(&mut vm, "return 23"), 23);
}

#[test]
fn compile_errors_do_not_poison_later_generations() {
    let mut vm = vm();
    let error = load::compile(&mut vm, b"break", "=bad-chunk").expect_err("reject break outside loop");
    // SAFETY: the compiler error belongs to this VM and is formatted immediately.
    assert!(!unsafe { vm.print_value_unchecked(error) }.is_empty());
    assert_eq!(run(&mut vm, "local x = 8; return x * x"), 64);

    let error =
        load::compile(&mut vm, b"local x <const> = 1; x = 2", "=bad-const").expect_err("reject const assignment");
    // SAFETY: the compiler error belongs to this VM and is formatted immediately.
    assert!(!unsafe { vm.print_value_unchecked(error) }.is_empty());
    assert_eq!(run(&mut vm, "return 5 + 6"), 11);
}

#[test]
fn one_reused_vm_can_generate_and_run_after_explicit_collection_requests() {
    let mut vm = vm();
    for (source, expected) in [
        ("local t = {2, 3, 5}; return t[1] + t[2] + t[3]", 10),
        (
            "local function f(n) if n < 2 then return n end return f(n - 1) + f(n - 2) end return f(10)",
            55,
        ),
        ("return 19", 19),
    ] {
        assert_eq!(run(&mut vm, source), expected);
        vm.collect_soon();
    }
}
