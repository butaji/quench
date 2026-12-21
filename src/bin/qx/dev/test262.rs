//! Parallel Test262 runner for QuenchCode JS (`qc/es-rt.qc` + `qc/js-interp.qc`).

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use ql::hash::{FastMap, FastSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{shown, TrustedVmRaw};
use ql::block::Blocks;
use ql::js;
use ql::qc::boot;
use ql::qc::mix::project::{self, JS_INTERP};
use ql::qc::mix::vm_with_mix;
use ql::value::{TAG_FUNC, Value};
use ql::vm::{Args, Vm};

struct AgentHub {
    sources: Arc<Vec<(String, &'static str)>>,
    broadcasts: Mutex<Vec<(i64, usize, Option<Arc<ql::js::sab::SharedBuf>>)>>,
    bc_cv: Condvar,
    reports: Mutex<VecDeque<String>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
    shutdown: AtomicBool,
    epoch: Instant,
}

impl AgentHub {
    fn new(sources: Arc<Vec<(String, &'static str)>>) -> Arc<Self> {
        Arc::new(Self {
            sources,
            broadcasts: Mutex::new(Vec::new()),
            bc_cv: Condvar::new(),
            reports: Mutex::new(VecDeque::new()),
            handles: Mutex::new(Vec::new()),
            shutdown: AtomicBool::new(false),
            epoch: Instant::now(),
        })
    }

    fn shutdown_and_join(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.bc_cv.notify_all();
        let handles: Vec<JoinHandle<()>> = self
            .handles
            .lock()
            .map(|mut h| std::mem::take(&mut *h))
            .unwrap_or_default();
        for h in handles {
            let _ = h.join();
        }
    }
}

thread_local! {
    static CUR_MOD_PATH: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
    static CUR_IS_MODULE: RefCell<bool> = const { RefCell::new(false) };
    static AGENT_HUB: RefCell<Option<Arc<AgentHub>>> = const { RefCell::new(None) };
    static AGENT_BC_IDX: RefCell<usize> = const { RefCell::new(0) };
}

fn cur_hub() -> Option<Arc<AgentHub>> {
    AGENT_HUB.with(|h| h.borrow().clone())
}

fn agent_start(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let code = vm
        .str_bytes(vm.arg(a, 0))
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    if let Some(hub) = cur_hub() {
        let hub2 = Arc::clone(&hub);
        let h = thread::spawn(move || {
            AGENT_HUB.with(|c| *c.borrow_mut() = Some(Arc::clone(&hub2)));
            AGENT_BC_IDX.with(|c| *c.borrow_mut() = 0);
            let mut wvm = make_vm(&hub2.sources);
            install_agent_js(&mut wvm);
            ql::js::rt::set_tick_budget(TEST_TICK_BUDGET);
            ql::js::rt::set_deadline_ms(600_000);
            if let Ok(ast) = js::source_with_mode(&mut wvm, &code, "agent.js", false) {
                let ji_run = wvm.get_global(JS_INTERP.entry);
                let _ = wvm.call(ji_run, &[ast]);
                let _ = js::drain_jobs(&mut wvm);
                let poll = wvm.get_global("es-ta-poll-async");
                while poll.is(TAG_FUNC) && !hub2.shutdown.load(Ordering::SeqCst) {
                    let pending = matches!(wvm.call(poll, &[]), Ok(r) if r.first().copied() == Some(Value::TRUE));
                    if !pending { break; }
                    thread::sleep(Duration::from_millis(2));
                }
            }
            clear_limits();
            AGENT_HUB.with(|c| *c.borrow_mut() = None);
        });
        if let Ok(mut list) = hub.handles.lock() {
            list.push(h);
        }
    }
    Ok(vm.ret(a, &[Value::NIL]))
}

fn agent_broadcast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let obj = vm.arg(a, 0);
    let get_sab_id = vm.get_global("rawget");
    let id_key = vm.string(b"[[SabId]]");
    let len_key = vm.string(b"[[ByteLength]]");
    let sab_id_v = vm.call(get_sab_id, &[obj, id_key]).ok().and_then(|r| r.first().copied()).unwrap_or(Value::NIL);
    let len_v = vm.call(get_sab_id, &[obj, len_key]).ok().and_then(|r| r.first().copied()).unwrap_or(Value::NIL);
    // SAFETY: the values came from calls on this VM and are live here.
    let sab_id = match unsafe { Vm::number_unchecked(sab_id_v) } {
        Some(ql::vm::N::I(n)) => n,
        Some(ql::vm::N::F(f)) => f as i64,
        None => 0,
    };
    // SAFETY: the values came from calls on this VM and are live here.
    let byte_len = match unsafe { Vm::number_unchecked(len_v) } {
        Some(ql::vm::N::I(n)) => n.max(0) as usize,
        Some(ql::vm::N::F(f)) => f.max(0.0) as usize,
        None => 0,
    };
    if sab_id > 0
        && let Some(hub) = cur_hub()
        && let Ok(mut bcs) = hub.broadcasts.lock()
    {
        bcs.push((sab_id, byte_len, ql::js::sab::clone_sab(vm, sab_id)));
        hub.bc_cv.notify_all();
    }
    Ok(vm.ret(a, &[Value::NIL]))
}

fn agent_receive_broadcast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let cb = vm.arg(a, 0);
    let Some(hub) = cur_hub() else { return Ok(vm.ret(a, &[Value::NIL])); };
    let idx = AGENT_BC_IDX.with(|c| *c.borrow());
    let entry = {
        let Ok(mut bcs) = hub.broadcasts.lock() else { return Ok(vm.ret(a, &[Value::NIL])); };
        while bcs.len() <= idx && !hub.shutdown.load(Ordering::SeqCst) {
            bcs = match hub.bc_cv.wait_timeout(bcs, Duration::from_millis(50)) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
        if bcs.len() > idx {
            AGENT_BC_IDX.with(|c| *c.borrow_mut() = idx + 1);
            Some(bcs[idx].clone())
        } else {
            None
        }
    };
    if let Some((sab_id, byte_len, handle)) = entry {
        if let Some(handle) = handle {
            ql::js::sab::install_sab(vm, sab_id, handle);
        }
        let mk_sab = vm.get_global("es-ta-wrap-sab");
        let sab = if mk_sab.is(TAG_FUNC) {
            let id_v = vm.int(sab_id);
            let bl_v = vm.int(byte_len as i64);
            vm.call(mk_sab, &[id_v, bl_v]).ok().and_then(|r| r.first().copied()).unwrap_or(Value::NIL)
        } else {
            Value::NIL
        };
        let fn_call = vm.get_global("es-fn-call");
        let args_fn = vm.get_global("es-args-1");
        if fn_call.is(TAG_FUNC) && args_fn.is(TAG_FUNC) {
            if let Ok(ar) = vm.call(args_fn, &[sab]) && let Some(&args1) = ar.first() {
                let _ = vm.call(fn_call, &[cb, Value::NIL, args1]);
                let _ = js::drain_jobs(vm);
            }
        }
    }
    Ok(vm.ret(a, &[Value::NIL]))
}

fn agent_report(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = vm
        .str_bytes(vm.arg(a, 0))
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    if let Some(hub) = cur_hub()
        && let Ok(mut reps) = hub.reports.lock()
    {
        reps.push_back(s);
    }
    Ok(vm.ret(a, &[Value::NIL]))
}

fn agent_get_report(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let msg = cur_hub()
        .and_then(|hub| hub.reports.lock().ok()?.pop_front());
    let v = match msg {
        Some(s) => vm.string(s.as_bytes()),
        None => Value::NIL,
    };
    Ok(vm.ret(a, &[v]))
}

fn agent_sleep(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let ms_value = vm.arg(a, 0);
    // SAFETY: a native callback receives live arguments from this VM.
    let ms = match unsafe { Vm::number_unchecked(ms_value) } {
        Some(ql::vm::N::I(n)) => n.max(0) as u64,
        Some(ql::vm::N::F(f)) => f.max(0.0).min(10_000.0) as u64,
        None => 0,
    };
    thread::sleep(Duration::from_millis(ms));
    Ok(vm.ret(a, &[Value::NIL]))
}

fn agent_monotonic_now(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let ms = cur_hub()
        .map(|h| h.epoch.elapsed().as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    Ok(vm.ret(a, &[Value::float(ms)]))
}

fn install_agent_js(vm: &mut Vm) {
    let es_r = vm.get_global("ES-R");
    let rawget = vm.get_global("rawget");
    let g_key = vm.string(b"global");
    let Ok(gr) = vm.call(rawget, &[es_r, g_key]) else { return };
    let Some(&global) = gr.first() else { return };
    let es_obj_new = vm.get_global("es-obj-new");
    let es_obj_set = vm.get_global("es-obj-set");
    let host_k = vm.string(b"$262");
    let existing = vm
        .call(rawget, &[global, host_k])
        .ok()
        .and_then(|r| r.first().copied())
        .filter(|&v| v != Value::NIL);
    let host = match existing {
        Some(h) => h,
        None => {
            let Ok(r262) = vm.call(es_obj_new, &[]) else { return };
            let Some(&h) = r262.first() else { return };
            let _ = vm.call(es_obj_set, &[global, host_k, h]);
            h
        }
    };
    let Ok(rag) = vm.call(es_obj_new, &[]) else { return };
    let Some(&agent) = rag.first() else { return };
    let Ok(rtmo) = vm.call(es_obj_new, &[]) else { return };
    let Some(&timeouts) = rtmo.first() else { return };

    for (k, ms) in [(b"small".as_slice(), 200i64), (b"long".as_slice(), 1000), (b"huge".as_slice(), 10000)] {
        let kv = vm.string(k);
        let mv = vm.int(ms);
        let _ = vm.call(es_obj_set, &[timeouts, kv, mv]);
    }
    let tk = vm.string(b"timeouts");
    let _ = vm.call(es_obj_set, &[agent, tk, timeouts]);

    let agent_k = vm.string(b"agent");
    let _ = vm.call(es_obj_set, &[host, agent_k, agent]);

    let wrap = vm.get_global("es-ta-install-agent");
    if wrap.is(TAG_FUNC) {
        let _ = vm.call(wrap, &[agent]);
    }
}

fn mod_cur_path(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = CUR_MOD_PATH.with(|p| p.borrow().to_string_lossy().into_owned());
    let v = if s.is_empty() { Value::NIL } else { vm.string(s.as_bytes()) };
    Ok(vm.ret(a, &[v]))
}

fn mod_is_module(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let b = CUR_IS_MODULE.with(|m| *m.borrow());
    Ok(vm.ret(a, &[Value::bool(b)]))
}

fn js_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn mod_load_ast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let spec = vm.str_bytes(vm.arg(a, 0)).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    let base = vm.str_bytes(vm.arg(a, 1)).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    let attr_type = vm.str_bytes(vm.arg(a, 2)).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    if spec == "<module source>" {
        let ast = js::source_with_mode(vm, "", "<module source>", true)
            .map_err(|err| vm.string(err.as_bytes()))?;
        let pv = vm.string(b"<module source>");
        return Ok(vm.ret(a, &[pv, ast]));
    }
    if !spec.starts_with("./") && !spec.starts_with("../") {
        let e = vm.string(format!("SyntaxError: cannot resolve bare module specifier {spec}").as_bytes());
        return Err(e);
    }
    let base_path = if base.is_empty() {
        CUR_MOD_PATH.with(|p| p.borrow().clone())
    } else {
        PathBuf::from(&base)
    };
    let Some(dir) = base_path.parent() else {
        let e = vm.string(format!("SyntaxError: cannot resolve module {spec}").as_bytes());
        return Err(e);
    };
    let joined = dir.join(&spec);
    let abs = std::fs::canonicalize(&joined).map_err(|_| {
        vm.string(format!("SyntaxError: cannot resolve module {spec}").as_bytes())
    })?;
    let abs_str = abs.to_string_lossy().into_owned();
    if attr_type == "bytes" {
        let raw = std::fs::read(&abs).map_err(|_| {
            vm.string(format!("SyntaxError: cannot read module {spec}").as_bytes())
        })?;
        let mut arr = String::from("export default new Uint8Array(new Uint8Array([");
        for (i, b) in raw.iter().enumerate() {
            if i > 0 { arr.push(','); }
            arr.push_str(&b.to_string());
        }
        arr.push_str("]).buffer.transferToImmutable());");
        let ast = js::source_with_mode(vm, &arr, &abs_str, true).map_err(|err| vm.string(err.as_bytes()))?;
        let pv = vm.string(abs_str.as_bytes());
        return Ok(vm.ret(a, &[pv, ast]));
    }
    let src = std::fs::read_to_string(&abs).map_err(|_| {
        vm.string(format!("SyntaxError: cannot read module {spec}").as_bytes())
    })?;
    if attr_type == "text" {
        let text_mod = format!("export default {};", js_str_lit(&src));
        let ast = js::source_with_mode(vm, &text_mod, &abs_str, true).map_err(|err| vm.string(err.as_bytes()))?;
        let pv = vm.string(abs_str.as_bytes());
        return Ok(vm.ret(a, &[pv, ast]));
    }
    if attr_type == "json" {
        let json_mod = format!("export default JSON.parse({});", js_str_lit(&src));
        let ast = js::source_with_mode(vm, &json_mod, &abs_str, true).map_err(|err| vm.string(err.as_bytes()))?;
        let pv = vm.string(abs_str.as_bytes());
        return Ok(vm.ret(a, &[pv, ast]));
    }
    if !attr_type.is_empty() {
        return Err(vm.string(format!("TypeError: unsupported import attribute type '{attr_type}'").as_bytes()));
    }
    if abs.extension().and_then(|e| e.to_str()) == Some("json") {
        return Err(vm.string(b"TypeError: JSON module requires type: \"json\" attribute"));
    }
    check_module_resolution(&abs, &src, &mut FastSet::default()).map_err(|err| {
        vm.string(format!("SyntaxError: {err}").as_bytes())
    })?;
    let ast = js::source_with_mode(vm, &src, &abs_str, true).map_err(|err| {
        vm.string(err.as_bytes())
    })?;
    let pv = vm.string(abs_str.as_bytes());
    Ok(vm.ret(a, &[pv, ast]))
}

const DEFAULT_ROOT: &str = "/Users/admin/Code/GitHub/quench/tests/test262";
const TEST_TICK_BUDGET: u64 = 1_000_000_000_000;

struct Opts {
    root: PathBuf,
    filter: Option<String>,
    sample: Option<String>,
    stage: String,
    timeout_ms: u64,
    limit: Option<usize>,
    top_errors: usize,
    threads: usize,
    list_failures: bool,
    compile_tests: bool,
    files: Option<PathBuf>,
    recycle: usize,
    stats_every: usize,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut opts = Opts {
        root: PathBuf::from(DEFAULT_ROOT), filter: None, sample: None, stage: "all".into(),
        timeout_ms: 600_000, limit: None, top_errors: 25,
        threads: thread::available_parallelism().map_or(4, |n| n.get()),
        list_failures: false,
        compile_tests: true,
        files: None,
        recycle: 0,
        stats_every: 0,
    };
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        if flag == "--list-failures" {
            opts.list_failures = true;
            continue;
        }
        if flag == "--compile-tests" {
            opts.compile_tests = true;
            continue;
        }
        let val = iter.next().ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--root" => opts.root = PathBuf::from(val),
            "--filter" => opts.filter = Some(val.clone()),
            "--files" => opts.files = Some(PathBuf::from(val)),
            "--sample" => opts.sample = Some(val.clone()),
            "--stage" => opts.stage = val.clone(),
            "--timeout-ms" => opts.timeout_ms = val.parse().map_err(|_| "--timeout-ms must be u64".to_string())?,
            "--limit" => opts.limit = Some(val.parse().map_err(|_| "--limit must be usize".to_string())?),
            "--top-errors" => opts.top_errors = val.parse().map_err(|_| "--top-errors must be usize".to_string())?,
            "--threads" => opts.threads = val.parse().map_err(|_| "--threads must be usize".to_string())?,
            "--recycle" => opts.recycle = val.parse().map_err(|_| "--recycle must be usize".to_string())?,
            "--stats" => opts.stats_every = val.parse().map_err(|_| "--stats must be usize".to_string())?,
            other => return Err(format!("unknown option: {other}")),
        }
    }
    Ok(opts)
}

#[derive(Default)]
struct Meta {
    neg_phase: Option<String>,
    neg_type: Option<String>,
    only_strict: bool,
    raw: bool,
    module: bool,
    is_async: bool,
    can_block_is_false: bool,
    includes: Vec<String>,
}

fn split_yaml_list(s: &str) -> Option<impl Iterator<Item = &str>> {
    s.trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map(|inner| inner.split(',').map(str::trim).filter(|s| !s.is_empty()))
}

fn set_flag(m: &mut Meta, f: &str) {
    match f {
        "onlyStrict" => m.only_strict = true,
        "raw" => m.raw = true,
        "module" => m.module = true,
        "async" => m.is_async = true,
        "CanBlockIsFalse" => m.can_block_is_false = true,
        _ => {}
    }
}

fn parse_meta(src: &str) -> Meta {
    let mut m = Meta::default();
    let Some(yaml) = src.find("/*---").and_then(|i| src[i + 5..].split_once("---*/").map(|(y, _)| y)) else { return m; };
    let mut section = "";
    for raw_line in yaml.split(['\n', '\r']) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') { continue; }
        if !raw_line.starts_with(char::is_whitespace) {
            section = if trimmed.starts_with("negative:") { "negative" }
            else if let Some(after) = trimmed.strip_prefix("flags:") {
                if let Some(items) = split_yaml_list(after) { items.for_each(|f| set_flag(&mut m, f)); "" } else { "flags" }
            } else if let Some(after) = trimmed.strip_prefix("includes:") {
                if let Some(items) = split_yaml_list(after) { m.includes.extend(items.map(str::to_string)); "" } else { "includes" }
            } else { "" };
        } else {
            match section {
                "negative" => {
                    if let Some(v) = trimmed.strip_prefix("phase:") { m.neg_phase = Some(v.trim().to_string()); }
                    else if let Some(v) = trimmed.strip_prefix("type:") { m.neg_type = Some(v.trim().to_string()); }
                }
                "flags" => if let Some(v) = trimmed.strip_prefix('-') { set_flag(&mut m, v.trim()); },
                "includes" => if let Some(v) = trimmed.strip_prefix('-').map(str::trim).filter(|s| !s.is_empty()) { m.includes.push(v.to_string()); },
                _ => {}
            }
        }
    }
    m
}

fn collect_tests(dir: &Path, root_test: &Path, filter: Option<&str>, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_tests(&p, root_test, filter, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("js")
            && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("_FIXTURE.js"))
        {
            let rel = p.strip_prefix(root_test).unwrap_or(&p).to_string_lossy().into_owned();
            if filter.is_none_or(|f| rel.contains(f)) {
                out.push((rel, p));
            }
        }
    }
}

fn error_bucket(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or(msg).trim();
    let after = line.find(".js: ").map_or(line, |i| &line[i + 5..]);
    if let Some(pos) = after.find("not supported") {
        return after[..pos + "not supported".len()].chars().take(80).collect();
    }
    after.chars().take(80).collect()
}

fn clear_limits() {
    ql::js::rt::set_tick_budget(u64::MAX);
    ql::js::rt::set_deadline_ms(0);
}

fn make_vm(sources: &[(String, &str)]) -> Vm {
    clear_limits();
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    ql::lib::open_all(&mut vm);
    ql::js::open(&mut vm);
    vm.register_native("js-mod-cur-path", mod_cur_path);
    vm.register_native("js-mod-is-module", mod_is_module);
    vm.register_native("js-mod-load-ast", mod_load_ast);
    vm.register_native("js-agent-start", agent_start);
    vm.register_native("js-agent-broadcast", agent_broadcast);
    vm.register_native("js-agent-recv", agent_receive_broadcast);
    vm.register_native("js-agent-report", agent_report);
    vm.register_native("js-agent-get-report", agent_get_report);
    vm.register_native("js-agent-sleep", agent_sleep);
    vm.register_native("js-agent-now", agent_monotonic_now);
    ql::js::load(&mut vm, sources).expect("load the JS sources");
    vm
}

/// A JS exception's name and message (`ql::js::error_name_and_message`), with the limits cleared.
fn extract_err_name_and_msg(vm: &mut Vm, err: Value) -> (Option<String>, String) {
    clear_limits();
    ql::js::error_name_and_message(vm, err)
}

fn b_str(b: &Blocks, r: ql::block::Ref) -> Option<&str> {
    match b.atom(r) {
        ql::block::Atom::Str(s) => std::str::from_utf8(s).ok(),
        _ => None,
    }
}

fn collect_pat_names(b: &Blocks, r: ql::block::Ref, out: &mut FastMap<String, String>) {
    if let Some(s) = b_str(b, r) {
        out.insert(s.to_string(), s.to_string());
        return;
    }
    let Some(items) = b.list(r) else { return };
    let Some((&head, args)) = items.split_first() else { return };
    match b_str(b, head) {
        Some("DefaultPat") if !args.is_empty() => collect_pat_names(b, args[0], out),
        Some("ArrPat") if args.len() >= 2 => {
            if let Some(elems) = b.list(args[0]) {
                for &el in elems { collect_pat_names(b, el, out); }
            }
            collect_pat_names(b, args[1], out);
        }
        Some("ObjPat") if args.len() >= 2 => {
            if let Some(props) = b.list(args[0]) {
                for &p in props {
                    if let Some(pi) = b.list(p) && pi.len() >= 3 {
                        collect_pat_names(b, pi[2], out);
                    }
                }
            }
            collect_pat_names(b, args[1], out);
        }
        _ => {}
    }
}

#[derive(Default)]
struct ModInfo {
    imports: Vec<(String, String)>,
    local_imports: FastMap<String, (String, String)>,
    source_locals: FastSet<String>,
    local_exports: FastMap<String, String>,
    reexports: FastMap<String, (String, String)>,
    star_exports: Vec<String>,
    specs: Vec<String>,
    json_specs: FastSet<String>,
}

fn parse_mod_info(path: &Path, src: &str) -> Result<ModInfo, String> {
    let mut b = Blocks::default();
    let ast = js::parse_with_mode(&mut b, src, &path.to_string_lossy(), true)?;
    let mut info = ModInfo::default();
    let Some(prog) = b.list(ast) else { return Ok(info) };
    let Some(&stmts_ref) = prog.get(1) else { return Ok(info) };
    let Some(stmts) = b.list(stmts_ref) else { return Ok(info) };
    for &st in stmts {
        let Some(items) = b.list(st) else { continue };
        let Some((&head, args)) = items.split_first() else { continue };
        match b_str(&b, head) {
            Some("Import") if args.len() >= 2 => {
                if let Some(spec) = b_str(&b, args[0]) {
                    info.specs.push(spec.to_string());
                    let is_source = matches!(
                        args.get(4).map(|&r| b.atom(r)),
                        Some(ql::block::Atom::Int(1)) | Some(ql::block::Atom::Bool(true))
                    );
                    if matches!(args.get(3).and_then(|&r| b_str(&b, r)), Some("json" | "text" | "bytes")) {
                        info.json_specs.insert(spec.to_string());
                    }
                    if let Some(list) = b.list(args[1]) {
                        for &sp in list {
                            if let Some(si) = b.list(sp) && si.len() >= 3
                                && let (Some(loc), Some(imp)) = (b_str(&b, si[1]), b_str(&b, si[2]))
                            {
                                info.local_imports.insert(loc.to_string(), (spec.to_string(), imp.to_string()));
                                if is_source {
                                    info.source_locals.insert(loc.to_string());
                                } else if imp != "*" {
                                    info.imports.push((spec.to_string(), imp.to_string()));
                                }
                            }
                        }
                    }
                }
            }
            Some("ExportAll") if args.len() >= 2 => {
                if let Some(spec) = b_str(&b, args[0]) {
                    info.specs.push(spec.to_string());
                    if let Some(exp) = b_str(&b, args[1]) {
                        info.reexports.insert(exp.to_string(), (spec.to_string(), "*".to_string()));
                    } else {
                        info.star_exports.push(spec.to_string());
                    }
                }
            }
            Some("ExportDefault") => {
                info.local_exports.insert("default".to_string(), "*default*".to_string());
            }
            Some("ExportNamed") if args.len() >= 3 => {
                if let Some(di) = b.list(args[0]) && let Some((&dh, dargs)) = di.split_first() {
                    match b_str(&b, dh) {
                        Some("VarDecl") if dargs.len() >= 2 => {
                            if let Some(decls) = b.list(dargs[1]) {
                                for &d in decls {
                                    if let Some(dli) = b.list(d) && dli.len() >= 2 {
                                        collect_pat_names(&b, dli[1], &mut info.local_exports);
                                    }
                                }
                            }
                        }
                        Some("FuncDecl") if !dargs.is_empty() => {
                            if let Some(name) = b_str(&b, dargs[0]) {
                                info.local_exports.insert(name.to_string(), name.to_string());
                            }
                        }
                        Some("ClassDecl") if !dargs.is_empty() => {
                            if let Some(ci) = b.list(dargs[0]) && ci.len() >= 2
                                && let Some(name) = b_str(&b, ci[1])
                            {
                                info.local_exports.insert(name.to_string(), name.to_string());
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(specs) = b.list(args[2]) {
                    for &sp in specs {
                        if let Some(si) = b.list(sp) && si.len() >= 3
                            && let (Some(loc), Some(exp)) = (b_str(&b, si[1]), b_str(&b, si[2]))
                        {
                            info.local_exports.insert(exp.to_string(), loc.to_string());
                        }
                    }
                }
            }
            Some("ExportFrom") if args.len() >= 2 => {
                if let Some(spec) = b_str(&b, args[0]) {
                    info.specs.push(spec.to_string());
                    if let Some(specs) = b.list(args[1]) {
                        for &sp in specs {
                            if let Some(si) = b.list(sp) && si.len() >= 3
                                && let (Some(loc), Some(exp)) = (b_str(&b, si[1]), b_str(&b, si[2]))
                            {
                                info.reexports.insert(exp.to_string(), (spec.to_string(), loc.to_string()));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(info)
}

#[derive(Clone, PartialEq, Eq)]
enum ExpRes { None, Ambiguous, Found(PathBuf, String) }

fn resolve_export(
    mod_path: &Path,
    export_name: &str,
    graph: &FastMap<PathBuf, ModInfo>,
    resolve_set: &mut FastSet<(PathBuf, String)>,
) -> ExpRes {
    let key = (mod_path.to_path_buf(), export_name.to_string());
    if !resolve_set.insert(key) {
        return ExpRes::None;
    }
    if export_name == "*" {
        return ExpRes::Found(mod_path.to_path_buf(), "*".to_string());
    }
    let Some(info) = graph.get(mod_path) else { return ExpRes::None };
    let Some(dir) = mod_path.parent() else { return ExpRes::None };
    if let Some(local) = info.local_exports.get(export_name) {
        if let Some((spec, imp_name)) = info.local_imports.get(local) {
            if info.source_locals.contains(local) {
                if spec == "<module source>" {
                    return ExpRes::Found(PathBuf::from("<module source>"), "source".to_string());
                }
                let Ok(target) = std::fs::canonicalize(dir.join(spec)) else { return ExpRes::None };
                return ExpRes::Found(target, "source".to_string());
            }
            let Ok(target) = std::fs::canonicalize(dir.join(spec)) else { return ExpRes::None };
            return resolve_export(&target, imp_name, graph, resolve_set);
        }
        return ExpRes::Found(mod_path.to_path_buf(), local.clone());
    }
    if let Some((spec, remote)) = info.reexports.get(export_name) {
        let Ok(target) = std::fs::canonicalize(dir.join(spec)) else { return ExpRes::None };
        return resolve_export(&target, remote, graph, resolve_set);
    }
    if export_name == "default" {
        return ExpRes::None;
    }
    let mut star_res = ExpRes::None;
    for spec in &info.star_exports {
        let Ok(target) = std::fs::canonicalize(dir.join(spec)) else { continue };
        match resolve_export(&target, export_name, graph, resolve_set) {
            ExpRes::None => {}
            ExpRes::Ambiguous => return ExpRes::Ambiguous,
            ExpRes::Found(m2, b2) => match &star_res {
                ExpRes::None => star_res = ExpRes::Found(m2, b2),
                ExpRes::Found(m1, b1) if m1 == &m2 && b1 == &b2 => {}
                _ => return ExpRes::Ambiguous,
            },
        }
    }
    star_res
}

fn json_module_valid(src: &[u8]) -> bool {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') { *i += 1; }
    }
    fn string(b: &[u8], i: &mut usize) -> bool {
        if *i >= b.len() || b[*i] != b'"' { return false; }
        *i += 1;
        while *i < b.len() {
            match b[*i] {
                b'"' => { *i += 1; return true; }
                b'\\' => {
                    *i += 1;
                    if *i >= b.len() { return false; }
                    match b[*i] {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => *i += 1,
                        b'u' => {
                            if *i + 4 >= b.len() { return false; }
                            if !b[*i + 1..=*i + 4].iter().all(|c| c.is_ascii_hexdigit()) { return false; }
                            *i += 5;
                        }
                        _ => return false,
                    }
                }
                0..=0x1f => return false,
                _ => *i += 1,
            }
        }
        false
    }
    fn number(b: &[u8], i: &mut usize) -> bool {
        let start = *i;
        if *i < b.len() && b[*i] == b'-' { *i += 1; }
        if *i >= b.len() { return false; }
        if b[*i] == b'0' { *i += 1; }
        else if b[*i].is_ascii_digit() { while *i < b.len() && b[*i].is_ascii_digit() { *i += 1; } }
        else { return false; }
        if *i < b.len() && b[*i] == b'.' {
            *i += 1;
            if *i >= b.len() || !b[*i].is_ascii_digit() { return false; }
            while *i < b.len() && b[*i].is_ascii_digit() { *i += 1; }
        }
        if *i < b.len() && (b[*i] == b'e' || b[*i] == b'E') {
            *i += 1;
            if *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') { *i += 1; }
            if *i >= b.len() || !b[*i].is_ascii_digit() { return false; }
            while *i < b.len() && b[*i].is_ascii_digit() { *i += 1; }
        }
        *i > start
    }
    fn value(b: &[u8], i: &mut usize) -> bool {
        ws(b, i);
        if *i >= b.len() { return false; }
        match b[*i] {
            b'"' => string(b, i),
            b'{' => {
                *i += 1; ws(b, i);
                if *i < b.len() && b[*i] == b'}' { *i += 1; return true; }
                loop {
                    ws(b, i);
                    if !string(b, i) { return false; }
                    ws(b, i);
                    if *i >= b.len() || b[*i] != b':' { return false; }
                    *i += 1;
                    if !value(b, i) { return false; }
                    ws(b, i);
                    if *i >= b.len() { return false; }
                    match b[*i] {
                        b',' => *i += 1,
                        b'}' => { *i += 1; return true; }
                        _ => return false,
                    }
                }
            }
            b'[' => {
                *i += 1; ws(b, i);
                if *i < b.len() && b[*i] == b']' { *i += 1; return true; }
                loop {
                    if !value(b, i) { return false; }
                    ws(b, i);
                    if *i >= b.len() { return false; }
                    match b[*i] {
                        b',' => *i += 1,
                        b']' => { *i += 1; return true; }
                        _ => return false,
                    }
                }
            }
            b't' => { if b[*i..].starts_with(b"true") { *i += 4; true } else { false } }
            b'f' => { if b[*i..].starts_with(b"false") { *i += 5; true } else { false } }
            b'n' => { if b[*i..].starts_with(b"null") { *i += 4; true } else { false } }
            _ => number(b, i),
        }
    }
    let mut i = 0;
    value(src, &mut i) && { ws(src, &mut i); i == src.len() }
}

fn load_mod_graph(path: &Path, src: &str, graph: &mut FastMap<PathBuf, ModInfo>) -> Result<PathBuf, String> {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if graph.contains_key(&abs) {
        return Ok(abs);
    }
    let info = parse_mod_info(&abs, src)?;
    let specs = info.specs.clone();
    let json_specs = info.json_specs.clone();
    graph.insert(abs.clone(), info);
    let Some(dir) = abs.parent() else { return Ok(abs) };
    for spec in specs {
        if spec == "<module source>" {
            graph.entry(PathBuf::from("<module source>")).or_insert_with(ModInfo::default);
            continue;
        }
        if !spec.starts_with("./") && !spec.starts_with("../") {
            return Err(format!("cannot resolve bare module specifier {spec}"));
        }
        let target = dir.join(&spec);
        let t_abs = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        if json_specs.contains(&spec) {
            let data = std::fs::read(&target).map_err(|_| format!("cannot read JSON module {spec}"))?;
            let text = std::str::from_utf8(&data).map_err(|_| format!("invalid UTF-8 in JSON module {spec}"))?;
            if !json_module_valid(text.as_bytes()) {
                return Err(format!("invalid JSON module {spec}"));
            }
            let mut jinfo = ModInfo::default();
            jinfo.local_exports.insert("default".to_string(), "*default*".to_string());
            graph.entry(t_abs).or_insert(jinfo);
            continue;
        }
        let fixture = std::fs::read_to_string(&target).map_err(|_| format!("cannot resolve module {spec}"))?;
        load_mod_graph(&target, &fixture, graph)?;
    }
    Ok(abs)
}

fn check_module_resolution(path: &Path, src: &str, _visited: &mut FastSet<PathBuf>) -> Result<(), String> {
    let mut graph = FastMap::default();
    load_mod_graph(path, src, &mut graph)?;
    for (mpath, info) in &graph {
        let Some(dir) = mpath.parent() else { continue };
        for (spec, imp_name) in &info.imports {
            let target = std::fs::canonicalize(dir.join(spec)).map_err(|_| format!("cannot resolve module {spec}"))?;
            if !matches!(resolve_export(&target, imp_name, &graph, &mut FastSet::default()), ExpRes::Found(..)) {
                return Err(format!("cannot resolve import '{imp_name}' from '{spec}'"));
            }
        }
        for (exp_name, (spec, remote)) in &info.reexports {
            let target = std::fs::canonicalize(dir.join(spec)).map_err(|_| format!("cannot resolve module {spec}"))?;
            if !matches!(resolve_export(&target, remote, &graph, &mut FastSet::default()), ExpRes::Found(..)) {
                return Err(format!("cannot resolve export '{exp_name}' from '{spec}'"));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Stats {
    passed: usize,
    failed: usize,
    by_dir: BTreeMap<String, (usize, usize)>,
    errors: FastMap<String, usize>,
}

impl Stats {
    fn merge(&mut self, other: Stats) {
        self.passed += other.passed;
        self.failed += other.failed;
        for (k, (p, f)) in other.by_dir { let e = self.by_dir.entry(k).or_default(); e.0 += p; e.1 += f; }
        for (k, v) in other.errors { *self.errors.entry(k).or_default() += v; }
    }
}

#[derive(Clone, Copy)]
enum CachedHarness {
    Compiled(Value),
    Ast(Value),
}

fn compile_harness(vm: &mut Vm, compiler: Option<Value>, code: &str, name: &str) -> Result<CachedHarness, String> {
    let ast = js::source_with_mode(vm, code, name, false)?;
    vm.root_forever(ast);
    if code.len() <= 20_000 && let Some(compile) = compiler {
        let compiled = vm.rooted(|vm, r| {
            // SAFETY: the compiler and AST are live Values rooted in this VM's active scope.
            let residual = unsafe { project::generate_unchecked(vm, r, compile, ast, "js") }?;
            // SAFETY: the residual was produced by the compiler in this VM.
            let proto = unsafe { boot::residual_unchecked(vm, residual, name) }?;
            let main = vm.load(Box::new(proto));
            // SAFETY: the loaded function belongs to this VM and the root scope is active.
            Ok::<Value, String>(unsafe { r.push_unchecked(vm, main) })
        });
        if let Ok(main) = compiled {
            vm.root_forever(main);
            return Ok(CachedHarness::Compiled(main));
        }
    }
    Ok(CachedHarness::Ast(ast))
}

fn run_one(
    vm: &mut Vm,
    compiler: Option<Value>,
    js_sources: &Arc<Vec<(String, &'static str)>>,
    harness_dir: &Path,
    core_harness: &[CachedHarness],
    harness_cache: &mut FastMap<String, Result<CachedHarness, String>>,
    timeout_ms: u64,
    compile_tests: bool,
    rel: &str,
    path: &Path,
) -> (bool, Option<String>) {
    let Ok(src) = std::fs::read_to_string(path) else {
        return (false, Some("read error".into()));
    };
    let meta = parse_meta(&src);
    let neg_phase = meta.neg_phase.as_deref();
    let is_parse_neg = matches!(neg_phase, Some("parse" | "early"));
    let is_res_neg = matches!(neg_phase, Some("resolution"));
    let full_src = if meta.only_strict && !meta.raw && !meta.module && !src.starts_with("#!") {
        format!("\"use strict\";\n{src}")
    } else {
        src
    };

    // Phase 1: parse & early errors (fast, no VM execution for negative parse/resolution tests)
    let mut b = Blocks::default();
    if let Err(err) = js::parse_with_mode(&mut b, &full_src, rel, meta.module) {
        return if is_parse_neg || is_res_neg { (true, None) } else { (false, Some(err)) };
    }
    if is_parse_neg {
        return (false, Some(format!("expected {neg_phase:?} error ({:?}), but parsed ok", meta.neg_type)));
    }
    if is_res_neg {
        if meta.module && check_module_resolution(path, &full_src, &mut FastSet::default()).is_err() {
            return (true, None);
        }
        return (false, Some("expected resolution error".into()));
    }

    // Pre-compile any uncached include harnesses before `vm.blocks.mark()` so
    // `vm.blocks.truncate(mark)` at the end of this test preserves them.
    let mut includes = Vec::with_capacity(meta.includes.len());
    if !meta.raw {
        for h in &meta.includes {
            let entry = harness_cache
                .entry(h.clone())
                .or_insert_with(|| {
                    let code = std::fs::read_to_string(harness_dir.join(h)).map_err(|_| format!("missing harness {h}"))?;
                    compile_harness(vm, compiler, &code, h)
                })
                .clone();
            includes.push((h.as_str(), entry));
        }
    }

    // Phase 2: execute in VM with a clean realm (never let prior deadlines abort reset)
    let mark = vm.blocks.mark();
    clear_limits();
    let reset = vm.get_global("es-realm-reset");
    if reset.is(TAG_FUNC) && let Err(e) = vm.call(reset, &[]) {
        vm.truncate_blocks(mark);
        vm.collect_soon();
        return (false, Some(format!("es-realm-reset failed: {}", shown(vm, e))));
    }
    let hub = AgentHub::new(Arc::clone(js_sources));
    AGENT_HUB.with(|c| *c.borrow_mut() = Some(Arc::clone(&hub)));
    install_agent_js(vm);
    if !meta.is_async {
        let rm = vm.get_global("es-remove-done");
        if rm.is(TAG_FUNC) {
            let _ = vm.call(rm, &[]);
        }
    }
    ql::js::sab::set_can_block(!meta.can_block_is_false);
    ql::js::rt::set_tick_budget(TEST_TICK_BUDGET);
    ql::js::rt::set_deadline_ms(timeout_ms);

    let run_ast = |vm: &mut Vm, ast: Value| -> Result<(), (Option<String>, String)> {
        let ji_run = vm.get_global(JS_INTERP.entry);
        vm.call(ji_run, &[ast]).map(drop).map_err(|e| extract_err_name_and_msg(vm, e))
    };
    let run_harness = |vm: &mut Vm, h: CachedHarness| -> Result<(), (Option<String>, String)> {
        match h {
            CachedHarness::Compiled(main) => vm.call(main, &[]).map(drop).map_err(|e| extract_err_name_and_msg(vm, e)),
            CachedHarness::Ast(ast) => run_ast(vm, ast),
        }
    };
    let run_file = |vm: &mut Vm, code: &str, name: &str, is_mod: bool| -> Result<(), (Option<String>, String)> {
        let ast = js::source_with_mode(vm, code, name, is_mod).map_err(|e| (None, e))?;
        if compile_tests && !is_mod && let Some(compiler) = compiler {
            let compiled = vm.rooted(|vm, r| {
                // SAFETY: the compiler and AST are live Values rooted in this VM's active scope.
                let residual = unsafe { project::generate_unchecked(vm, r, compiler, ast, "js") }?;
                // SAFETY: the residual was produced by the compiler in this VM.
                let proto = unsafe { boot::residual_unchecked(vm, residual, name) }?;
                let main = vm.load(Box::new(proto));
                // SAFETY: the loaded function belongs to this VM and the root scope is active.
                Ok::<Value, String>(unsafe { r.push_unchecked(vm, main) })
            });
            if let Ok(main) = compiled {
                return vm.with_roots(&[main], |vm| {
                    vm.call(main, &[]).map(drop).map_err(|e| extract_err_name_and_msg(vm, e))
                });
            }
        }
        vm.with_roots(&[ast], |vm| run_ast(vm, ast))
    };

    let exec_res = (|| -> Result<(), (Option<String>, String)> {
        if !meta.raw {
            for &h in core_harness {
                run_harness(vm, h)?;
            }
            for (_, entry) in &includes {
                let h = entry.as_ref().map_err(|e| (None, e.clone()))?;
                run_harness(vm, *h)?;
            }
        }
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        CUR_MOD_PATH.with(|p| *p.borrow_mut() = abs);
        CUR_IS_MODULE.with(|m| *m.borrow_mut() = meta.module);
        let init = vm.get_global("ji-init-dyn-import");
        if init.is(TAG_FUNC) {
            let _ = vm.call(init, &[]);
        }
        let r = run_file(vm, &full_src, rel, meta.module);
        CUR_MOD_PATH.with(|p| p.borrow_mut().clear());
        CUR_IS_MODULE.with(|m| *m.borrow_mut() = false);
        r
    })();

    let done_called = |vm: &mut Vm| -> bool {
        let es_r = vm.get_global("ES-R");
        let rawget = vm.get_global("rawget");
        let k = vm.string(b"done-called");
        matches!(vm.call(rawget, &[es_r, k]).ok().and_then(|r| r.first().copied()), Some(v) if v == Value::TRUE)
    };
    let mut async_done_ok = exec_res.is_ok() && meta.is_async && {
        let done_fn = vm.get_global("es-done-status");
        done_fn.is(TAG_FUNC) && matches!(vm.call(done_fn, &[]), Ok(r) if r.first().copied() == Some(Value::TRUE))
    };
    if exec_res.is_ok() && meta.is_async && !async_done_ok {
        let poll_fn = vm.get_global("es-ta-poll-async");
        let done_fn = vm.get_global("es-done-status");
        let start = Instant::now();
        while !async_done_ok && poll_fn.is(TAG_FUNC) && start.elapsed() < Duration::from_millis(timeout_ms) {
            let pending = matches!(vm.call(poll_fn, &[]), Ok(r) if r.first().copied() == Some(Value::TRUE));
            async_done_ok = done_fn.is(TAG_FUNC) && matches!(vm.call(done_fn, &[]), Ok(r) if r.first().copied() == Some(Value::TRUE));
            if async_done_ok || done_called(vm) || !pending { break; }
            thread::sleep(Duration::from_millis(2));
        }
    }
    clear_limits();
    ql::js::sab::set_can_block(true);
    hub.shutdown_and_join();
    AGENT_HUB.with(|c| *c.borrow_mut() = None);
    ql::js::sab::clear(vm);
    vm.truncate_blocks(mark);
    vm.collect_soon();

    match (neg_phase, exec_res) {
        (Some("runtime"), Err((t, msg))) => match &meta.neg_type {
            Some(exp) if t.as_deref() != Some(exp.as_str()) => (false, Some(format!("expected runtime {exp}, got {msg}"))),
            _ => (true, None),
        },
        (Some("runtime"), Ok(())) => (false, Some(format!("expected runtime {:?}, but succeeded", meta.neg_type))),
        (_, Ok(())) if meta.is_async && !async_done_ok => {
            let es_r = vm.get_global("ES-R");
            let rawget = vm.get_global("rawget");
            let k = vm.string(b"done-err");
            let detail = vm
                .call(rawget, &[es_r, k])
                .ok()
                .and_then(|r| r.first().copied())
                .filter(|&v| v != Value::NIL)
                .map(|v| {
                    let (_, msg) = extract_err_name_and_msg(vm, v);
                    msg
                })
                .filter(|s| !s.is_empty() && s != "undefined" && s != "nil");
            let msg = match detail {
                Some(m) => format!("async $DONE({m})"),
                None => "async $DONE not called or errored".into(),
            };
            (false, Some(msg))
        }
        (_, Ok(())) => (true, None),
        (_, Err((_, msg))) => (false, Some(msg)),
    }
}

pub fn command(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    #[cfg(feature = "clif")]
    {
        ql::vm::clif::install(&ql::qc::algebra::handler_sources())?;
        ql::vm::clif::disable_tiers();
    }
    let t0 = Instant::now();
    let test_dir = opts.root.join("test");
    let harness_dir = opts.root.join("harness");
    let stage_dir = match opts.stage.as_str() {
        "all" => test_dir.clone(),
        "builtins" | "built-ins" => test_dir.join("built-ins"),
        other => test_dir.join(other),
    };
    let mut tests = Vec::new();
    collect_tests(&stage_dir, &test_dir, opts.filter.as_deref(), &mut tests);
    if let Some(file) = &opts.files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let wanted: FastSet<String> = text.lines().map(|l| l.trim())
            .filter_map(|l| l.strip_prefix("FAIL\t").unwrap_or(l).split('\t').next().map(str::to_string))
            .filter(|l| !l.is_empty()).collect();
        tests.retain(|(rel, _)| wanted.contains(rel));
    }
    tests.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(lim) = opts.limit {
        tests.truncate(lim);
    }
    let total = tests.len();
    if total == 0 {
        return Err(format!("no tests found under {}", test_dir.display()));
    }

    let js_sources = Arc::new(ql::js::sources().expect("read the JS sources"));
    let p2_blocks: Arc<Option<String>> = Arc::new(
        ql::on_big_stack(|| project::compiler(&JS_INTERP, &ql::qc::algebra::source))
            .ok()
            .map(|g| g.blocks),
    );
    let tests = Arc::new(tests);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let done_count = Arc::new(AtomicUsize::new(0));
    let global_stats = Arc::new(Mutex::new(Stats::default()));
    let sample = Arc::new(opts.sample);
    let sample_count = Arc::new(AtomicUsize::new(0));
    let n_threads = opts.threads.max(1).min(total);
    let timeout_ms = opts.timeout_ms;
    let list_failures = opts.list_failures;
    let compile_tests = opts.compile_tests;
    let recycle = opts.recycle;
    let stats_every = opts.stats_every;

    let handles: Vec<_> = (0..n_threads)
        .map(|_| {
            let (tests, next_idx, done_count, global_stats, sample, sample_count, js_sources, p2_blocks, harness_dir) = (
                Arc::clone(&tests), Arc::clone(&next_idx), Arc::clone(&done_count),
                Arc::clone(&global_stats), Arc::clone(&sample), Arc::clone(&sample_count),
                Arc::clone(&js_sources), Arc::clone(&p2_blocks), harness_dir.clone(),
            );
            thread::Builder::new()
                .stack_size(32 * 1024 * 1024)
                .spawn(move || {
                    let load_compiler = |vm: &mut Vm| -> Option<Value> {
                        let blocks = p2_blocks.as_deref()?;
                        let compile = vm.rooted(|vm, r| project::load_blocks(vm, r, blocks, "jsc")).ok()?;
                        vm.root_forever(compile);
                        Some(compile)
                    };
                    let parse_core = |vm: &mut Vm, compiler: Option<Value>| -> Vec<CachedHarness> {
                        ["sta.js", "assert.js"]
                            .into_iter()
                            .filter_map(|h| {
                                let code = std::fs::read_to_string(harness_dir.join(h)).ok()?;
                                compile_harness(vm, compiler, &code, h).ok()
                            })
                            .collect()
                    };
                    let mut vm = make_vm(&js_sources);
                    let mut compiler = load_compiler(&mut vm);
                    let mut core_harness = parse_core(&mut vm, compiler);
                    let mut harness_cache = FastMap::default();
                    let mut local = Stats::default();
                    let mut ran = 0usize;
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= tests.len() { break; }
                        let (rel, path) = &tests[idx];
                        let top_dir = rel.split('/').next().unwrap_or("other").to_string();
                        let (ok, err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            run_one(&mut vm, compiler, &js_sources, &harness_dir, &core_harness, &mut harness_cache, timeout_ms, compile_tests, rel, path)
                        }))
                        .unwrap_or_else(|_| {
                            vm = make_vm(&js_sources);
                            compiler = load_compiler(&mut vm);
                            core_harness = parse_core(&mut vm, compiler);
                            harness_cache.clear();
                            (false, Some("panic".into()))
                        });
                        let entry = local.by_dir.entry(top_dir).or_default();
                        if ok {
                            local.passed += 1;
                            entry.0 += 1;
                        } else {
                            local.failed += 1;
                            entry.1 += 1;
                            if let Some(msg) = err {
                                if let Some(pat) = sample.as_deref()
                                    && msg.contains(pat)
                                    && sample_count.fetch_add(1, Ordering::Relaxed) < 12
                                {
                                    eprintln!("SAMPLE [{rel}]: {msg}");
                                }
                                if list_failures {
                                    eprintln!("FAIL\t{rel}\t{}", msg.replace('\n', " "));
                                }
                                *local.errors.entry(error_bucket(&msg)).or_default() += 1;
                            }
                        }
                        let done = done_count.fetch_add(1, Ordering::Relaxed) + 1;
                        if done % 1000 == 0 || done == tests.len() {
                            eprintln!("progress: {done} / {} ({:.1}s)", tests.len(), t0.elapsed().as_secs_f64());
                        }
                        ran += 1;
                        if stats_every > 0 && ran % stats_every == 0 {
                            let st = vm.heap_stats();
                            eprintln!("STATS ran={ran} arena={} tables={} funcs={} funs={} strs={} shapes={} pinned={} blocks={} syms={} block_strs={}", st.arena_bytes, st.tables, st.funcs, st.funs, st.strs, st.shapes, st.pinned, st.block_nodes, st.block_syms, st.block_strs);
                        }
                        if recycle > 0 && ran % recycle == 0 {
                            vm = make_vm(&js_sources);
                            compiler = load_compiler(&mut vm);
                            core_harness = parse_core(&mut vm, compiler);
                            harness_cache.clear();
                        }
                    }
                    global_stats.lock().unwrap().merge(local);
                })
                .expect("spawn test262 worker")
        })
        .collect();
    for h in handles {
        let _ = h.join();
    }

    let stats = global_stats.lock().unwrap();
    println!("Test262: {} / {} passed ({:.2}%) in {:.2}s", stats.passed, total, 100.0 * stats.passed as f64 / total as f64, t0.elapsed().as_secs_f64());
    println!("\nBy directory:");
    for (dir, (p, f)) in &stats.by_dir {
        let t = p + f;
        println!("  {:12} {:6} / {:6} ({:5.1}%)", dir, p, t, 100.0 * *p as f64 / t.max(1) as f64);
    }
    let mut errs: Vec<_> = stats.errors.iter().collect();
    errs.sort_by(|a, b| b.1.cmp(a.1));
    println!("\nTop {} failure buckets:", opts.top_errors.min(errs.len()));
    for (msg, count) in errs.into_iter().take(opts.top_errors) {
        println!("  {:6}  {}", count, msg);
    }
    Ok(())
}
