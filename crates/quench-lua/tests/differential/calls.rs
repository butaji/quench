use super::assert_matches_lua;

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
