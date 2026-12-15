//! The table can be local or transferred. Both placements must retain
//! writes, reset the backing on every activation and preserve Lua truth.
#![cfg(feature = "jit")]

use std::path::Path;
use std::process::Command;

const QUENCH: &str = env!("CARGO_BIN_EXE_quench");

#[test]
fn fresh_boolean_sequences_agree_across_tiers() {
    for initial in [true, false] {
        for transfer in [true, false] {
            let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("sequence-{initial}-{transfer}"));
            let source = base.with_extension("lua");
            let code = sequence(initial, transfer);
            std::fs::write(&source, code).unwrap();
            let expected = "yes\n".repeat(3);
            for tier in ["--no-jit", "--b-jit", "--u-jit"] {
                check(Command::new(QUENCH).arg(tier).arg(&source), &expected);
            }
            compile(&source, &base);
            check(&mut Command::new(base), &expected);
        }
    }
}

fn sequence(initial: bool, transfer: bool) -> String {
    let total = if initial { 8 } else { 9 };
    let count = format!(
        "local hits=0
         for i=1,17,2 do a[i]={} end
         for i=1,17 do if a[i] then hits=hits+1 end end
         return hits",
        !initial
    );
    let declare = if transfer {
        format!("local function count(a) {count} end")
    } else {
        String::new()
    };
    let consume = if transfer { "return count(a)" } else { &count };
    format!(
        "{declare}
         local function run()
             local a={{}} for i=1,17 do a[i]={initial} end
             {consume}
         end
         for k=1,3 do
             if run()=={total} and 0 then print('yes') else print('no') end
         end"
    )
}

fn check(command: &mut Command, expected: &str) {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {out:?}");
    assert_eq!(out.stdout, expected.as_bytes(), "{command:?}");
}

fn compile(source: &Path, image: &Path) {
    let report = image.with_extension("json");
    let out = Command::new(QUENCH)
        .arg("compile")
        .arg(source)
        .arg("-o")
        .arg(image)
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let proof: serde_json::Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    assert_eq!(proof["engine_linked"], false);
    assert_eq!(proof["bytecode_interpreter"], false);
}

#[test]
fn dynamic_trip_counts_preserve_integer_and_float_limits() {
    let image = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dynamic-trips");
    let source = image.with_extension("lua");
    std::fs::write(
        &source,
        "local n=tonumber(arg[1]) or 2; for i=1,n do print('tick') end",
    )
    .unwrap();
    compile(&source, &image);
    check(&mut Command::new(&image), "tick\ntick\n");
    for (arg, count) in [
        ("0", 0),
        ("-0.0", 0),
        ("-1e999", 0),
        ("bad", 2),
        ("3.9999999999999999", 4),
        ("0x1.8p1", 3),
        ("0x10000000000000005", 5),
        ("0xffffffffffffffff", 0),
        (" 6.5 ", 6),
    ] {
        let expected = "tick\n".repeat(count);
        for tier in ["--no-jit", "--b-jit", "--u-jit"] {
            check(
                Command::new(QUENCH).arg(tier).arg(&source).arg(arg),
                &expected,
            );
        }
        check(Command::new(&image).arg(arg), &expected);
    }
}

#[test]
fn one_number_supplies_an_exact_count_and_lua_spelling() {
    let image = Path::new(env!("CARGO_TARGET_TMPDIR")).join("count-and-text");
    let source = image.with_extension("lua");
    std::fs::write(
        &source,
        "local n=tonumber(arg and arg[1]) or 1
         for i=1,n do print('tick') end
         print('n=' .. n)",
    )
    .unwrap();
    compile(&source, &image);
    check(&mut Command::new(&image), "tick\nn=1\n");
    for (arg, count, text) in [
        ("bad", 1, "1"),
        ("0x10000000000000002", 2, "2"),
        ("2.0", 2, "2.0"),
        ("-0.0", 0, "-0.0"),
        ("-9223372036854775808", 0, "-9223372036854775808"),
        ("-9007199254740993", 0, "-9007199254740993"),
        ("1.234567890123456", 1, "1.2345678901235"),
        ("0x1p-1074", 0, "4.9406564584125e-324"),
        ("-1e500", 0, "-inf"),
    ] {
        let expected = format!("{}n={text}\n", "tick\n".repeat(count));
        for tier in ["--no-jit", "--b-jit", "--u-jit"] {
            check(
                Command::new(QUENCH).arg(tier).arg(&source).arg(arg),
                &expected,
            );
        }
        check(Command::new(&image).arg(arg), &expected);
    }
}

#[test]
fn recursive_lookup_reaches_the_last_element_and_observes_a_later_write() {
    let image = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recursive-lookup");
    let source = image.with_extension("lua");
    std::fs::write(
        &source,
        "local s={}
         function s:walk(c)
             if not self.a[c+2] then return false end
             if c == 12 then return true end
             return self:walk(c+1)
         end
         function s:test()
             self.a={true,true,true,true,true,true,true,true,true,true,true,true,true,true}
             if not self:walk(1) then return true end
             self.a[14]=false
             return self:walk(1)
         end
         if s:test() then print('wrong') else print('changed') end",
    )
    .unwrap();
    let expected = "changed\n";
    for tier in ["--no-jit", "--b-jit", "--u-jit"] {
        check(Command::new(QUENCH).arg(tier).arg(&source), expected);
    }
    compile(&source, &image);
    check(&mut Command::new(image), expected);
}

#[test]
fn exact_shifts_keep_signed_counts_through_specialization() {
    let image = Path::new(env!("CARGO_TARGET_TMPDIR")).join("exact-shifts");
    let source = image.with_extension("lua");
    std::fs::write(
        &source,
        "local s={}
         function s:run()
             self.n=3
             local x=self.n
             return (x << 5) + (x >> -2) + (x << 65) + (x << -1) + (x >> 64)
         end
         if s:run()~=109 then error('shift') end
         print('ok')",
    )
    .unwrap();
    for tier in ["--no-jit", "--b-jit", "--u-jit"] {
        check(Command::new(QUENCH).arg(tier).arg(&source), "ok\n");
    }
    compile(&source, &image);
    check(&mut Command::new(image), "ok\n");
}

#[test]
fn a_repeated_call_reads_its_own_writes_and_preserves_the_last_iteration() {
    let program = r#"
        local S={}
        local Point={_CLASS="Point"}
        function Point.new()
            local obj={x=0.0,y=0.0}
            return setmetatable(obj,{__index=Point})
        end
        function Point:advance(dt)
            self.x=self.x+dt
            self.y=self.y+self.x
        end
        function S:run(n)
            local p=Point.new()
            for i=1,n do p:advance(0.25) end
            return p.y==EXPECTED
        end
        if S:run(100000) then print('yes') else print('no') end
    "#;
    // The sum through n, then through n-1. Both are exactly representable.
    for (sum, expected) in [("1250012500.0", "yes\n"), ("1249987500.0", "no\n")] {
        let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("point-{sum}").replace('.', "-"));
        let source = base.with_extension("lua");
        std::fs::write(&source, program.replace("EXPECTED", sum)).unwrap();
        for tier in ["--no-jit", "--b-jit", "--u-jit"] {
            check(Command::new(QUENCH).arg(tier).arg(&source), expected);
        }
        compile(&source, &base);
        check(&mut Command::new(base), expected);
    }
}
