use super::{LUA_ORACLE, QUENCH_LUA, assert_matches_lua, run_bin};

#[test]
fn diff_18_string_format_specifiers() {
    assert_matches_lua(
        "string_format",
        r#"
        print(string.format("%d %i %u %o %x %X", -5, 42, 42, 65, 255, 255))
        print(string.format("%+06d|%-6d|%6s|%.3s", 7, 7, "ab", "abcdef"))
        print(string.format("%.2f %.1e %g %c %% %q", 3.14159, 123.4, 1.5, 65, "a\nb\"c"))
    "#,
    );
}

#[test]
fn diff_19_string_patterns_find_match_gmatch_gsub() {
    assert_matches_lua(
        "string_patterns",
        r#"
        print(string.find("hello world", "w%a+"))
        print(string.find("a+b", "+", 1, true))
        print(string.match("k=123; m=456", "(%a+)=(%d+)"))
        print(string.match("(a(b)c)", "%b()"))
        local gm = {} for w in string.gmatch("one two three", "%a+") do gm[#gm + 1] = w end
        local g1, n1 = string.gsub("hello world", "(%a+)", "[%1]")
        local g2, n2 = string.gsub("abc123", "%d+", function(d) return tostring(tonumber(d) * 2) end)
        local g3, n3 = string.gsub("xy", ".", { x = "X" })
        print(table.concat(gm, ","), g1, n1, g2, n2, g3, n3)
    "#,
    );
}

#[test]
fn diff_20_table_library_and_sort() {
    assert_matches_lua(
        "table_lib",
        r#"
        local t = { 5, 1, 4, 2, 3 }
        table.sort(t)
        print(table.concat(t, ","))
        table.sort(t, function(a, b) return a > b end)
        table.insert(t, 2, 99)
        local rem = table.remove(t, 3)
        print(rem, table.concat(t, ",", 2, 5))
        local p = table.pack(10, nil, 30)
        print(p.n, table.unpack(p, 1, p.n))
        local dst = { 0, 0, 0 }
        table.move({ 7, 8 }, 1, 2, 2, dst)
        print(dst[1], dst[2], dst[3])
    "#,
    );
}

#[test]
fn diff_21_math_and_utf8_library() {
    assert_matches_lua(
        "math_utf8",
        r#"
        print(math.abs(-9), math.floor(-2.3), math.ceil(-2.3), math.tointeger(5.0), math.tointeger(5.5))
        print(math.min(3, -1, 5), math.max(3, -1, 5), math.ult(-1, 1), math.ult(1, -1))
        print(math.fmod(7, 3), math.modf(3.75))
        local s = utf8.char(65, 233, 0x1F600)
        print(utf8.len(s), utf8.codepoint(s, 1, #s))
        local out = {}
        for p, c in utf8.codes(s) do out[#out + 1] = p .. ":" .. c end
        print(table.concat(out, ","))
    "#,
    );
}

#[test]
fn diff_22_load_custom_env_and_select_pcall() {
    assert_matches_lua(
        "load_env_select",
        r##"
        local env = { x = 10, mul = function(a, b) return a * b end }
        local fn = assert(load("return mul(x, 3)", "=(mem)", "t", env))
        print(fn())
        print(select("#", 1, nil, 3), select(2, "a", "b", "c"), select(-1, 10, 20, 30))
        print(tonumber("ff", 16), tonumber("1010", 2), tonumber("bad"))
        local ok, res = pcall(error, { code = 7 })
        print(ok, res.code)
    "##,
    );
}

#[test]
fn diff_23_global_and_local_eval_order() {
    assert_matches_lua(
        "eval_order",
        r#"
        local a, b = 1, 2
        a, b = b, a
        local t = { 10, 20 }
        local i = 1
        i, t[i] = 2, 99
        print(a, b, i, t[1], t[2])
    "#,
    );
}

#[test]
fn diff_24_goto_forward_into_scope_and_out_of_close() {
    assert_matches_lua(
        "goto_close",
        r#"
        local closed = 0
        do
            local x <close> = setmetatable({}, { __close = function() closed = closed + 1 end })
            goto out
        end
        ::out::
        print(closed)
    "#,
    );
}

#[test]
fn diff_25_long_strings_and_escapes() {
    assert_matches_lua(
        "long_strings",
        r#"
        local a = [=[line1
line2]=]
        local b = "\x41\066\u{43}\z
            D"
        print(#a, a == "line1\nline2", b)
    "#,
    );
}

#[test]
fn diff_26_nested_closures_and_for_in_close_slot() {
    assert_matches_lua(
        "for_in_close",
        r#"
        local closed = 0
        local cls = setmetatable({}, { __close = function() closed = closed + 1 end })
        local function iter()
            local i = 0
            return function(_, _)
                i = i + 1
                if i <= 2 then return i, i * 10 end
            end, nil, nil, cls
        end
        for k, v in iter() do print(k, v) end
        print("closed", closed)
    "#,
    );
}

#[test]
fn diff_27_table_pairs_and_next_iteration() {
    assert_matches_lua(
        "pairs_next",
        r#"
        local t = { 10, 20, 30 }
        t[2] = nil
        print(t[1], t[2], t[3], rawlen(t))
        local count = 0
        for k, v in pairs({ a = 1, b = 2, c = 3 }) do count = count + v end
        print(count, next({}))
    "#,
    );
}

#[test]
fn diff_28_xpcall_error_handler_chain() {
    assert_matches_lua(
        "xpcall_chain",
        r#"
        local ok1, r1 = xpcall(function(x) return x + 1, x + 2 end, function(e) return "err:" .. e end, 10)
        local ok2, r2 = xpcall(function() error("boom", 0) end, function(e) return "caught:" .. e end)
        local ok3, r3 = xpcall(function() error("first", 0) end, function() error("second", 0) end)
        print(ok1, r1, ok2, r2, ok3, r3)
    "#,
    );
}

#[test]
fn diff_29_coroutine_running_status_and_error() {
    assert_matches_lua(
        "co_running_status",
        r#"
        local main_co, is_main = coroutine.running()
        local co = coroutine.create(function()
            local cur, m = coroutine.running()
            print("inside", type(cur), m, coroutine.status(main_co))
            error("co_fail", 0)
        end)
        print("main", type(main_co), is_main, coroutine.status(co))
        local ok, err = coroutine.resume(co)
        print(ok, err, coroutine.status(co))
    "#,
    );
}

#[test]
fn diff_30_method_calls_and_self_binding() {
    assert_matches_lua(
        "method_calls",
        r#"
        local C = {}
        function C:new(v) return setmetatable({ v = v }, { __index = C }) end
        function C:add(a, b) self.v = self.v + a + b return self end
        local o = C:new(10):add(2, 3):add(4, 5)
        print(o.v)
    "#,
    );
}

#[test]
fn diff_31_and_or_short_circuit_side_effects() {
    assert_matches_lua(
        "short_circuit",
        r#"
        local calls = 0
        local function hit(v) calls = calls + 1 return v end
        local r1 = false and hit(1)
        local r2 = 0 and hit(2)
        local r3 = "" or hit(3)
        local r4 = nil or hit(4)
        print(r1, r2, r3, r4, calls)
    "#,
    );
}

#[test]
fn diff_32_division_zero_nan_and_relational() {
    assert_matches_lua(
        "nan_div_rel",
        r#"
        local nan = 0.0 / 0.0
        print(nan == nan, nan < 1, nan <= 1, not (nan < 1), 1 == 1.0, 1 < 1.5, -1 < 0.0)
        print("10" == 10, nil == false, {} == {})
    "#,
    );
}

#[test]
fn diff_33_multi_level_upvalues_and_vararg_closure() {
    assert_matches_lua(
        "multi_level_upval",
        r##"
        local function outer(a, ...)
            local b = select("#", ...)
            return function(c)
                return function() return a + b + c end
            end
        end
        print(outer(100, "x", "y", "z")(5)())
    "##,
    );
}

#[test]
fn diff_34_repeat_until_and_nested_breaks() {
    assert_matches_lua(
        "nested_breaks",
        r#"
        local total = 0
        for i = 1, 5 do
            local j = 0
            while j < 5 do
                j = j + 1
                if j == 3 then break end
                total = total + i * 10 + j
            end
            if i == 3 then break end
        end
        print(total)
    "#,
    );
}

#[test]
fn diff_35_script_file_and_arg_table() {
    let tmp = std::env::temp_dir().join("quench_lua_diff_35.lua");
    std::fs::write(&tmp, "print(#arg, arg[1], arg[2], arg[3])\n").unwrap();
    let path = tmp.to_str().unwrap();
    let ref_out = run_bin(LUA_ORACLE, &[path, "alpha", "beta", "gamma"]);
    let test_out = run_bin(QUENCH_LUA, &["--no-jit", path, "alpha", "beta", "gamma"]);
    let _ = std::fs::remove_file(&tmp);
    assert!(ref_out.status.success() && test_out.status.success());
    assert_eq!(test_out.stdout, ref_out.stdout);
}

#[test]
fn diff_36_nested_numeric_for_register_liveness() {
    assert_matches_lua(
        "nested_numeric_for",
        r#"
        local out = {}
        for i = 1, 6 do
            local a = 0
            for j = 1, i do a = a + i * 10 + j end
            out[i] = a
        end
        local desc = {}
        for i = 5, 1, -2 do
            local acc = 0
            for j = i, 1, -1 do acc = acc + i * 10 + j end
            desc[#desc + 1] = acc
        end
        print(table.unpack(out))
        print(table.unpack(desc))
    "#,
    );
}
