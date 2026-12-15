//! The prelude a bundled benchmark runs before its modules: `_VERSION`, text relations, `assert` and `load` of a
//! literal chunk.
use super::assert_matches_lua;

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

#[test]
fn standard_libraries_share_their_exports_without_private_globals() {
    assert_matches_lua(
        "library_exports",
        r#"
        for _, name in ipairs({"math", "string", "table", "coroutine", "io", "os", "utf8"}) do
            assert(rawequal(_G[name], package.loaded[name]))
            assert(rawequal(require(name), _G[name]))
        end
        print(rawget(_G, "\0host:qlua_math_abs"), rawget(_G, "\0host:qlua_str_sub"))
        local abs, sub = math.abs, string.sub
        math.abs = function() return 7 end
        print(abs(-42), require("math").abs(-42), sub("abc", 2), ("abc"):sub(2))
        print(("3" + 4), getmetatable("").__index == string)
        print(type(coroutine.wrap), type(io.write), type(os.time), type(utf8.codes))
    "#,
    );
}

#[test]
fn raw_and_forwarded_reads_observe_pending_data_without_calling_hooks_on_rawget() {
    assert_matches_lua(
        "lazy_own_reads",
        r#"
        local forwarded = setmetatable({}, {__index = _G})
        local hidden = setmetatable({}, {__index = function() error("unexpected hook") end})
        for _, name in ipairs({"math", "table", "utf8", "coroutine", "string", "os", "io"}) do
            assert(rawget(hidden, name) == nil)
            local export = rawget(package.loaded, name)
            assert(type(export) == "table" and export == forwarded[name])
            assert(export == _G[name] and export == require(name))
        end
        print(math.floor(5.1), table.concat({"a","b"}), utf8.len("hello"), string.upper("ab"))
    "#,
    );
}

#[test]
fn iterator_identity_is_private_to_the_realm() {
    assert_matches_lua(
        "iterator_identity",
        r#"
        local step = ipairs({})
        local code = utf8.codes("a")
        _G["\0host:qlua_ipairs_next"] = false
        _G["\0host:qlua_utf8_next"] = false
        print(step == ipairs({1}), code == utf8.codes("b"))
        for k, v in ipairs({4, 7}) do print(k, v) end
        for k, v in utf8.codes("ab") do print(k, v) end
    "#,
    );
}

#[test]
fn lazy_globals_are_visible_on_first_iteration() {
    assert_matches_lua(
        "lazy_global_iteration",
        r#"
        local found = {}
        for k, v in pairs(_G) do
            if k == "pcall" or k == "xpcall" or k == "math" or k == "io" then
                assert(found[k] == nil)
                found[k] = v
            end
        end
        for _, k in ipairs({"pcall", "xpcall", "math", "io"}) do
            print(k, type(found[k]), found[k] == rawget(_G, k))
        end
    "#,
    );
}

#[test]
fn global_bodies_can_be_replaced_before_first_read() {
    assert_matches_lua(
        "replace_global_body",
        r#"
        local fn = function() return "replaced" end
        pcall = fn
        rawset(_G, "xpcall", nil)
        print(rawget(_G, "pcall") == fn, pcall(), type(xpcall))
    "#,
    );
}

#[test]
fn raw_replacement_changes_a_pending_accessor_to_data() {
    assert_matches_lua(
        "raw_replace_lazy_slot",
        r#"
        local fn = function() return 3 end
        rawset(_G, "pcall", fn)
        rawset(_G, "math", fn)
        print(rawget(_G, "pcall") == fn, pcall == fn, _G.pcall == fn)
        print(rawget(_G, "math") == fn, math == fn, _G.math == fn)
        print(pcall(), math())
    "#,
    );
}

#[test]
fn deleting_the_current_key_preserves_the_iteration_cursor() {
    assert_matches_lua(
        "delete_iteration_cursor",
        r#"
        local t = {1, 2, 3, x=1, y=2, z=3}
        local sum = 0
        for k, v in pairs(t) do
            sum = sum + v
            t[k] = nil
        end
        print(sum, next(t))
    "#,
    );
}

#[test]
fn returning_a_host_call_keeps_its_arguments_alive_across_recursive_frames() {
    assert_matches_lua(
        "recursive_host_escape",
        r#"
        local methods = {kind = "branch"}
        local function tree(depth)
            if depth == 0 then return setmetatable({value=1}, {}) end
            local child = tree(depth - 1)
            return setmetatable({left=child, right=child}, {__index=methods})
        end
        local root = tree(9)
        for i = 1, 9 do
            assert(root.kind == "branch" and root.left == root.right)
            root = root.left
        end
        print(root.value)
    "#,
    );
}
