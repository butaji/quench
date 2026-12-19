//! End to end: Lua source through the compiler in QuenchCode to the VM.

use super::load::{install, load};
use crate::value::Value;
use crate::vm::{Args, Vm};
use std::cell::RefCell;

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// `print`, tab-separated, into OUT.
fn print(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    for i in 0..a.n {
        let s = vm.print_value(vm.arg(a, i));
        OUT.with_borrow_mut(|o| {
            if i > 0 {
                o.push(b'\t');
            }
            o.extend(s);
        });
    }
    OUT.with_borrow_mut(|o| o.push(b'\n'));
    Ok(0)
}

pub fn run(src: &str) -> Result<String, String> {
    let mut vm = Vm::new();
    crate::lib::open_all(&mut vm);
    vm.register_native("print", print);
    install(&mut vm)?;
    OUT.with_borrow_mut(Vec::clear);
    let shown = |vm: &mut Vm, e: Value| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    let f = load(&mut vm, src.as_bytes(), "t").map_err(|e| shown(&mut vm, e))?;
    vm.call(f, &[]).map_err(|e| shown(&mut vm, e))?;
    Ok(OUT.with_borrow(|o| String::from_utf8_lossy(o).into_owned()))
}

fn check(src: &str, want: &str) {
    assert_eq!(run(src).unwrap_or_else(|e| panic!("{e}\n--- in ---\n{src}")), want, "{src}");
}

#[test]
fn arithmetic_and_print() {
    check("print(1 + 2, 7 // 2, 2^10, 10 - 3 * 2)", "3\t3\t1024.0\t4\n");
}

#[test]
fn locals_assignment_and_control() {
    check("local a, b = 1, 2; a, b = b, a; print(a, b)", "2\t1\n");
    check("local o = {f = function(_, x) return x end} local q = 1 q = o:f(q) q = {q} print(q[1])", "1\n");
    check("local x = 0; for i = 1, 10 do x = x + i end; print(x)", "55\n");
    check("local x = 0; for i = 10, 1, -2 do x = x + i end; print(x)", "30\n");
    check("local i = 0; while i < 5 do i = i + 1; if i == 3 then break end end; print(i)", "3\n");
    check("local i = 0; repeat local j = i; i = i + 1 until j >= 4; print(i)", "5\n");
    check("local s = 0; if s > 1 then print('a') elseif s == 0 then print('b') else print('c') end", "b\n");
    check("print(1 < 2, 2 <= 1, 'a' == 'a', 3 ~= 3, not nil, 1 and 2, nil or 'x', false and 1)", "true\tfalse\ttrue\tfalse\ttrue\t2\tx\tfalse\n");
    check("local t = {}; for i = 1, 3 do t[i] = i * i end; print(#t, t[3])", "3\t9\n");
}

#[test]
fn tables_calls_and_closures() {
    check("local t = {1, 2, x = 'y', [10] = 'z'}; print(t[1], t[2], t.x, t[10], #t)", "1\t2\ty\tz\t2\n");
    check("local function f(...) return ... end; local t = {f(1, 2, 3)}; print(#t, f(4, 5))", "3\t4\t5\n");
    check("local function mk() local n = 0; return function() n = n + 1; return n end end; local c = mk(); c(); print(c())", "2\n");
    check("local o = {v = 3}; function o:get(k) return self.v + k end; print(o:get(4))", "7\n");
    check("local function fact(n) if n <= 1 then return 1 end return n * fact(n - 1) end print(fact(20))", "2432902008176640000\n");
    check("local fs = {}; for i = 1, 3 do fs[i] = function() return i end end; print(fs[1](), fs[3]())", "1\t3\n");
    check("local function t(n) if n == 0 then return 'done' end return t(n - 1) end print(t(100000))", "done\n");
    check("local a, b, c = (function() return 1, 2, 3 end)(); print(a, b, c)", "1\t2\t3\n");
    check("local function v(...) local a, b = ...; return a, b end print(v(7, 8))", "7\t8\n");
    check("print('a' .. 'b' .. 1 .. 2.5)", "ab12.5\n");
    check("local function it(t, i) i = i + 1 if t[i] then return i, t[i] end end for k, v in it, {10, 20}, 0 do print(k, v) end", "1\t10\n2\t20\n");
}

#[test]
fn folding_goto_and_errors() {
    check("print(-1, 2 * 3 + 1, 7 // 0.0, 1 / 2, ~0, 1 << 4)", "-1\t7\tinf\t0.5\t-1\t16\n");
    check("for i = 1, 3 do if i == 2 then goto continue end print(i) ::continue:: end", "1\n3\n");
    check("local i = 1 ::top:: if i <= 2 then print(i) i = i + 1 goto top end", "1\n2\n");
    assert_eq!(run("break").unwrap_err(), "t:1: break outside loop at line 1");
    assert_eq!(run("goto x").unwrap_err(), "t:1: no visible label 'x' for <goto> at line 1");
    assert_eq!(run("local x <const> = 1; x = 2").unwrap_err(), "t:1: attempt to assign to const variable 'x'");
    assert_eq!(run("::a:: ::a::").unwrap_err(), "t:1: label 'a' already defined on line 1");
    assert_eq!(run("goto f; local a; ::f:: print(a)").unwrap_err(), "t:1: <goto f> at line 1 jumps into the scope of local 'a'");
}



#[test]
fn installing_the_lua_compiler_again_returns_its_entry() {
    let mut vm = Vm::new();
    let first = crate::qc::native::luagen::install(&mut vm).unwrap_or_else(|_| panic!("first install"));
    let again = crate::qc::native::luagen::install(&mut vm).unwrap_or_else(|_| panic!("second install"));
    assert_eq!(first, again);
}
