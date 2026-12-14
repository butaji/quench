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
