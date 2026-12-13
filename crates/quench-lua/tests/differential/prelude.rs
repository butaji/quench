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
