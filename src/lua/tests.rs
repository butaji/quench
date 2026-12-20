use crate::value::Value;
use crate::vm::Vm;

/// The chunk's tree as a VM value, and the VM it lives in.
fn tree(src: &[u8], chunk: &str) -> Result<(Vm, Value), String> {
    let mut vm = super::load::startup(crate::qc::native::GEN_TEXT)?;
    let t = super::load::source(&mut vm, src, chunk)?;
    Ok((vm, t))
}

/// The tree's sexp (the Blocks form, without lines), with the chunk's name and facts.
fn parse(src: &[u8], chunk: &str) -> Result<String, String> {
    let (mut vm, t) = tree(src, chunk)?;
    let mut out = String::new();
    sexp_value(&mut vm, t, &mut out);
    Ok(out)
}

/// The tree of a chunk, without its name (`"c"`) and the facts the parser found after it.
fn chunk(src: &str) -> String {
    let s = parse(src.as_bytes(), "c").unwrap_or_else(|e| panic!("{e}"));
    s.rfind(" \"c\" ").map_or_else(|| s.clone(), |i| format!("{})", &s[..i]))
}

/// The tree of the single expression in `return <src>`.
fn expr(src: &str) -> String {
    let s = chunk(&format!("return {src}"));
    s.strip_prefix("(chunk (block (return (list ")
        .and_then(|s| s.strip_suffix("))))"))
        .unwrap()
        .to_string()
}

fn error(src: &str) -> String {
    parse(src.as_bytes(), "c").err().unwrap()
}

#[test]
fn awfy_programs_parse() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "lua") {
            let src = std::fs::read(&path).unwrap();
            parse(&src, &path.display().to_string()).unwrap_or_else(|e| panic!("{e}"));
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn precedence_and_associativity() {
    assert_eq!(
        expr("1 + 2 * 3"),
        r#"(+ (int 1) (* (int 2) (int 3)))"#
    );
    assert_eq!(
        expr("1 - 2 - 3"),
        r#"(- (- (int 1) (int 2)) (int 3))"#
    );
    assert_eq!(
        expr("a .. b .. c"),
        r#"(.. (name "a") (.. (name "b") (name "c")))"#
    );
    assert_eq!(
        expr("2 ^ 3 ^ 4"),
        r#"(^ (int 2) (^ (int 3) (int 4)))"#
    );
    assert_eq!(
        expr("-x ^ 2"),
        r#"(neg (^ (name "x") (int 2)))"#
    );
    assert_eq!(
        expr("not a == b"),
        r#"(== (not (name "a")) (name "b"))"#
    );
    assert_eq!(
        expr("a or b and c"),
        r#"(or (name "a") (and (name "b") (name "c")))"#
    );
    assert_eq!(
        expr("1 + 2 .. 3"),
        r#"(.. (+ (int 1) (int 2)) (int 3))"#
    );
    assert_eq!(
        expr("a | b ~ c & d << 1"),
        r#"(| (name "a") (~ (name "b") (& (name "c") (<< (name "d") (int 1)))))"#
    );
    assert_eq!(
        expr("a // b % c"),
        r#"(% (// (name "a") (name "b")) (name "c"))"#
    );
    assert_eq!(expr("~#t"), r##"(bnot (len (name "t")))"##);
}

#[test]
fn numerals() {
    assert_eq!(expr("0xff"), "(int 255)");
    assert_eq!(expr("0xffffffffffffffff"), "(int -1)");
    assert_eq!(expr("9223372036854775807"), "(int 9223372036854775807)");
    assert_eq!(expr("9223372036854775808"), "(float 9.223372036854776e18)");
    assert_eq!(expr("1e2"), "(float 100.0)");
    assert_eq!(expr(".5"), "(float 0.5)");
    assert_eq!(expr("3."), "(float 3.0)");
    assert_eq!(expr("1.e5"), "(float 100000.0)");
    assert_eq!(expr("2E-1"), "(float 0.2)");
    assert_eq!(expr("0x1p4"), "(float 16.0)");
    assert_eq!(expr("0x.8"), "(float 0.5)");
    assert_eq!(expr("0xA.8P-1"), "(float 5.25)");
    assert_eq!(error("x = 3x"), "c:1: malformed number near '3x'");
    assert_eq!(error("x = 0x"), "c:1: malformed number near '0x'");
    assert_eq!(error("x = 1..2"), "c:1: malformed number near '1..2'");
}

#[test]
fn strings() {
    assert_eq!(
        expr(r#""a\tb\\\"\'\65\x41\u{48}\u{20AC}""#),
        r#"(str "a\x09b\\\"'AAH\xe2\x82\xac")"#
    );
    assert_eq!(expr("'a\\z  \n  b'"), r#"(str "ab")"#);
    assert_eq!(
        expr(r#""it's" .. 'say "hi"'"#),
        r#"(.. (str "it's") (str "say \"hi\""))"#
    );
    assert_eq!(expr("\"a\\\nb\""), r#"(str "a\nb")"#);
    assert_eq!(expr("[[\nx]]"), r#"(str "x")"#);
    assert_eq!(expr("[==[a]]b]=]c]==]"), r#"(str "a]]b]=]c")"#);
    assert_eq!(expr("[[a\r\nb]]"), r#"(str "a\nb")"#);
    assert_eq!(
        expr("\"\\u{7FFFFFFF}\""),
        r#"(str "\xfd\xbf\xbf\xbf\xbf\xbf")"#
    );
    assert_eq!(
        chunk("--[==[ x\n]] ]==] --c\nreturn"),
        "(chunk (block (return (list))))"
    );
}

#[test]
fn statements() {
    assert_eq!(
        chunk("local a <const>, b = 1"),
        r#"(chunk (block (local (names (attrib "a" "const") "b") (list (int 1)))))"#
    );
    assert_eq!(
        chunk("a.b, c[1] = f()"),
        r#"(chunk (block (assign (list (index (name "a") (str "b")) (index (name "c") (int 1))) (list (call (name "f") (list))))))"#
    );
    assert_eq!(
        chunk("o:m 's' f{1}"),
        r#"(chunk (block (callstat (method (name "o") "m" (list (str "s")))) (callstat (call (name "f") (list (table (list (int 1)) (list)))))))"#
    );
    assert_eq!(
        chunk("if a then elseif b then else x() end"),
        r#"(chunk (block (if (name "a") (block) (name "b") (block) (block (callstat (call (name "x") (list)))))))"#
    );
    assert_eq!(
        chunk("for i = 1, 2 do end for k, v in p do end"),
        r#"(chunk (block (fornum "i" (int 1) (int 2) nil (block)) (forin (names "k" "v") (list (name "p")) (block))))"#
    );
    assert_eq!(
        chunk("while x do break end repeat until y"),
        r#"(chunk (block (while (name "x") (block (break))) (repeat (block) (name "y"))))"#
    );
    assert_eq!(
        chunk("::top:: goto top; do end"),
        r#"(chunk (block (label "top") (goto "top") (do (block))))"#
    );
    assert_eq!(
        chunk("function a.b:c(x, ...) return ... end"),
        r#"(chunk (block (function (index (index (name "a") (str "b")) (str "c")) (func (names "self" "x") #t (block (return (list (vararg)))) "a.b:c"))))"#
    );
    assert_eq!(
        chunk("local function f() end"),
        r#"(chunk (block (localfunc "f" (func (names) #f (block) "f"))))"#
    );
}

#[test]
fn tables_and_suffixes() {
    assert_eq!(
        expr("{1, x = 2; [3] = 4, y}"),
        r#"(table (list (int 1) (name "y")) (list (field (str "x") (int 2)) (field (int 3) (int 4))))"#
    );
    assert_eq!(
        expr("(f)().x[1]"),
        r#"(index (index (call (paren (name "f")) (list)) (str "x")) (int 1))"#
    );
    assert_eq!(
        expr("{x == 1}"),
        r#"(table (list (== (name "x") (int 1))) (list))"#
    );
    assert_eq!(expr("function() end"), r#"(func (names) #f (block) "")"#);
}

#[test]
fn lines() {
    let (mut vm, chunk) = tree(b"\n\nx = 1\n", "c").unwrap();
    let block = vm.get(chunk, Value::int(3));
    let assign = vm.get(block, Value::int(3));
    let tag = vm.get(assign, Value::int(1));
    assert_eq!(vm.str_bytes(tag), Some(&b"assign"[..]));
    assert_eq!(vm.get(assign, Value::int(2)).as_int(), 3);
}

/// Each message as lua5.4 prints it for the same source.
#[test]
fn errors_match_lua() {
    for (src, msg) in [
        ("x = = 1", "c:1: unexpected symbol near '='"),
        ("x = \"abc", "c:1: unfinished string near <eof>"),
        ("x = \"ab\n\"", "c:1: unfinished string near '\"ab'"),
        (
            "x = [[abc",
            "c:1: unfinished long string (starting at line 1) near <eof>",
        ),
        ("x = \"a\\q\"", "c:1: invalid escape sequence near '\"a\\q'"),
        (
            "x = \"\\300\"",
            "c:1: decimal escape too large near '\"\\300\"'",
        ),
        (
            "x = \"\\x4\"",
            "c:1: hexadecimal digit expected near '\"\\x4\"'",
        ),
        (
            "x = \"\\u{80000000}\"",
            "c:1: UTF-8 value too large near '\"\\u{80000000'",
        ),
        ("x = \"\\u{12\"", "c:1: missing '}' near '\"\\u{12\"'"),
        ("x=[=x", "c:1: invalid long string delimiter near '[='"),
        ("do x = 1", "c:1: 'end' expected near <eof>"),
        (
            "do\nx = 1",
            "c:2: 'end' expected (to close 'do' at line 1) near <eof>",
        ),
        ("x = @", "c:1: unexpected symbol near '@'"),
        ("return 1 2", "c:1: <eof> expected near '2'"),
        ("local x <foo> = 1", "c:1: unknown attribute 'foo'"),
        (
            "local a <close>, b <close> = 1",
            "c:1: multiple to-be-closed variables in local list",
        ),
        ("f(", "c:1: unexpected symbol near <eof>"),
        (
            "function f() x = ... end",
            "c:1: cannot use '...' outside a vararg function near '...'",
        ),
        ("a.b:c = 1", "c:1: function arguments expected near '='"),
        ("for x do end", "c:1: '=' or 'in' expected near 'do'"),
        ("goto", "c:1: <name> expected near <eof>"),
        ("x = {a=1", "c:1: '}' expected near <eof>"),
        ("f() = 1", "c:1: syntax error near '='"),
        ("x", "c:1: syntax error near <eof>"),
        ("if x end", "c:1: 'then' expected near 'end'"),
        (
            "function f(a,) end",
            "c:1: <name> or '...' expected near ')'",
        ),
    ] {
        assert_eq!(error(src), msg, "{src}");
    }
}

#[test]
fn deep_nesting_is_an_error() {
    let src = format!("x = {}1{}", "(".repeat(1000), ")".repeat(1000));
    assert_eq!(error(&src), "C stack overflow");
}

/// The chunk's facts after its name: the names assignments and function statements target, and
/// whether it has a goto.
#[test]
fn chunk_facts() {
    let s = parse(b"x, t.k = 1, 2 local y = 3 y = 4 function f() z = 5 end function t.m() end", "c").unwrap();
    assert!(s.ends_with(" \"c\" (list \"x\" \"y\" \"z\" \"f\") #f (list \"y\"))"), "{s}");
    let s = parse(b"goto l ::l::", "c").unwrap();
    assert!(s.ends_with(" \"c\" (list) #t (list))"), "{s}");
}

/// The tree value as its sexp (the Blocks form, without lines), for comparison.
fn sexp_value(vm: &mut crate::vm::Vm, v: crate::value::Value, out: &mut String) {
    use crate::value::TAG_TABLE;
    if v.is(TAG_TABLE) {
        let mut hi = vm.raw_len(v).unwrap_or(0);
        while !vm.get(v, Value::int(hi as i64 + 1)).is_nil() || !vm.get(v, Value::int(hi as i64 + 2)).is_nil() {
            hi += 1;
        }
        out.push('(');
        let tag = vm.get(v, Value::int(1));
        out.push_str(&String::from_utf8_lossy(vm.str_bytes(tag).unwrap_or_default()));
        for i in 3..=hi {
            out.push(' ');
            let k = vm.get(v, Value::int(i as i64));
            sexp_value(vm, k, out);
        }
        out.push(')');
    } else if v.is_nil() {
        out.push_str("nil");
    } else if let Some(b) = vm.str_bytes(v) {
        crate::block::write::write_str(b, out);
    } else if v == Value::bool(true) || v == Value::bool(false) {
        out.push_str(if v == Value::bool(true) { "#t" } else { "#f" });
    } else {
        match crate::vm::Vm::number(v) {
            Some(crate::vm::N::F(f)) => out.push_str(&format!("{f:?}")),
            Some(crate::vm::N::I(i)) => out.push_str(&i.to_string()),
            None => out.push('?'),
        }
    }
}
