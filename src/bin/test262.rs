//! Parallel Test262 runner for QuenchCode JS (`qc/es-rt.qc` + `qc/js-interp.qc`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use ql::block::Blocks;
use ql::js;
use ql::qc::mix::{call, shown, vm_with_mix};
use ql::qc::mix::project::JS_INTERP;
use ql::value::{TAG_FUNC, Value};
use ql::vm::Vm;

struct Opts {
    /// The Test262 checkout (its `test/` and `harness/`): `--root DIR`, else `TEST262_ROOT`.
    root: Option<PathBuf>,
    filter: Option<String>,
    sample: Option<String>,
    stage: String,
    timeout_ms: u64,
    limit: Option<usize>,
    top_errors: usize,
    threads: usize,
}

fn parse_opts() -> Opts {
    let mut opts = Opts {
        root: std::env::var_os("TEST262_ROOT").map(PathBuf::from),
        filter: None,
        sample: None,
        stage: "all".into(),
        timeout_ms: 500,
        limit: None,
        top_errors: 25,
        threads: thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                opts.root = Some(PathBuf::from(&args[i]));
            }
            "--filter" => {
                i += 1;
                opts.filter = Some(args[i].clone());
            }
            "--sample" => {
                i += 1;
                opts.sample = Some(args[i].clone());
            }
            "--stage" => {
                i += 1;
                opts.stage = args[i].clone();
            }
            "--timeout-ms" => {
                i += 1;
                opts.timeout_ms = args[i].parse().expect("--timeout-ms must be u64");
            }
            "--limit" => {
                i += 1;
                opts.limit = Some(args[i].parse().expect("--limit must be usize"));
            }
            "--top-errors" => {
                i += 1;
                opts.top_errors = args[i].parse().expect("--top-errors must be usize");
            }
            "--threads" => {
                i += 1;
                opts.threads = args[i].parse().expect("--threads must be usize");
            }
            other => {
                eprintln!("unknown option: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if opts.root.is_none() {
        eprintln!("test262: no Test262 checkout given: pass --root DIR or set TEST262_ROOT (a clone of tc39/test262)");
        std::process::exit(2);
    }
    opts
}

#[derive(Default, Debug)]
struct Meta {
    neg_phase: Option<String>,
    neg_type: Option<String>,
    only_strict: bool,
    no_strict: bool,
    raw: bool,
    module: bool,
    is_async: bool,
    includes: Vec<String>,
}

fn parse_meta(src: &str) -> Meta {
    let mut m = Meta::default();
    let Some(start) = src.find("/*---") else {
        return m;
    };
    let rest = &src[start + 5..];
    let Some(end) = rest.find("---*/") else {
        return m;
    };
    let yaml = &rest[..end];
    let mut section = "";
    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start().len();
        if indent == 0 {
            if let Some(after) = trimmed.strip_prefix("negative:") {
                section = "negative";
                let _ = after;
            } else if let Some(after) = trimmed.strip_prefix("flags:") {
                section = "flags";
                if let Some(list) = after.trim().strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    for item in list.split(',') {
                        set_flag(&mut m, item.trim());
                    }
                    section = "";
                }
            } else if let Some(after) = trimmed.strip_prefix("includes:") {
                section = "includes";
                if let Some(list) = after.trim().strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    for item in list.split(',') {
                        let s = item.trim();
                        if !s.is_empty() {
                            m.includes.push(s.to_string());
                        }
                    }
                    section = "";
                }
            } else {
                section = "";
            }
        } else {
            match section {
                "negative" => {
                    if let Some(v) = trimmed.strip_prefix("phase:") {
                        m.neg_phase = Some(v.trim().to_string());
                    } else if let Some(v) = trimmed.strip_prefix("type:") {
                        m.neg_type = Some(v.trim().to_string());
                    }
                }
                "flags" => {
                    if let Some(v) = trimmed.strip_prefix('-') {
                        set_flag(&mut m, v.trim());
                    }
                }
                "includes" => {
                    if let Some(v) = trimmed.strip_prefix('-') {
                        let s = v.trim();
                        if !s.is_empty() {
                            m.includes.push(s.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    m
}

fn set_flag(m: &mut Meta, f: &str) {
    match f {
        "onlyStrict" => m.only_strict = true,
        "noStrict" => m.no_strict = true,
        "raw" => m.raw = true,
        "module" => m.module = true,
        "async" => m.is_async = true,
        _ => {}
    }
}

fn collect_tests(dir: &Path, root_test: &Path, filter: Option<&str>, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_tests(&p, root_test, filter, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("js") {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with("_FIXTURE.js") {
                continue;
            }
            let rel = p.strip_prefix(root_test).unwrap_or(&p).to_string_lossy().into_owned();
            if let Some(f) = filter
                && !rel.contains(f)
            {
                continue;
            }
            out.push((rel, p));
        }
    }
}

fn error_bucket(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or(msg).trim();
    // Strip filename prefix if present
    let after = if let Some(idx) = line.find(".js: ") {
        &line[idx + 5..]
    } else {
        line
    };
    if let Some(pos) = after.find("not supported") {
        let s = &after[..pos + "not supported".len()];
        return s.chars().take(80).collect();
    }
    // Normalize dynamic identifier names after common error prefixes
    for prefix in [
        "js: unsupported statement ",
        "js: unsupported expression ",
        "js: unsupported assign target ",
        "js: unsupported update target ",
        "js: unsupported binding pattern ",
        "js: unsupported object property ",
        "js: unsupported unary op ",
        "js: unsupported binary op ",
        "js: unsupported assign op ",
        "js: unsupported property key ",
        "js-interp: unsupported statement ",
        "js-interp: unsupported expr ",
        "js-interp: unsupported assign target ",
        "js-interp: unsupported update target ",
        "TypeError: ",
        "ReferenceError: ",
        "SyntaxError: ",
        "RangeError: ",
        "Test262Error: ",
    ] {
        if after.starts_with(prefix) {
            return after.chars().take(80).collect();
        }
    }
    after.chars().take(80).collect()
}

fn make_vm(sources: &[(String, &str)]) -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    ql::lib::open_all(&mut vm);
    ql::js::open(&mut vm);
    ql::js::load(&mut vm, sources).expect("load the JS sources");
    vm
}

fn extract_err_name_and_msg(vm: &mut Vm, err: Value) -> (Option<String>, String) {
    // Ensure an expired test deadline/tick budget cannot abort error inspection.
    ql::js::rt::set_tick_budget(u64::MAX);
    ql::js::rt::set_deadline_ms(0);
    let mut inner = err;
    let es_err_check = vm.get_global("es-err?");
    if es_err_check.is(TAG_FUNC)
        && let Ok(r) = vm.call(es_err_check, &[err])
        && r.first().copied() == Some(Value::TRUE)
    {
        let unwrap = vm.get_global("es-err-val");
        if let Ok(vr) = vm.call(unwrap, &[err])
            && let Some(&unwrapped) = vr.first()
        {
            inner = unwrapped;
        }
    }
    let obj_get = vm.get_global("es-obj-get");
    let es_obj_check = vm.get_global("es-obj?");
    let is_obj = es_obj_check.is(TAG_FUNC)
        && matches!(vm.call(es_obj_check, &[inner]), Ok(r) if r.first().copied() == Some(Value::TRUE));
    if is_obj && obj_get.is(TAG_FUNC) {
        let name_key = vm.string(b"name");
        let msg_key = vm.string(b"message");
        let name = vm
            .call(obj_get, &[inner, name_key])
            .ok()
            .and_then(|r| r.first().copied())
            .and_then(|v| vm.str_bytes(v).map(|b| String::from_utf8_lossy(b).into_owned()));
        let msg = vm
            .call(obj_get, &[inner, msg_key])
            .ok()
            .and_then(|r| r.first().copied())
            .and_then(|v| vm.str_bytes(v).map(|b| String::from_utf8_lossy(b).into_owned()))
            .unwrap_or_default();
        if let Some(n) = name
            && !n.is_empty()
        {
            return (Some(n.clone()), format!("{n}: {msg}"));
        }
        if !msg.is_empty() {
            return (None, format!("Error: {msg}"));
        }
    }
    let s = shown(vm, inner);
    let guessed = ["SyntaxError", "ReferenceError", "TypeError", "RangeError", "URIError", "EvalError", "Test262Error"]
        .into_iter()
        .find(|t| s.starts_with(t))
        .map(str::to_string);
    (guessed, s)
}

#[derive(Default)]
struct Stats {
    passed: usize,
    failed: usize,
    by_dir: BTreeMap<String, (usize, usize)>,
    errors: HashMap<String, usize>,
}

impl Stats {
    fn merge(&mut self, other: Stats) {
        self.passed += other.passed;
        self.failed += other.failed;
        for (k, (p, f)) in other.by_dir {
            let e = self.by_dir.entry(k).or_default();
            e.0 += p;
            e.1 += f;
        }
        for (k, v) in other.errors {
            *self.errors.entry(k).or_default() += v;
        }
    }
}

fn extract_quoted(s: &str) -> Option<&str> {
    let s = s.trim_start();
    let quote = s.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &s[1..];
    let end = rest.find(quote)?;
    Some(&rest[..end])
}

fn extract_module_specifiers(src: &str) -> Vec<String> {
    let mut specs = Vec::new();
    for raw in src.lines() {
        let line = raw.trim();
        if line.starts_with("//") || line.starts_with("/*") || line.starts_with('*') {
            continue;
        }
        if let Some(after) = line.strip_prefix("import")
            && let Some(spec) = extract_quoted(after)
        {
            specs.push(spec.to_string());
            continue;
        }
        let mut rest = line;
        while let Some(idx) = rest.find("from") {
            let before_ok = idx == 0 || !rest.as_bytes()[idx - 1].is_ascii_alphanumeric();
            let after = &rest[idx + 4..];
            let after_ok = after.starts_with(|c: char| c.is_ascii_whitespace() || c == '"' || c == '\'');
            if before_ok
                && after_ok
                && let Some(spec) = extract_quoted(after)
            {
                specs.push(spec.to_string());
            }
            rest = after;
        }
    }
    specs
}

fn check_module_resolution(path: &Path, src: &str, visited: &mut HashSet<PathBuf>) -> Result<(), String> {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    for spec in extract_module_specifiers(src) {
        if !spec.starts_with("./") && !spec.starts_with("../") {
            return Err(format!("cannot resolve bare module specifier {spec}"));
        }
        let target = dir.join(&spec);
        let Ok(fixture_src) = std::fs::read_to_string(&target) else {
            return Err(format!("cannot resolve module {spec}"));
        };
        let mut b = Blocks::default();
        js::parse_with_mode(&mut b, &fixture_src, &spec, true)?;
        check_module_resolution(&target, &fixture_src, visited)?;
    }
    Ok(())
}

fn run_one(
    vm: &mut Vm,
    harness_dir: &Path,
    core_harness: &[Value],
    harness_cache: &mut HashMap<String, Result<String, String>>,
    timeout_ms: u64,
    rel: &str,
    path: &Path,
) -> (bool, Option<String>) {
    let Ok(src) = std::fs::read_to_string(path) else {
        return (false, Some("read error".into()));
    };
    let meta = parse_meta(&src);
    let neg_phase = meta.neg_phase.as_deref();
    let is_parse_neg = matches!(neg_phase, Some("parse" | "early"));
    let is_resolution_neg = matches!(neg_phase, Some("resolution"));

    let full_src = if meta.only_strict && !meta.raw && !meta.module && !src.starts_with("#!") {
        format!("\"use strict\";\n{src}")
    } else {
        src
    };

    // Phase 1: parse & early errors (fast, no VM execution needed for parse/early tests)
    let mut b = Blocks::default();
    let parse_res = js::parse_with_mode(&mut b, &full_src, rel, meta.module);
    if let Err(err) = parse_res {
        if is_parse_neg || is_resolution_neg {
            return (true, None);
        }
        return (false, Some(err));
    }
    if is_parse_neg {
        return (false, Some(format!("expected {neg_phase:?} error ({:?}), but parsed ok", meta.neg_type)));
    }
    if is_resolution_neg {
        if meta.module {
            let mut visited = HashSet::new();
            if check_module_resolution(path, &full_src, &mut visited).is_err() {
                return (true, None);
            }
        }
        return (false, Some("expected resolution error".into()));
    }

    // Phase 2: execute in VM
    let mark = vm.blocks.mark();
    let reg_len = vm.registry.len();

    // Disable previous test's tick budget/deadline while resetting the realm so a
    // prior timeout can never abort `es-realm-reset` mid-way and leave globals missing
    // (e.g. Float64Array, Temporal, Date).
    ql::js::rt::set_tick_budget(u64::MAX);
    ql::js::rt::set_deadline_ms(0);
    let reset = vm.get_global("es-realm-reset");
    if reset.is(TAG_FUNC)
        && let Err(e) = vm.call(reset, &[])
    {
        vm.registry.truncate(reg_len);
        vm.blocks.truncate(mark);
        vm.collect_soon();
        return (false, Some(format!("es-realm-reset failed: {}", shown(vm, e))));
    }
    ql::js::rt::set_tick_budget(600_000);
    ql::js::rt::set_deadline_ms(timeout_ms);

    let run_ast = |vm: &mut Vm, ast: Value| -> Result<(), (Option<String>, String)> {
        let ji_run = vm.get_global(JS_INTERP.entry);
        match vm.call(ji_run, &[ast]) {
            Ok(_) => Ok(()),
            Err(e) => Err(extract_err_name_and_msg(vm, e)),
        }
    };

    let run_file = |vm: &mut Vm, code: &str, name: &str, is_module: bool| -> Result<(), (Option<String>, String)> {
        let ast = js::source_with_mode(vm, code, name, is_module).map_err(|e| (None, e))?;
        vm.registry.push(ast);
        run_ast(vm, ast)
    };

    let exec_res = (|| -> Result<(), (Option<String>, String)> {
        if !meta.raw {
            for &ast in core_harness {
                run_ast(vm, ast)?;
            }
            for h in &meta.includes {
                let code = harness_cache
                    .entry(h.clone())
                    .or_insert_with(|| std::fs::read_to_string(harness_dir.join(h)).map_err(|e| e.to_string()));
                let Ok(code) = code else {
                    return Err((None, format!("missing harness {h}")));
                };
                let code = code.clone();
                run_file(vm, &code, h, false)?;
            }
        }
        run_file(vm, &full_src, rel, meta.module)
    })();

    ql::js::rt::set_tick_budget(u64::MAX);
    ql::js::rt::set_deadline_ms(0);
    let async_done_ok = if exec_res.is_ok() && meta.is_async {
        let done_fn = vm.get_global("es-done-status");
        done_fn.is(TAG_FUNC)
            && matches!(vm.call(done_fn, &[]), Ok(r) if r.first().copied() == Some(Value::TRUE))
    } else {
        false
    };

    vm.registry.truncate(reg_len);
    vm.blocks.truncate(mark);
    vm.collect_soon();

    match (neg_phase, exec_res) {
        (Some("runtime"), Err((err_type, err_msg))) => {
            if let Some(expected) = &meta.neg_type {
                if err_type.as_deref() == Some(expected.as_str()) {
                    (true, None)
                } else {
                    (false, Some(format!("expected runtime {expected}, got {err_msg}")))
                }
            } else {
                (true, None)
            }
        }
        (Some("runtime"), Ok(())) => {
            (false, Some(format!("expected runtime {:?}, but succeeded", meta.neg_type)))
        }
        (_, Ok(())) => {
            if meta.is_async {
                if async_done_ok {
                    (true, None)
                } else {
                    (false, Some("async $DONE not called or errored".into()))
                }
            } else {
                (true, None)
            }
        }
        (_, Err((_, err_msg))) => (false, Some(err_msg)),
    }
}

fn main() {
    let opts = parse_opts();
    let t0 = Instant::now();
    let root = opts.root.clone().unwrap_or_default();
    let test_dir = root.join("test");
    let harness_dir = root.join("harness");

    let stage_dir = match opts.stage.as_str() {
        "all" => test_dir.clone(),
        "builtins" | "built-ins" => test_dir.join("built-ins"),
        other => test_dir.join(other),
    };
    let mut tests = Vec::new();
    collect_tests(&stage_dir, &test_dir, opts.filter.as_deref(), &mut tests);
    tests.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(lim) = opts.limit {
        tests.truncate(lim);
    }
    let total = tests.len();
    if total == 0 {
        eprintln!("no tests found under {}", test_dir.display());
        std::process::exit(1);
    }

    let js_sources = Arc::new(ql::js::sources().expect("read the JS sources"));
    let tests = Arc::new(tests);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let done_count = Arc::new(AtomicUsize::new(0));
    let global_stats = Arc::new(Mutex::new(Stats::default()));

    let n_threads = opts.threads.max(1).min(total);
    let timeout_ms = opts.timeout_ms;
    let sample = Arc::new(opts.sample);
    let sample_count = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(n_threads);
    for _ in 0..n_threads {
        let tests = Arc::clone(&tests);
        let next_idx = Arc::clone(&next_idx);
        let done_count = Arc::clone(&done_count);
        let global_stats = Arc::clone(&global_stats);
        let sample = Arc::clone(&sample);
        let sample_count = Arc::clone(&sample_count);
        let js_sources = Arc::clone(&js_sources);
        let harness_dir = harness_dir.clone();
        handles.push(thread::spawn(move || {
            let parse_core = |vm: &mut Vm| -> Vec<Value> {
                let mut out = Vec::new();
                for h in ["sta.js", "assert.js"] {
                    if let Ok(code) = std::fs::read_to_string(harness_dir.join(h))
                        && let Ok(ast) = js::source_with_mode(vm, &code, h, false)
                    {
                        vm.registry.push(ast);
                        out.push(ast);
                    }
                }
                out
            };
            let mut vm = make_vm(&js_sources);
            let mut core_harness = parse_core(&mut vm);
            let mut harness_cache: HashMap<String, Result<String, String>> = HashMap::new();
            let mut local = Stats::default();
            loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= tests.len() {
                    break;
                }
                let (rel, path) = &tests[idx];
                let top_dir = rel.split('/').next().unwrap_or("other").to_string();
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_one(&mut vm, &harness_dir, &core_harness, &mut harness_cache, timeout_ms, rel, path)
                }));
                let (ok, err) = match res {
                    Ok(pair) => pair,
                    Err(_) => {
                        ql::js::rt::set_tick_budget(u64::MAX);
                        ql::js::rt::set_deadline_ms(0);
                        vm = make_vm(&js_sources);
                        core_harness = parse_core(&mut vm);
                        (false, Some("panic".into()))
                    }
                };
                let entry = local.by_dir.entry(top_dir).or_default();
                if ok {
                    local.passed += 1;
                    entry.0 += 1;
                } else {
                    local.failed += 1;
                    entry.1 += 1;
                    if let Some(msg) = err {
                        let b = error_bucket(&msg);
                        if let Some(pat) = sample.as_deref()
                            && msg.contains(pat)
                            && sample_count.fetch_add(1, Ordering::Relaxed) < 12
                        {
                            eprintln!("SAMPLE [{rel}]: {msg}");
                        }
                        *local.errors.entry(b).or_default() += 1;
                    }
                }
                let done = done_count.fetch_add(1, Ordering::Relaxed) + 1;
                if done.is_multiple_of(5000) || done == tests.len() {
                    eprintln!("progress: {done} / {} ({:.1}s)", tests.len(), t0.elapsed().as_secs_f64());
                }
            }
            global_stats.lock().unwrap().merge(local);
        }));
    }
    for h in handles {
        let _ = h.join();
    }

    let stats = global_stats.lock().unwrap();
    let pct = 100.0 * (stats.passed as f64) / (total as f64);
    println!("Test262: {} / {} passed ({:.2}%) in {:.2}s", stats.passed, total, pct, t0.elapsed().as_secs_f64());
    println!("\nBy directory:");
    for (dir, (p, f)) in &stats.by_dir {
        let t = p + f;
        println!("  {:12} {:6} / {:6} ({:5.1}%)", dir, p, t, 100.0 * (*p as f64) / (t.max(1) as f64));
    }
    let mut errs: Vec<(&String, &usize)> = stats.errors.iter().collect();
    errs.sort_by(|a, b| b.1.cmp(a.1));
    println!("\nTop {} failure buckets:", opts.top_errors.min(errs.len()));
    for (msg, count) in errs.into_iter().take(opts.top_errors) {
        println!("  {:6}  {}", count, msg);
    }
    let _ = call;
}
