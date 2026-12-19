//! Standalone JS interpreter CLI for `v2-experimental` (`qc/es-*.qc` + `qc/js-interp.qc`).

use std::time::Instant;

use ql::js;
use ql::qc::mix::project::JS_INTERP;
use ql::qc::mix::{call, shown, vm_with_mix};
use ql::value::{TAG_FUNC, Value};
use ql::vm::Vm;

fn format_js_error(vm: &mut Vm, err: Value) -> String {
    let check = vm.get_global("es-err?");
    if check.is(TAG_FUNC)
        && let Ok(r) = vm.call(check, &[err])
        && r.first().copied() == Some(Value::TRUE)
    {
        let unwrap = vm.get_global("es-err-val");
        if let Ok(vr) = vm.call(unwrap, &[err])
            && let Some(&inner) = vr.first()
        {
            if let Ok(s) = call(vm, "es-to-str", &[inner])
                && let Some(b) = vm.str_bytes(s)
            {
                return String::from_utf8_lossy(b).into_owned();
            }
            return shown(vm, inner);
        }
    }
    shown(vm, err)
}

fn run() -> Result<(), String> {
    let timing = std::env::var_os("QUENCH_TIMING").is_some();
    let path = std::env::args().nth(1).ok_or("usage: quench-js FILE.js")?;
    let src = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let t0 = Instant::now();
    ql::qc::disk::adopt()?;
    let (mut vm, _) = vm_with_mix()?;
    ql::lib::open_all(&mut vm);
    js::open(&mut vm);
    let sources = js::sources()?;
    js::load(&mut vm, &sources)?;
    let t_load = Instant::now();
    let ast = js::source(&mut vm, &src, &path)?;
    vm.registry.push(ast);
    let t_parse = Instant::now();
    let res = call(&mut vm, JS_INTERP.entry, &[ast]);
    let t_eval = Instant::now();
    vm.flush();
    if timing {
        eprintln!(
            "timing load={:.2}ms parse={:.2}ms eval={:.2}ms",
            (t_load - t0).as_secs_f64() * 1e3,
            (t_parse - t_load).as_secs_f64() * 1e3,
            (t_eval - t_parse).as_secs_f64() * 1e3,
        );
    }
    if let Err(err) = res {
        let _ = err;
        // `mix::call` already converted the VM error to a String; try reading `vm.err` directly when available.
        return Err(err);
    }
    Ok(())
}

fn main() {
    let _ = format_js_error;
    if let Err(e) = run() {
        eprintln!("quench-js: {e}");
        std::process::exit(1);
    }
}
