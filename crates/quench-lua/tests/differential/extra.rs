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

#[test]
fn diff_37_floor_modulo_and_hot_positive_int() {
    assert_matches_lua(
        "floor_modulo",
        r#"
        local r = 0
        for i = 1, 80 do r = r + (i % 7) end
        local a = 5.0 % 0.0
        local ok = pcall(function() return 5 % 0 end)
        print(-7 % 3, 7 % -3, -7 % -3, 5.5 % 2, -5.5 % 2, ok, a ~= a, math.mininteger % -1, r)
    "#,
    );
}

#[test]
fn diff_38_nil_deletion_prototype_and_newindex_reactivity() {
    assert_matches_lua(
        "nil_proto_newindex",
        r#"
        local P = { x = 10 }
        P.__index = P
        local t = setmetatable({}, P)
        local function rd_x(o) return o.x end
        local function wr_x(o, v) o.x = v end
        t.x = 20
        local before = rd_x(t)
        t.x = nil
        local after_nil = rd_x(t)

        local function rd_foo(o) return o.foo end
        t.foo = 1
        t.foo = nil
        local acc = 0
        for i = 1, 40 do if rd_foo(t) == nil then acc = acc + 1 end end
        P.foo = 99
        for i = 1, 40 do acc = acc + rd_foo(t) end

        local hits, mt = 0, {}
        local o = setmetatable({}, mt)
        for i = 1, 30 do wr_x(o, i); wr_x(o, nil) end
        mt.__newindex = function() hits = hits + 1 end
        for i = 1, 10 do wr_x(o, i) end

        local d = { a = 1 }
        d.b = nil
        local cnt, ok_next = 0, pcall(next, d, "b")
        for _ in pairs(d) do cnt = cnt + 1 end
        print(before, after_nil, acc, hits, o.x, cnt, ok_next)
    "#,
    );
}

#[test]
fn diff_39_pairs_nil_and_multi_return_targets() {
    assert_matches_lua(
        "multi_ret_iter",
        r#"
        local m = { a = 10, b = 20, c = 30 }
        m.b = nil
        local keys, sum = {}, 0
        for k in pairs(m) do keys[#keys + 1] = k end
        table.sort(keys)
        for _, v in pairs(m) do sum = sum + v end

        local function it(_, s)
            if s < 3 then return s + 1, (s + 1) * 10, (s + 1) * 100 end
        end
        local s1, s2, s3 = 0, 0, 0
        for a, b, c in it, nil, 0 do
            s1, s2, s3 = s1 + a, s2 + b, s3 + c
        end
        local function ret3() return 7, 8, 9 end
        local x, y = ret3()
        local u, v
        u, v = ret3()
        print(table.concat(keys, ","), sum, s1, s2, s3, x, y, u, v)
    "#,
    );
}

#[test]
fn diff_40_oob_inline_array_and_index_fallback() {
    assert_matches_lua(
        "oob_inline_array",
        r#"
        local empty, one = {}, { 10 }
        local nils = 0
        for i = 1, 40 do
            if empty[0] == nil and empty[1] == nil and one[0] == nil and one[2] == nil and one[-1] == nil then
                nils = nils + 1
            end
        end
        local fallback = setmetatable({ 10 }, { __index = function(_, k) return k * 100 end })
        local sum = 0
        for i = 1, 40 do
            sum = sum + fallback[0] + fallback[1] + fallback[2]
        end
        print(nils, sum)
    "#,
    );
}

#[test]
fn diff_41_wave3_retained_nil_one_field_record_and_root_capture() {
    assert_matches_lua(
        "wave3_fixes",
        r#"
        local P = { x = 10 }
        P.__index = P
        local t = setmetatable({ x = nil, y = nil }, P)
        local r1, r2 = t.x, t.y
        P.y = 77
        local r3 = t.y

        local fn_mt = setmetatable({ k = nil }, { __index = function(_, k) return "fn_" .. k end })
        local r4 = fn_mt.k

        local mt = {}
        mt.__index = mt
        function mt:bump(d) self.v = self.v + d; return self.v end
        local acc = 0
        for i = 1, 50 do
            local rec = setmetatable({ v = i }, mt)
            acc = acc + rec:bump(2)
        end

        local top = 42
        local function tick(d)
            local y = (top * 3 + d) % 1000
            top = y
            return y
        end
        local s = 0
        for i = 1, 50 do s = s + tick(i) end
        print(r1, r2, r3, r4, acc, top, s)
    "#,
    );
}

#[test]
fn diff_42_string_method_site_reread_through_the_metatable() {
    // A string method site read again once specialized answers through the string metatable's
    // `__index` (the `string` table), not the metatable's own names (AWFY Json's `input:sub`).
    assert_matches_lua(
        "string_method_site_reread",
        r#"
        local function first(s) return s:sub(1, 1), s:len(), s:upper() end
        for i = 1, 8 do print(first("ab" .. i)) end
        local P = setmetatable({}, { __index = function() return nil end })
        print(("x"):rep(3), P.missing)
    "#,
    );
}

#[test]
fn diff_43_prototype_add_after_retained_nil() {
    assert_matches_lua(
        "proto_add_after_nil",
        r#"
        local C = {} C.__index = C
        local o = setmetatable({ n = 1, v = 2 }, C)
        o.n = nil
        function C:get() return self.v end
        local s = 0
        for i = 1, 50 do s = s + o:get() + (o.n or 0) end
        C.n = 7
        for i = 1, 50 do s = s + (o.n or 0) end
        local p = setmetatable({ w = 1 }, C)
        p.w = nil
        C.w = 3
        print(s, o.n, p.w)
    "#,
    );
}

#[test]
fn diff_44_plain_table_nil_store_site() {
    assert_matches_lua(
        "plain_nil_store",
        r#"
        local ts = {}
        for i = 1, 6 do ts[i] = { a = i, b = i * 2, c = 3 } end
        for k = 1, 40 do for i = 1, 6 do local t = ts[i]; t.b = nil; t.b = k end end
        for i = 1, 6 do ts[i].b = nil end
        local n = 0
        for i = 1, 6 do for _ in pairs(ts[i]) do n = n + 1 end end
        print(n, ts[1].b, rawget(ts[2], "b"), #ts)
    "#,
    );
}

#[test]
fn diff_48_version_global_and_constant_text_relations() {
    assert_matches_lua(
        "version_relations",
        r#"
        print(_VERSION, _G._VERSION, _VERSION < 'Lua 5.3', _VERSION >= 'Lua 5.4')
        print('a' < 'b', 'b' <= 'a', 'abc' > 'abd', 'z' >= 'z', 'Lua 5.4' == _VERSION)
        if _VERSION < 'Lua 5.3' then print('old') else print('new') end
    "#,
    );
}

#[test]
fn diff_49_assert_of_load_literal_chunk() {
    assert_matches_lua(
        "assert_load_literal",
        r#"
        print(assert(load'return function(a,b) return a & b end')()(6,3))
        print(assert(function() return 7 end)() , pcall(assert, nil))
    "#,
    );
}
