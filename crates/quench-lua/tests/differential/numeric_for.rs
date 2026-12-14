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
