use super::assert_matches_lua;

#[test]
fn conditions_preserve_operand_order_and_lua_truth() {
    assert_matches_lua(
        "nested_logical_tests",
        r#"
        local function seen(label, v) io.write(label); return v, true end
        local function f(a, b, c)
            if not (seen('a', a) and (seen('b', b) or not seen('c', c))) then
                print('T')
            elseif a or error('unreachable') then
                print('F')
            end
            print(a and b or c)
        end
        f(nil, 1, 2)
        f(false, true, false)
        f(0, '', true)
        f('', false, false)
        f(true, nil, 0)
        "#,
    );
}

#[test]
fn negated_comparisons_keep_unordered_numbers_and_metamethods() {
    assert_matches_lua(
        "negated_comparison",
        r#"
        local nan = 0/0
        if not (nan < 1) and not (nan >= 1) then print('unordered') end
        local meta = {
            __lt = function(a,b) print(a.n,b.n); return 0 end,
            __le = function() error('wrong comparison') end
        }
        local a,b = setmetatable({n=1},meta), setmetatable({n=2},meta)
        if a < b or error('evaluated') then print('taken') end
        if not (a < b) then print('wrong') end
        "#,
    );
}

#[test]
fn short_circuit_loop_edges_preserve_closing_and_breaks() {
    assert_matches_lua(
        "loop_test_edges",
        r#"
        local n = 0
        local meta = {__close = function(t) print('close', t.i) end}
        while (n < 3 and not false) or n == 4 do
            local x <close> = setmetatable({i=n}, meta)
            n = n + 1
            if n == 2 and x.i == 1 then break end
        end
        repeat
            local x <close> = setmetatable({i=n}, meta)
            n = n + 1
        until n > 3 and x.i == 3
        print(n)
        "#,
    );
}

#[test]
fn repeat_closes_in_reverse_order_after_the_test_even_on_error() {
    assert_matches_lua(
        "repeat_close_order",
        r#"
        local n = 0
        local meta = {__close = function(t, err)
            print(t.id, n, err ~= nil)
            if t.id == 1 then n = n + 1 end
        end}
        local function run(fail)
            repeat
                local first <close> = setmetatable({id=1},meta)
                local last <close> = setmetatable({id=2},meta)
            until (fail and error('test', 0)) or n >= 1
        end
        run(false)
        print(pcall(run,true))
        "#,
    );
}
