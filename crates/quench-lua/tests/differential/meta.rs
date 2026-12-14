use super::assert_matches_lua;

#[test]
fn diff_45_string_metatable_index_table() {
    assert_matches_lua(
        "string_meta_index",
        r#"
        local s = "hello"
        local t = {}
        for i = 1, 3 do t[#t+1] = s:sub(1, i) end
        print(table.concat(t, ","), s.__index, type(s.upper), getmetatable("").__index == string)
        for i = 1, 3 do t[i] = s:len() end
        print(t[1], s.nothing)
        string.shout = function(x) return x:upper() .. "!" end
        for i = 1, 2 do print(s:shout()) end
        local old = string.sub
        string.sub = function() return "patched" end
        for i = 1, 2 do print(s:sub(1, 2)) end
        string.sub = old
        print(s:sub(2, 3))
        getmetatable("").__index = function(str, k) return k .. "@" .. str end
        for i = 1, 2 do print(s.foo, s.upper) end
        getmetatable("").__index = string
        print(s:rep(2), ("x").rep == string.rep)
    "#,
    );
}

#[test]
fn numeric_names_and_indices_survive_table_writes_and_hooks() {
    assert_matches_lua(
        "typed_table_keys",
        r#"
        local t = {11, 22, 33}
        rawset(t, "1", 44)
        print(t[1], t[1.0], t["1"], rawget(t, "1"))
        local keys = {1, "1", 2, "2", 0, "0", 1.5, false}
        for i = 1, 512 do
            local key = keys[1 + (i - 1) % #keys]
            t[key] = (t[key] or 0) + i
            if i % 11 == 0 then t[key] = nil end
        end
        for _, key in ipairs(keys) do print(type(key), key, rawget(t, key)) end
        local u = setmetatable({7}, {
            __index = function(_, k) return type(k) end,
            __newindex = function(o, k, v) rawset(o, k, v + 1) end
        })
        print(u[1], u["1"], u[2], u["2"])
        u["1"] = 9
        print(u[1], u["1"])
        u["1"] = nil
        print(u[1], u["1"])
    "#,
    );
}

#[test]
fn diff_46_metatabled_nil_store_then_prototype_gains_atom() {
    assert_matches_lua(
        "metatabled_nil_store",
        r#"
        local P = {} P.__index = P
        function P.new(v) return setmetatable({link = v, v = v}, P) end
        function P:drop() self.link = nil; return self.link end
        local objs, out = {}, {}
        for i = 1, 6 do objs[i] = P.new(i) end
        for k = 1, 40 do for i = 1, 6 do objs[i]:drop(); objs[i].link = k end end
        P.link = "proto"
        for i = 1, 6 do out[#out + 1] = tostring(objs[i]:drop()) end
        local late = P.new(9)
        out[#out + 1] = tostring(late:drop())
        function P:extra() return self.v * 2 end
        out[#out + 1] = tostring(P.new(4):extra())
        local n = 0
        for _ in pairs(objs[1]) do n = n + 1 end
        print(table.concat(out, ","), n, rawget(objs[2], "link"))
    "#,
    );
}

#[test]
fn diff_47_setmetatable_edges() {
    assert_matches_lua(
        "setmetatable_edges",
        r#"
        local A = {} A.__index = A
        function A.get(s) return "A" .. s.v end
        local B = {__index = function(t, k) return k .. "!" end}
        local out = {}
        for i = 1, 30 do
          local t = setmetatable({v = i}, A)
          out[#out + 1] = (i % 10 == 0) and t:get() or nil
        end
        local t = setmetatable({v = 1}, A)
        out[#out + 1] = tostring(setmetatable(t, B) == t) .. t.zz
        out[#out + 1] = tostring(setmetatable(t, nil) == t) .. tostring(getmetatable(t))
        local p = setmetatable({}, {__metatable = "locked"})
        out[#out + 1] = select(2, pcall(setmetatable, p, A))
        out[#out + 1] = tostring((pcall(setmetatable, 5, A)))
        out[#out + 1] = tostring((pcall(setmetatable, {}, 7)))
        out[#out + 1] = tostring(getmetatable(setmetatable({}, A)) == A)
        print(table.concat(out, " | "))
    "#,
    );
}

#[test]
fn diff_48_metatable_hooks_rewritten_after_attach() {
    assert_matches_lua(
        "metatable_hooks_rewritten_after_attach",
        r#"
        local M = {} M.__index = M
        function M.f() return "m" end
        local N = {} function N.f() return "n" end
        local out = {}
        for i = 1, 20 do out[#out + 1] = setmetatable({}, M).f() end
        M.__index = N
        out[#out + 1] = setmetatable({}, M).f()
        M.__index = function(t, k) return k .. "?" end
        out[#out + 1] = setmetatable({}, M).g
        local log = {}
        M.__newindex = function(t, k, v) log[#log + 1] = k end
        local t = setmetatable({}, M)
        t.a = 1
        rawset(M, "__newindex", nil)
        local u = setmetatable({}, M)
        u.b = 2
        rawset(M, "__index", M)
        out[#out + 1] = setmetatable({}, M).f()
        print(table.concat(out, ","), table.concat(log, ","), rawget(t, "a"), rawget(u, "b"))
    "#,
    );
}

#[test]
fn diff_49_load_of_literal_texts() {
    assert_matches_lua(
        "load_literal_texts",
        r#"
        local band = assert(load'--[[band]] return function (a, b) return a & b end')()
        local rshift = assert(load'return function (a, b) return a >> b end')()
        print(band(0xff, 0x0f), rshift(256, 4), load'return 1' ~= load'return 1')
        print(load'goto nowhere' == nil, load'return +' == nil, load'return load"return 7"'()())
        local load = function(text) return function() return #text end end
        print(load'return 1'())
    "#,
    );
}

#[test]
fn diff_50_error_location_of_command_line_chunk() {
    assert_matches_lua(
        "error_location_command_line",
        r#"
        local ok, msg = pcall(function() error("x") end)
        print(ok, msg)
        print(pcall(function() error("lvl0", 0) end))
    "#,
    );
}
