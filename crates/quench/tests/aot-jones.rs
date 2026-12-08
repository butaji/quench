//! The Typed-Jones gate of `quench compile`: a program that is not pure is refused by default,
//! and `--engine-fallback` builds it as an engine image.
use std::{fs, path::PathBuf, process::Command};

/// A fresh directory for one test's files.
fn directory(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("quench-jones-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// The report `compile` wrote to `path`.
fn report(path: &PathBuf) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// A program the residual compiler declines: it calls the `JSON` global, which it does not lower.
const DECLINED: &str = "console.log(JSON.parse(process.argv[2] || '1'));\n";

#[test]
fn declined_program_is_refused_without_output() {
    let directory = directory("refused");
    let entry = directory.join("entry.js");
    let output = directory.join("program");
    let report_path = directory.join("report.json");
    fs::write(&entry, DECLINED).unwrap();
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .arg("--report")
        .arg(&report_path)
        .output()
        .unwrap();
    assert!(!compile.status.success());
    let stderr = String::from_utf8_lossy(&compile.stderr);
    assert!(stderr.contains("not Typed-Jones-pure"), "{stderr}");
    assert!(stderr.contains("residual declined"), "{stderr}");
    assert!(!output.exists());
    let report = report(&report_path);
    assert_eq!(report["status"], "refused");
    assert!(
        report["reason"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("residual declined: ")),
        "{}",
        report["reason"]
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn engine_fallback_builds_the_declined_program() {
    let directory = directory("fallback");
    let entry = directory.join("entry.js");
    let output = directory.join("program");
    let report_path = directory.join("report.json");
    fs::write(&entry, DECLINED).unwrap();
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .arg("--report")
        .arg(&report_path)
        .args(["--engine-fallback", "--profile", "experiment"])
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(output.exists());
    let report = report(&report_path);
    assert_eq!(report["status"], "compiled");
    assert_eq!(report["execution_mode"], "native_only");
    assert_eq!(report["engine_fallback"]["requested"], true);
    assert!(
        report["engine_fallback"]["declined"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("residual declined: ")),
        "{}",
        report["engine_fallback"]
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn pure_richards_program_writes_its_image() {
    let directory = directory("richards");
    let entry = directory.join("richards.js");
    let output = directory.join("richards");
    let report_path = directory.join("report.json");
    fs::write(&entry, richards_program()).unwrap();
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .arg("--report")
        .arg(&report_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(output.exists());
    let report = report(&report_path);
    assert_eq!(report["status"], "compiled");
    assert!(
        matches!(
            report["execution_mode"].as_str(),
            Some("replay" | "residual")
        ),
        "{}",
        report["execution_mode"]
    );
    fs::remove_dir_all(directory).unwrap();
}

/// The richards benchmark as one program: the suite's base, the benchmark, and the stock runner.
fn richards_program() -> String {
    let suite = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../quench-bench/js-engine-benchmark/v8-v7"
    );
    let runner = "var r=[];BenchmarkSuite.RunSuites({NotifyResult:function(n,s){r.push(n+\": \"+s)},NotifyError:function(n,e){r.push(\"ERR \"+n+\" \"+e)},NotifyScore:function(s){r.push(\"Score \"+s)}});console.log(r.join(\"\\n\"));\n";
    [
        fs::read_to_string(format!("{suite}/base.js")).unwrap(),
        fs::read_to_string(format!("{suite}/richards.js")).unwrap(),
        runner.to_owned(),
    ]
    .concat()
}

/// A bound closure that loops, called with constants its other calls do not pass, runs as a copy per constant
/// (`residual::constant_copies`) where a product by 1 is its other factor (`reals::unit_factor`): the image prints
/// what Node prints, `-0` and NaN products included.
#[test]
fn constant_copies_print_what_node_prints() {
    residual_prints(
        "constant_copies",
        "1.5\n-1\n9\n-Infinity\n-Infinity\n1.5\n-1\n-3\n-Infinity\nInfinity\n",
    );
}

/// Classes one maker builds forward `arguments` to an `initialize` that reads none, called with several counts: each
/// call runs at the most any call passes, the missing ones `undefined`, and prints what Node prints.
#[test]
fn forwarded_counts_print_what_node_prints() {
    residual_prints("forwarded_counts", "24\n");
}

/// A constructor reads `this.initialize` before anything stores to it, while objects of its class used as prototypes
/// hold an `initialize` of their own: the new object reads its prototype chain's (`residual::fresh_this`).
#[test]
fn fresh_this_prints_what_node_prints() {
    residual_prints("fresh_this", "34\n");
}

/// A literal's `false` written into a field that other stores make a boolean, and `undefined` stored over an object
/// in a field that keeps `undefined` apart from `null`.
#[test]
fn absent_fields_print_what_node_prints() {
    residual_prints("absent_fields", "222 2\n");
}

/// Prototypes made by `new Base()` and then given their own `initialize`: a construction reads the copy's own method,
/// not the one `Base.prototype` holds.
#[test]
fn extended_prototypes_print_what_node_prints() {
    residual_prints("extended_prototypes", "32\n");
}

/// A union of classes whose shared field holds an int32 in one and a binary64 in the other, read and taken `%` a
/// fraction: the field is binary64 in both, and the remainder is the binary64 row.
#[test]
fn union_numbers_print_what_node_prints() {
    residual_prints("union_numbers", "-1.5\n");
}

/// A `for-in` copy loop called with two literals, one of them built by `DefineField`s with a closure: each site's copy
/// unrolls over its literal's keys.
#[test]
fn for_in_copies_print_what_node_prints() {
    residual_prints("for_in_copies", "57\n");
}

/// Two classes a `Class.create` maker makes, each extending its own `new Base()` (a class the maker's copy made): each
/// construct site takes its own copy of that class, so the prototypes stay apart and the inherited methods resolve.
#[test]
fn inherited_makers_print_what_node_prints() {
    residual_prints("inherited_makers", "15\n");
}

/// `Object.extend(defaults, options)` of a literal whose default a split's text overwrites: the split of constants
/// folds to its pieces, the overwritten default is a dead store, and the arithmetic reads the text as its Number.
#[test]
fn overwritten_defaults_print_what_node_prints() {
    residual_prints("overwritten_defaults", "73\n");
}

/// `Math.max`, `Math.min` and the roundings of integers past int32 are integers, and an update or a Math call of a
/// Number-or-`undefined` element reads its NaN as the Number.
#[test]
fn integer_math_print_what_node_prints() {
    residual_prints("integer_math", "10031746035 0.5 1.5 1 NaN\n");
}

/// `charCodeAt` of a constant text at indices only the run knows: a unit inside it, NaN past either end.
#[test]
fn text_units_print_what_node_prints() {
    residual_prints("text_units", "3706 13\n");
}

/// `charAt` of a constant text at indices only the run knows: one-unit strings joined into text, `""` past either end.
#[test]
fn text_chars_print_what_node_prints() {
    residual_prints(
        "text_chars",
        "07e5c3a18f6d4b2907e5c3a18f6d4b2907e [][][0][k][] 0 []\n",
    );
}

/// A text's `!= null` and an equality of two texts the kinds decide, and `parseInt` of a text in a radix the build holds.
#[test]
fn text_null_print_what_node_prints() {
    residual_prints("text_null", "13 1 65537 255 35\n");
}

/// `Number.prototype.toString(radix)` of run-time numbers: the engine's radix text, shared with the image's edge row.
#[test]
fn number_radix_print_what_node_prints() {
    residual_prints(
        "number_radix",
        "ff -1000000000000 0.3lllllllllm\n1e+21 3.6 NaN\n",
    );
}

/// `substr` of a Number's radix text from a Static start, joined into text: the bytes past the start, none past the end.
#[test]
fn bytes_suffix_print_what_node_prints() {
    residual_prints("bytes_suffix", "de944a00 []\n");
}

/// Compiles `tests/fixtures/residual/{name}.js` as a residual program and checks that it prints `printed`.
/// The V8-v7 runner's printer, `console.log.bind(console)`, called detached: it prints as `console.log` does.
#[test]
fn bound_log_print_what_node_prints() {
    residual_prints("bound_log", "Score: 42\nok 2\n");
}

/// A guarded `--this.t` reads the field its comparison bounded: the count stays at or above 0 and keys a growing array.
#[test]
fn this_field_clamp_print_what_node_prints() {
    residual_prints("this_field_clamp", "3 5 7\n");
}

/// A count that doubles past int32 fails the check its field's int32s rest on: the run starts again as the engine's,
/// and what the first run printed before the check is printed once, by the engine's run.
#[test]
fn a_failed_field_check_reruns_the_program_on_the_engine() {
    default_run_prints("held_count_past_int32", "before\n16327747672473600\n");
}

/// A run-time string's `length`, `charCodeAt` and `charAt` read its bytes where it is ASCII; one past ASCII fails
/// the check, and the run starts again as the engine's.
#[test]
fn runtime_string_units_print_what_node_prints() {
    default_run_prints(
        "runtime_string_units",
        "xff 3 324 x.f.f.\nx1000 5 313 x.1.0.0.0.\nx75bcd15 8 627 x.7.5.b.c.d.1.5.\n\u{e9}x7 3 408 \u{e9}.x.7.\n",
    );
}

/// A capture read after its store in the same activation holds the word the slot holds (an int32 widened to the
/// slot's Number), and a `var` compared before its first store is `undefined`, unequal to every Number.
#[test]
fn capture_forms_print_what_node_prints() {
    residual_prints("capture_forms", "4503599627370496 24\n2080\n");
}

/// A sum computed into a call's argument window is read by the call, so it is no truncated residue.
#[test]
fn window_arguments_print_what_node_prints() {
    residual_prints("window_arguments", "2147483648\n");
}

/// Int32 elements of an array with holes summed and stepped (each read checked present), integers past int32 stored
/// into a growing array of int32s (checked), and products past int32 a program means (binary64) print what Node prints.
#[test]
fn int32_assumptions_print_what_node_prints() {
    default_run_prints(
        "int32_assumptions",
        "607545 202516 6052 3397654675456 176828486\n",
    );
}

/// `Date.now()`, `getTime` and `valueOf` read the clock edge in a residual image, as Node reads the clock.
#[test]
fn date_now_compiles_residual() {
    residual_prints("date_now", "499500 true true function true\n");
}

/// Loops that count down print what Node prints: their guards hold, or fail and run the checked copy.
#[test]
fn countdown_guard_prints_what_node_prints() {
    default_run_prints("countdown_guard", "14850 3675 594 NaN\n");
}

/// A sum that reads a hole is NaN: the presence check fails, and the engine's run prints what Node prints.
#[test]
fn hole_read_restarts_print_what_node_prints() {
    default_run_prints("hole_read_restarts", "NaN\n");
}

/// A constant array of different texts read at keys only the run knows: each word holds its text's string value.
#[test]
fn constant_text_elements_print_what_node_prints() {
    default_run_prints("constant_text_elements", "alpha;be;gam; 10 3\n");
}

/// RegExp literals' `exec` and `replace` by a text, global and not, run the in-process matcher over ASCII subjects.
#[test]
fn regexp_literals_print_what_node_prints() {
    default_run_prints(
        "regexp_literals",
        "[hello world|hello world|  hello world  |  hello world  |  hll wrld  ][a.b.c#d#|a.b.c#d#|a.b.cd|a.-.c#d#|.b.c#d#]\
         [||||][||   |   |   ][abbbc|abbbc|abbbc|a-c|bbbc][x\t y|x\t y|x\t y|x\t y|x\t y][bad|bad|bad|-ad|bd]\n",
    );
}

/// A subject past ASCII fails the matcher's check, and the run starts again as the engine's.
#[test]
fn regexp_restarts_print_what_node_prints() {
    default_run_prints("regexp_restarts", "pln|cf\u{e9}  lt\n");
}

/// `substring` between Number bounds, `fromCharCode` of a Number and `charCodeAt` at a Number index print what Node
/// prints, a NUL from `fromCharCode(NaN)` included (its run restarts as the engine's).
#[test]
fn string_slices_print_what_node_prints() {
    default_run_prints(
        "string_slices",
        "abcdefgh|abcdefgh|abcdefgh,aecdefgh|bcdefgh|abcdefgh,abcjefgh|defgh|bcdefgh,abcdeogh|fgh|defgh,abcdefsh|gh|efgh,abcdefgh\0||gh\n",
    );
}

/// Strings past ASCII: `length`, `charCodeAt`, `substring` and the matchers count the UTF-16 units of their UTF-8
/// bytes, a surrogate pair included, and print what Node prints with no restart.
#[test]
fn string_wide_prints_what_node_prints() {
    default_run_prints("string_wide", "12:215:af\u{00e9} au lai:\u{00e9}  :caf- au lait|5:242:\u{2030}y\u{2014}:\u{2030}\u{2014}:x\u{2030}y-z|5:222:lai::plain|2:328::\u{00a4}\u{00a4}:\u{00a4}\u{00a4}|4:195:\u{1f600}:\u{1f600}:a\u{1f600}b\n");
}

/// The default run of the fixture `name`, in-process with its exact fallback, prints `printed`.
fn default_run_prints(name: &str, printed: &str) {
    let cache = directory(name);
    let entry = format!(
        "{}/tests/fixtures/residual/{name}.js",
        env!("CARGO_MANIFEST_DIR")
    );
    let run = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg(entry)
        .env("XDG_CACHE_HOME", &cache)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout), printed);
    fs::remove_dir_all(cache).unwrap();
}

fn residual_prints(name: &str, printed: &str) {
    let directory = directory(name);
    let entry = format!(
        "{}/tests/fixtures/residual/{name}.js",
        env!("CARGO_MANIFEST_DIR")
    );
    let output = directory.join("program");
    let report_path = directory.join("report.json");
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(entry)
        .arg("-o")
        .arg(&output)
        .arg("--report")
        .arg(&report_path)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert_eq!(report(&report_path)["execution_mode"], "residual");
    let run = Command::new(&output).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), printed);
    fs::remove_dir_all(directory).unwrap();
}

/// Matcher calls whose answer nothing reads skip the search where nothing observes it, and keep it where a sticky
/// literal's `lastIndex` moves: what Node prints, with no restart.
#[test]
fn regexp_unread_prints_what_node_prints() {
    default_run_prints("regexp_unread", "axb,xab,axb;xab,aab,xab;aab,axb,aab;\n");
}

#[test]
fn string_probes_print_what_node_prints() {
    let round = |n: u32| format!("equal,equal,1.5,(){n};");
    let rounds: String = (0..3).map(round).collect();
    default_run_prints("string_probes", &format!("6 3 {rounds}\n"));
}

#[test]
fn dynamic_words_print_what_node_prints() {
    let round = "oP,n,nz,nN,sa,se,bT,bF,o,nf,;";
    default_run_prints("dynamic_words", &format!("{}\n", round.repeat(3)));
}
