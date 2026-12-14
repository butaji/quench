//! Differential integration tests comparing `quench-lua` in every JIT mode byte-for-byte against `lua5.4`.

use std::process::{Command, Output};

const LUA_ORACLE: &str = "lua5.4";
const QUENCH_LUA: &str = env!("CARGO_BIN_EXE_quench-lua");

fn run_bin(bin: &str, args: &[&str]) -> Output {
    Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to execute {bin}: {e}"))
}

/// Check the default invocation as well as every explicit mode against the same oracle.
fn assert_matches_lua(case_name: &str, script: &str) {
    let ref_out = run_bin(LUA_ORACLE, &["-e", script]);
    let modes = quench_runtime::JitMode::FLAGGED.map(|(_, flag)| flag);
    for flag in std::iter::once("default").chain(modes) {
        let args = [flag, "-e", script];
        let test_out = run_bin(QUENCH_LUA, &args[usize::from(flag == "default")..]);
        assert_eq!(
            ref_out.status.success(),
            test_out.status.success(),
            "[{case_name} {flag}] status mismatch\nref stderr: {}\ntest stderr: {}",
            String::from_utf8_lossy(&ref_out.stderr),
            String::from_utf8_lossy(&test_out.stderr),
        );
        assert_eq!(
            test_out.stdout,
            ref_out.stdout,
            "[{case_name} {flag}] stdout mismatch\nexpected:\n{}\ngot:\n{}",
            String::from_utf8_lossy(&ref_out.stdout),
            String::from_utf8_lossy(&test_out.stdout),
        );
    }
}

#[test]
fn diff_01_integers_floats_and_limits() {
    assert_matches_lua("ints_floats", r#"
        print(math.type(1), math.type(1.0), math.type(1 + 2), math.type(1 + 2.0))
        print(7 // 2, -7 // 2, 7.0 // 2, -7 // 2.0, 7 % 3, -7 % 3, 2 ^ 10)
        print(math.maxinteger, math.mininteger, math.maxinteger + 1 == math.mininteger)
        print(-0.0, 1.0 / 0.0, -1.0 / 0.0, 0x1.8p3, 0xff)
    "#);
}

#[test]
fn diff_02_bitwise_and_coercions() {
    assert_matches_lua("bitwise_coercions", r#"
        print(0xf0 & 0x3c, 0xf0 | 0x0f, 0xff ~ 0x0f, 1 << 4, -8 >> 1, ~0)
        print("10" + 5, "0x10" + 1, "3.5" * 2, 10 .. 20)
        print(10 // "3", -10 & 7)
    "#);
}

#[test]
fn diff_03_truthiness_logic_and_precedence() {
    assert_matches_lua("truthiness_logic", r#"
        local function t(v) return v and "T" or "F" end
        print(t(nil), t(false), t(true), t(0), t(""), t(0.0), t({}))
        print(not nil, not false, not 0, not "")
        print(false or 0 and "" or "x", (nil or 42) .. "!")
    "#);
}

#[test]
fn diff_04_strings_bytes_and_ordering() {
    assert_matches_lua("string_bytes", r#"
        local s = "a\0b\255c"
        print(#s, s:byte(1, -1))
        print("abc" < "abd", "a\0b" < "a\1b", "\255" > "\1")
        print(("ha"):rep(3, "-"), ("abcdef"):sub(2, -2), ("abc"):reverse())
        print(("AbC12"):lower(), ("AbC12"):upper(), string.char(65, 0, 66):len())
    "#);
}

#[test]
fn diff_05_tables_constructors_and_raw() {
    assert_matches_lua("tables_raw", r#"
        local function pair() return 10, 20 end
        local t = { "a", x = 9, "b", [4] = 40, pair() }
        print(t[1], t[2], t.x, t[4], t[3], rawlen(t))
        rawset(t, 1, "A"); rawset(t, "z", 99)
        print(rawget(t, 1), rawget(t, "z"), rawequal(t, t), rawequal(t, {}))
        t["1"] = "named"
        print(t[1], t["1"], rawget(t, "1"), t[1.0])
        rawset(t, "1", "updated")
        print(t[1], t["1"])
        t["1"] = nil
        print(t[1], t["1"])
    "#);
}

#[test]
fn diff_06_metatables_index_newindex_call() {
    assert_matches_lua("meta_access_call", r#"
        local proto = { a = 11 }
        local log = {}
        local t = setmetatable({}, {
            __index = proto,
            __newindex = function(tbl, k, v) log[#log + 1] = tostring(k) .. "=" .. tostring(v); rawset(tbl, k, v) end,
            __call = function(_, x, y) return x * 10 + y end,
        })
        t.b = 22
        print(t.a, t.b, t(3, 4), log[1])
        local backing = {}
        local proxy = setmetatable({}, { __index = function(_, k) return backing[k] or k .. "!" end, __newindex = backing })
        proxy.k = 77
        print(proxy.k, proxy.miss, backing.k)
    "#);
}

#[test]
fn diff_07_metamethod_arithmetic_and_bitwise() {
    assert_matches_lua("meta_arith", r#"
        local mt
        mt = {
            __add = function(a, b) return setmetatable({ v = a.v + b.v }, mt) end,
            __sub = function(a, b) return setmetatable({ v = a.v - b.v }, mt) end,
            __mul = function(a, b) return setmetatable({ v = a.v * b.v }, mt) end,
            __div = function(a, b) return setmetatable({ v = a.v / b.v }, mt) end,
            __idiv = function(a, b) return setmetatable({ v = a.v // b.v }, mt) end,
            __mod = function(a, b) return setmetatable({ v = a.v % b.v }, mt) end,
            __pow = function(a, b) return setmetatable({ v = a.v ^ b.v }, mt) end,
            __unm = function(a) return setmetatable({ v = -a.v }, mt) end,
            __band = function(a, b) return setmetatable({ v = a.v & b.v }, mt) end,
            __bor = function(a, b) return setmetatable({ v = a.v | b.v }, mt) end,
            __bxor = function(a, b) return setmetatable({ v = a.v ~ b.v }, mt) end,
            __bnot = function(a) return setmetatable({ v = ~a.v }, mt) end,
            __shl = function(a, b) return setmetatable({ v = a.v << b.v }, mt) end,
            __shr = function(a, b) return setmetatable({ v = a.v >> b.v }, mt) end,
        }
        local function V(x) return setmetatable({ v = x }, mt) end
        print((V(7)+V(3)).v, (V(7)-V(3)).v, (V(7)*V(3)).v, (V(9)/V(2)).v, (V(9)//V(2)).v, (V(9)%V(4)).v, (V(2)^V(5)).v, (-V(6)).v)
        print((V(12)&V(10)).v, (V(12)|V(3)).v, (V(12)~V(5)).v, (~V(0)).v, (V(3)<<V(2)).v, (V(16)>>V(2)).v)
    "#);
}

#[test]
fn diff_08_metamethod_concat_len_cmp_pairs() {
    assert_matches_lua("meta_cmp_pairs", r#"
        local mt = {
            __concat = function(a, b) return a.s .. ":" .. b.s end,
            __len = function(a) return #a.s + 100 end,
            __eq = function(a, b) return a.n == b.n end,
            __lt = function(a, b) return a.n < b.n end,
            __le = function(a, b) return a.n <= b.n end,
            __tostring = function(a) return "Obj(" .. a.s .. ")" end,
            __metatable = "locked",
        }
        local a = setmetatable({ s = "hi", n = 2 }, mt)
        local b = setmetatable({ s = "ok", n = 3 }, mt)
        local c = setmetatable({ s = "dup", n = 2 }, mt)
        print(a .. b, #a, a == c, a == b, a < b, a <= c, a <= b, tostring(a), getmetatable(a))
        local pt = setmetatable({ 10, 20 }, { __pairs = function() local i = 0 return function() i = i + 1 if i <= 2 then return i, i * 5 end end end })
        for k, v in pairs(pt) do print(k, v) end
    "#);
}

#[test]
fn diff_09_closures_and_loop_upvalue_cloning() {
    assert_matches_lua("closures_loops", r#"
        local fns = {}
        for i = 1, 4 do fns[i] = function(d) return i + d end end
        local wfns, w = {}, 1
        while w <= 3 do local c = w * 10; wfns[w] = function() return c end; w = w + 1 end
        local rfns, r = {}, 1
        repeat local k = r * 100; rfns[r] = function() return k end; r = r + 1 until r > 2
        local gfns = {}
        for idx, val in ipairs({"x", "y"}) do gfns[idx] = function() return idx .. val end end
        print(fns[1](0), fns[4](0), wfns[1](), wfns[3](), rfns[1](), rfns[2](), gfns[1](), gfns[2]())
    "#);
}

#[test]
fn diff_10_recursive_local_functions_and_upvalues() {
    assert_matches_lua("local_fn_upvalues", r#"
        local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
        local even, odd
        even = function(n) if n == 0 then return true end return odd(n - 1) end
        odd = function(n) if n == 0 then return false end return even(n - 1) end
        local function make_acc(init)
            local x = init
            return function(d) x = x + d return x end
        end
        local a1, a2 = make_acc(10), make_acc(20)
        print(fib(10), even(14), odd(14), a1(3), a1(4), a2(5))
    "#);
}

#[test]
fn diff_11_varargs_and_multiret_adjustment() {
    assert_matches_lua("varargs_multiret", r##"
        local function zero() end
        local function three() return 10, 20, 30 end
        local function var(a, ...) print("c", select("#", ...), ...); return a, ... end
        local x, y = zero(), 1
        local p, q, r, s = 1, three()
        local u, v = (three())
        print(x, y, p, q, r, s, u, v)
        local a, b, c, d = var(5, three())
        print(a, b, c, d)
        local function fwd(n, ...) if n == 0 then return ... end return fwd(n - 1, 9, ...) end
        print(fwd(2, three()))
    "##);
}

#[test]
fn diff_12_proper_tail_calls_deep() {
    assert_matches_lua("ptc_100k", r#"
        local function count(n, acc)
            if n == 0 then return acc end
            return count(n - 1, acc + 1)
        end
        local ping, pong
        ping = function(n) if n == 0 then return "ok" end return pong(n - 1) end
        pong = function(n) if n == 0 then return "no" end return ping(n - 1) end
        print(count(100000, 0), ping(100000))
    "#);
}

#[test]
fn diff_13_coroutines_basic_and_wrap() {
    assert_matches_lua("co_basic", r#"
        local co = coroutine.create(function(a, b)
            print("s", a, b, coroutine.isyieldable())
            local r1, r2 = coroutine.yield(a + b, "y1")
            print("r", r1, r2)
            return 99, 100
        end)
        print(coroutine.status(co), coroutine.isyieldable())
        local ok1, x1, x2 = coroutine.resume(co, 3, 4)
        print(ok1, x1, x2, coroutine.status(co))
        local ok2, y1, y2 = coroutine.resume(co, "hi", "there")
        print(ok2, y1, y2, coroutine.status(co))
        local ok3, err = coroutine.resume(co)
        print(ok3, coroutine.status(co))
        local w = coroutine.wrap(function(n) coroutine.yield(n + 1) return n + 2 end)
        print(w(10), w())
    "#);
}

#[test]
fn diff_14_coroutines_across_pcall_xpcall_ipairs() {
    assert_matches_lua("co_pcall_ipairs", r#"
        local co = coroutine.create(function()
            local ok, v = pcall(function()
                for i, x in ipairs({10, 20}) do
                    coroutine.yield(i * 100 + x)
                end
                return 777
            end)
            return ok, v
        end)
        print(coroutine.resume(co))
        print(coroutine.resume(co))
        print(coroutine.resume(co))
        local co2 = coroutine.create(function()
            return xpcall(function() coroutine.yield("mid") error("boom") end, function(e) return "handled:" .. tostring(e) end)
        end)
        print(coroutine.resume(co2))
        print(coroutine.resume(co2))
    "#);
}

#[test]
fn diff_16_generic_for_break_repeat_goto() {
    assert_matches_lua("control_flow", r#"
        local sum = 0
        for i = 1, 10 do
            if i == 4 then goto skip end
            if i == 8 then break end
            sum = sum + i
            ::skip::
        end
        local x = 0
        repeat
            local done = x >= 3
            x = x + 1
        until done
        print(sum, x)
    "#);
}

#[test]
fn diff_17_const_and_close_order_and_errors() {
    assert_matches_lua("const_and_close", r#"
        local log = {}
        local function mk(id, ret_err)
            return setmetatable({}, { __close = function(_, err)
                log[#log + 1] = id .. ":" .. tostring(err ~= nil)
                if ret_err then error("close_" .. id, 0) end
            end })
        end
        local function f()
            local a <const> = 42
            local c1 <close> = mk("c1", false)
            local c2 <close> = mk("c2", false)
            local function ret() return a, 99 end
            return ret()
        end
        local r1, r2 = f()
        local ok = pcall(function()
            local c3 <close> = mk("c3", true)
            error("body", 0)
        end)
        print(r1, r2, ok, table.concat(log, ","))
    "#);
}

#[path = "differential/conditions.rs"]
mod conditions;

#[path = "differential/extra.rs"]
mod extra;

#[path = "differential/meta.rs"]
mod meta;

#[test]
fn method_call_preserves_receiver_across_argument_effects() {
    assert_matches_lua("receiver_window", r#"
        local count = 0
        local t = { key = 7 }
        function t:pair(a, b) return self.key, a, b end
        local function receiver()
            count = count + 1
            return t
        end
        local function replace()
            t = { key = 9, pair = t.pair }
            return t.key
        end
        local function values() return 11, 12 end
        print(receiver():pair(replace(), 10))
        print(receiver():pair(values()))
        local function invoke(f, x, y)
            local a, b = f(x, y)
            return f(b, a)
        end
        local function swap(a, b) return b, a end
        for i = 1, 20 do
            local a, b = invoke(swap, i, i + 1)
            assert(a == i and b == i + 1)
        end
        print(count)
    "#);
}

#[test]
fn library_members_are_stable_and_have_no_private_global_aliases() {
    assert_matches_lua("library_members", r#"
        local abs = math.abs
        print(abs == math.abs, abs(-42), string.sub("code", 2))
        print(rawget(_G, "\0host:qlua_math_abs"), rawget(_G, "\0host:qlua_str_sub"))
        math.abs = function() return 7 end
        print(abs(-8), math.abs(-8), type(coroutine.wrap), type(utf8.codes))
    "#);
}
#[path = "differential/numeric_for.rs"]
mod numeric_for;

#[path = "differential/prelude.rs"]
mod prelude;

#[test]
fn hot_loop_preserves_return_arity_and_side_effects() {
    assert_matches_lua(
        "hot_return_arity",
        r#"
        local function run(t, n)
            for i = 1, 8 do
                t[i] = t[i] + n
            end
            if n < 0 then return nil end
        end
        local t = {0,0,0,0,0,0,0,0}
        for i = 1, 2000 do run(t, 1) end
        print(select('#', run(t, 1)), select('#', run(t, -1)))
        print(t[1], t[8], select('#', run(t, 0)))
    "#,
    );
}

#[test]
fn cached_record_fields_survive_storage_changes() {
    assert_matches_lua(
        "record_storage",
        r#"
        local function read(t)
            local a,b,c,d,e,f
            for i=1,3 do a,b,c,d,e,f=t.a,t.b,t.c,t.d,t.e,t.f end
            return a,b,c,d,e,f
        end
        local t={a=-17,b=19,c=false,d=true,e="five",f=42}
        for i=1,5000 do
            local a,b,c,d,e,f=read(t)
            assert(a==-17 and b==19 and c==false and d and e=="five" and f==42)
        end
        print(read(t))
        t.b=2.5
        print(read(t))
        t.e=nil
        print(read(t))
        t.f={x=1}
        t.a=t.f.x
        print((read(t)))
    "#,
    );
}

#[test]
fn call_inputs_survive_lookup_reassignment_and_multivalue_arguments() {
    assert_matches_lua(
        "call_inputs",
        r#"
        local f = function(x) return "old", x end
        local function replace()
            f = function(x) return "new", x end
            return 42
        end
        print(f((replace())))
        print(f(7))
        local count = 0
        local function receiver()
            count = count + 1
            return setmetatable({id=count}, {__index=function(t, key)
                print("lookup", key, t.id)
                return function(self, ...) print(self.id, ...) end
            end})
        end
        local function pair() print("pair"); return 8, 9 end
        receiver():zero()
        receiver():one((pair()))
        receiver():many(7, pair())
        local function forward(...) return receiver():forward(...) end
        forward("a", nil, "b")
        print(count)
    "#,
    );
}

#[test]
fn return_values_are_packed_before_close_runs() {
    assert_matches_lua(
        "packed_close",
        r#"
        local function tail() print("tail"); return nil, 13 end
        local function run()
            local guard <close> = setmetatable({}, {__close=function() print("close") end})
            return 11, tail()
        end
        print(run())
    "#,
    );
}
