use super::assert_matches_lua;

#[test]
fn diff_15_numeric_for_boundaries_and_floats() {
    assert_matches_lua(
        "numeric_for",
        r#"
        local s1 = 0 for i = 1, 5 do s1 = s1 + i end
        local s2 = 0 for i = 5, 1, -2 do s2 = s2 + i end
        local s3 = 0 for i = 10, 1 do s3 = s3 + 1 end
        local s4 = 0 for x = 0.0, 1.0, 0.5 do s4 = s4 + x end
        local cnt = 0 for i = math.maxinteger - 2, math.maxinteger do cnt = cnt + 1 end
        print(s1, s2, s3, s4, cnt)
    "#,
    );
}

#[test]
fn static_counter_bounds_and_full_preparation_preserve_integer_identity() {
    assert_matches_lua(
        "counter_domains",
        r#"
        local function spans()
            local a,b,c,d
            for i=536870911,536870912 do a=i end
            for i=-536870911,-536870912,-1 do b=i end
            for i=-536870912,536870912,268435456 do c=i end
            for i=536870912,-536870912,-268435456 do d=i end
            return a,b,c,d
        end
        local function dynamic(first, last)
            local v
            for i=first,last do v=i end
            return v,math.type(v)
        end
        for j=1,2000 do assert(spans()==536870912) end
        print(spans())
        print(dynamic(1.5,3.5))
        print(dynamic(2147483647,2147483649))
        print(dynamic(9007199254740991,9007199254740993))
    "#,
    );
}

#[test]
fn bounded_expressions_keep_integer_and_float_representations() {
    assert_matches_lua(
        "bounded_expressions",
        r#"
        local function show(a) print(math.type(a), a) end
        for i = -1, 1 do
            show(i * 0)
            show(0 * i)
            show((i + 1) * (i - 1))
            show((i + 2147483647) + 1)
            show(i - 2147483647)
            show((i + 1) * 0.5)
            show((i * 536870912) * 8)
            show((i > 0 and i or -1) + 1)
            do local i = 2.0; show(i + 1) end
        end
        for j = 3, 1, -1 do
            for k = -1, 1 do show(j * k + 1) end
        end
        for n = 1, 2 do
            local function captured() return n + 1 end
            show(captured())
        end
    "#,
    );
}

#[test]
fn guarded_counter_limits() {
    assert_matches_lua(
        "guarded_counter_limits",
        r#"
        local function span(stop)
            local a, b
            for i=1,stop,2 do
                a = i * 3 + 1
                if i > 6 then break end
            end
            for i=-1,stop,-2 do
                b = i * 3 - 1
                if i < -6 then break end
            end
            return a,b,math.type(a),math.type(b)
        end
        for j = 1, 2000 do assert(span(5.7) == 16) end
        print(span(4.75))
        print(span(-4.75))
        print(span("5"))
        print(span("-5"))
        print(span(9007199254740993))
        print(span(-9007199254740993))
        print(span(0/0))
        print(span(1/0))
        print(span(-1/0))
    "#,
    );
}

#[test]
fn numeric_for_control_types() {
    assert_matches_lua(
        "numeric_for_control_types",
        r#"
        local function probe(start,limit,step)
            local n=0
            for i=start,limit,step do
                n=n+1
                print(math.type(i), i==i and i or "nan")
                if n == 3 then break end
            end
            print("count",n)
        end
        probe("1", 2, 1)
        probe(1, 2, "1")
        probe(1, "2", 1)
        probe(1, 2.75, 1)
        probe(1.0, 2.75, 1)
        probe(1.0, 0/0, 1)
        probe(1.0, 0/0, -1)
        probe(0/0, 2, 1)
        probe(1, 2, 0/0)
        probe(3, 2, 0/0)
    "#,
    );
}

#[test]
fn counted_edges_advance_once_across_allocations_and_widening() {
    assert_matches_lua(
        "counted_edges",
        r#"
        local function check(first, last, step)
            local expected, count = first, 0
            local slots = {}
            for i = first, last, step do
                assert(i == expected and math.type(i) == math.type(first))
                count = count + 1
                slots[count % 31 + 1] = {i}
                expected = expected + step
            end
            print(count, expected)
        end
        check(1, 50000, 1)
        check(50000, 1, -3)
        check(2147483646, 2147483650, 1)
        check(-2147483647, -2147483650, -1)
        check(1.0, 3.0, 0.5)
    "#,
    );
}

#[test]
fn constant_store_loops_resume_at_the_intercepted_index() {
    assert_matches_lua(
        "constant_store_edges",
        r#"
        local function write(t, first, last, step)
            for i = first, last, step do t[i] = true end
        end
        local calls = 0
        local proxy = setmetatable({}, {__newindex = function(t, k, v)
            assert(v and k == calls + 1)
            calls = calls + 1
            rawset(t, k, v)
        end})
        write(proxy, 1, 1500, 1)
        write(proxy, 1500, 1, -1)
        print(calls, proxy[1], proxy[1500])
        local t = {}
        write(t, 1, 10000, 1)
        write(t, 10000, 1, -2)
        write(t, 0, 5, 0.5)
        print(t[0], t[2.5], t[10000], t[10001])
    "#,
    );
}

#[test]
fn counted_stores_cover_only_the_writable_prefix() {
    assert_matches_lua(
        "counted_store_prefix",
        r#"
        local t = {}
        local function fill(a, first, last)
            for i = first, last do a[i] = true end
        end
        fill(t, 1, 32769)
        for i = 2, 32768, 2 do t[i] = nil end
        fill(t, 3, 32767)
        for i = 3, 32767 do assert(t[i] == true) end
        print(t[2], t[32768], t[32769], t[32770])
        local seen = {}
        setmetatable(t, {__newindex = function(a, i, v)
            seen[#seen + 1] = i
            rawset(a, i, v)
        end})
        fill(t, 1, 32770)
        print(#seen, seen[1], seen[2], seen[3])
        for i = 4, 32769 do t[i] = nil end
        print(t[3], t[4], t[32769], t[32770])
    "#,
    );
}

#[test]
fn strided_writes_preserve_the_last_increment_and_intercepted_keys() {
    assert_matches_lua(
        "strided_edges",
        r#"
        local function mark(t, k, limit, step)
            while k <= limit do
                t[k - 3] = false
                k = k + step
            end
            return k
        end
        local function strict(t, k, limit, step)
            while k < limit do
                t[k + 2] = true
                k = k + step
            end
            return k
        end
        local t = {}
        for i = 1, 40000 do t[i] = true end
        print(mark(t, 4, 40003, 3), t[1], t[2], t[39997], t[40000])
        for i = 1, 40000 do assert(t[i] == (i % 3 ~= 1)) end
        print(strict(t, 2, 39998, 3), t[4], t[39997], t[40000])
        print(mark(t, 0, 8, 2), t[-3], t[1], t[3], t[5])
        print(mark(t, 4, 6, 0.5), t[1.5], t[2.5])
        print(mark(t, 2147483645, 2147483647, 1), t[2147483644])
        local seen = {}
        local proxy = setmetatable({[1] = true}, {__newindex = function(a, i, v)
            seen[#seen + 1] = i
            if i == 10 then error('stop') end
            rawset(a, i, v)
        end})
        local ok = pcall(mark, proxy, 4, 25, 3)
        print(ok, #seen, seen[1], seen[2], seen[3], proxy[1], proxy[13])
    "#,
    );
}

#[test]
fn indexed_values_keep_their_numeric_kind_across_an_integer_fallback() {
    assert_matches_lua(
        "fallback_join",
        r#"
        local function magnitude(a)
            local i, n = 1, #a + 1
            local sum = 0
            while i <= n do
                local x = a[i] or 0
                if x < 0 then x = -x end
                sum = sum + x
                i = i + 1
            end
            return sum
        end
        print(magnitude({0,-3.0,0,-4.0}), magnitude({0,-3,0,-4}), magnitude({-3.5,0,4,0}))
    "#,
    );
}

#[test]
fn literal_and_register_stores_share_the_same_key_protocol() {
    assert_matches_lua(
        "store_protocol",
        r#"
        local function check(write)
            local calls = 0
            local a = setmetatable({}, {__newindex = function(t, k, v)
                calls = calls + 1
                rawset(t, k, v)
            end})
            write(a, true)
            write(a, true)
            print(calls, a[1], a[3])
        end
        check(function(a) for i = 1, 3 do a[i] = true end end)
        check(function(a, v) for i = 1, 3 do a[i] = v end end)
        check(function(a) local i = 1 while i <= 3 do a[i] = true i = i + 1 end end)
    "#,
    );
}
