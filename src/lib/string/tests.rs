//! The `string` functions through the VM's call API, against lua5.4's results.

use crate::value::Value;
use crate::vm::Vm;

/// A call argument: text, an integer or a float.
enum A {
    S(&'static str),
    I(i64),
    F(f64),
}

/// Calls `string.<name>` with `args`; the results printed as lua5.4 prints them, tab-separated.
fn call(vm: &mut Vm, name: &str, args: &[A]) -> Result<String, String> {
    let lib = vm.get_global("string");
    let key = vm.string(name.as_bytes());
    let f = vm.get(lib, key);
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            A::S(s) => vm.string(s.as_bytes()),
            A::I(i) => vm.int(*i),
            A::F(x) => Value::float(*x),
        })
        .collect();
    match vm.call(f, &vals) {
        Ok(rs) => Ok(rs.iter().map(|&r| String::from_utf8_lossy(&vm.print_value(r)).into_owned()).collect::<Vec<_>>().join("\t")),
        Err(e) => Err(String::from_utf8_lossy(&vm.print_value(e)).into_owned()),
    }
}

#[test]
fn string_functions_match_lua() {
    let cases: Vec<(&str, Vec<A>, &str)> = vec![
        ("sub", vec![A::S("hello world"), A::I(1), A::I(5)], "hello"),
        ("sub", vec![A::S("hello world"), A::I(-5)], "world"),
        ("sub", vec![A::S("hello world"), A::I(-100), A::I(3)], "hel"),
        ("sub", vec![A::S("hello world"), A::I(5), A::I(2)], ""),
        ("sub", vec![A::S("hello world"), A::I(3), A::I(-3)], "llo wor"),
        ("sub", vec![A::I(1234), A::I(2), A::I(3)], "23"),
        ("len", vec![A::S("\0a\0")], "3"),
        ("byte", vec![A::S("hello world"), A::I(2), A::I(4)], "101\t108\t108"),
        ("byte", vec![A::S("hello world"), A::I(100)], ""),
        ("char", vec![A::I(72), A::I(105), A::I(33)], "Hi!"),
        ("rep", vec![A::S("ab"), A::I(3), A::S(",")], "ab,ab,ab"),
        ("rep", vec![A::S("x"), A::I(0)], ""),
        ("reverse", vec![A::S("hello")], "olleh"),
        ("upper", vec![A::F(3.5)], "3.5"),
        ("format", vec![A::S("%d|%5d|%-5d|%05d|%+d|% d"), A::I(42), A::I(42), A::I(42), A::I(-42), A::I(7), A::I(7)], "42|   42|42   |-0042|+7| 7"),
        ("format", vec![A::S("%x|%X|%#x|%o|%#o"), A::I(255), A::I(255), A::I(255), A::I(8), A::I(8)], "ff|FF|0xff|10|010"),
        ("format", vec![A::S("%.3d|%.0d|%i"), A::I(7), A::I(0), A::I(-9)], "007||-9"),
        ("format", vec![A::S("%f|%.2f|%10.3f|%-10.1f|%010.2f"), A::F(f64::from_bits(0x400921f9f01b866e)), A::F(2.5), A::F(std::f64::consts::PI), A::F(1.25), A::F(-1.5)], "3.141590|2.50|     3.142|1.2       |-000001.50"),
        ("format", vec![A::S("%e|%.2E|%g|%G|%g|%g"), A::F(12345.678), A::F(0.00012), A::F(100000.0), A::F(1e-5), A::F(1e6), A::F(0.1)], "1.234568e+04|1.20E-04|100000|1E-05|1e+06|0.1"),
        ("format", vec![A::S("%a|%A|%.2a"), A::F(1.0), A::F(3.0), A::F(1.5)], "0x1p+0|0X1.8P+1|0x1.80p+0"),
        ("format", vec![A::S("%c%c%c|%3c|%-3c|"), A::I(76), A::I(117), A::I(97), A::I(65), A::I(66)], "Lua|  A|B  |"),
        ("format", vec![A::S("%s|%10s|%-10s|%.2s|%5.1s|"), A::S("abc"), A::S("abc"), A::S("abc"), A::S("abc"), A::S("abc")], "abc|       abc|abc       |ab|    a|"),
        ("format", vec![A::S("%q|%q|%q"), A::I(42), A::F(0.5), A::I(i64::MIN)], "42|0x1p-1|0x8000000000000000"),
        ("format", vec![A::S("%q|%q"), A::F(f64::INFINITY), A::F(f64::NEG_INFINITY)], "1e9999|-1e9999"),
        ("format", vec![A::S("100%%|%5.1f%%"), A::F(99.44)], "100%| 99.4%"),
        ("format", vec![A::S("%.14g|%.3g|%.0f|%.0f"), A::F(0.1), A::F(1234567.0), A::F(0.5), A::F(1.5)], "0.1|1.23e+06|0|2"),
        ("format", vec![A::S("%d"), A::F(1.5)], "bad argument #2 to 'string.format' (number has no integer representation)"),
        ("format", vec![A::S("%y"), A::I(1)], "invalid conversion '%y' to 'format'"),
        ("format", vec![A::S("%d")], "bad argument #2 to 'string.format' (no value)"),
        ("format", vec![A::S("%#d"), A::I(1)], "invalid conversion specification: '%#d'"),
        ("format", vec![A::S("%10q"), A::S("x")], "specifier '%q' cannot have modifiers"),
        ("find", vec![A::S("hello world"), A::S("(o)(%s)(w)")], "5\t7\to\t \tw"),
        ("find", vec![A::S("hello"), A::S("l+")], "3\t4"),
        ("find", vec![A::S("f(a(b)c)d"), A::S("%b()")], "2\t8"),
        ("find", vec![A::S("hello"), A::S("()ll()")], "3\t4\t3\t5"),
        ("find", vec![A::S("abc"), A::S("b"), A::I(10)], "nil"),
        ("find", vec![A::S("a.b"), A::S("."), A::I(1), A::I(1)], "2\t2"),
        ("match", vec![A::S("  padded  "), A::S("^%s*(.-)%s*$")], "padded"),
        ("match", vec![A::S("2024-01-15"), A::S("(%d+)-(%d+)-(%d+)")], "2024\t01\t15"),
        ("match", vec![A::S("hello"), A::S("(h)(e)")], "h\te"),
        ("gsub", vec![A::S("hello world"), A::S("o"), A::S("0")], "hell0 w0rld\t2"),
        ("gsub", vec![A::S("hello world"), A::S("(%w+)"), A::S("<%1>")], "<hello> <world>\t2"),
        ("gsub", vec![A::S("abc"), A::S(""), A::S("-")], "-a-b-c-\t4"),
        ("gsub", vec![A::S("abc"), A::S("b*"), A::S("X")], "XaXcX\t3"),
        ("gsub", vec![A::S("abc"), A::S("b"), A::S("%2")], "invalid capture index %2"),
        ("gsub", vec![A::S("abc"), A::S("b"), A::S("%x")], "invalid use of '%' in replacement string"),
        ("gsub", vec![A::S("abc"), A::S("b"), A::I(7)], "a7c\t1"),
        ("gsub", vec![A::S("hello world"), A::S("o"), A::S("0"), A::I(0)], "hello world\t0"),
    ];
    let mut vm = Vm::new();
    crate::lib::open_all(&mut vm);
    for (name, args, want) in cases {
        let got = call(&mut vm, name, &args).unwrap_or_else(|e| e);
        assert_eq!(got, want, "string.{name}");
    }
}

#[test]
fn gmatch_iterates_through_call_metamethod() {
    let mut vm = Vm::new();
    crate::lib::open_all(&mut vm);
    let lib = vm.get_global("string");
    let key = vm.string(b"gmatch");
    let gm = vm.get(lib, key);
    let s = vm.string(b"a1b2");
    let p = vm.string(b"%a%d");
    let iter = vm.call(gm, &[s, p]).unwrap()[0];
    let mut seen = Vec::new();
    loop {
        let r = vm.call(iter, &[]).unwrap();
        match r.first() {
            Some(v) if !v.is_nil() => seen.push(String::from_utf8_lossy(&vm.print_value(*v)).into_owned()),
            _ => break,
        }
    }
    assert_eq!(seen, ["a1", "b2"]);
}
