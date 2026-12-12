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
