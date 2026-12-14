//! Check the measured binary's loop tier in a separate process. The timed
//! processes inherit neither the trace switch nor the probe's guest state.
use super::*;
use crate::tier_differential::{TIER_EVENTS_MARKER, TRACE_ENV, TRACE_VALUE};

pub(crate) const INTERPRETER_PROOF: &str = "no guest JIT path observed in the hot-loop probe";
const LOOP: &str = "let sum=0; for(let i=0;i<500000;i++) sum+=i; console.log(sum)";

pub(super) fn command(engine: &EngineSpec) -> Vec<String> {
    let mut command = vec![
        format!("{TRACE_ENV}={TRACE_VALUE}"),
        engine.executable.display().to_string(),
    ];
    command.extend(engine.argv.iter().cloned());
    command.extend(["-e".into(), LOOP.into()]);
    command
}

pub(super) fn prove(engine: &mut EngineSpec) {
    let mut env = engine.env.clone();
    env.insert(TRACE_ENV.into(), TRACE_VALUE.into());
    let [_, _, args @ ..] = engine.jit_proof_command.as_slice() else {
        unreachable!("the probe command names its environment and binary")
    };
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let result = capture(&engine.executable, &args, &env);
    let events = idle_trace(&result.stderr);
    if result.status != 0
        || result.timed_out
        || result.stdout.trim() != "124999750000"
        || events.is_none()
    {
        fail(&format!(
            "{} failed the interpreter probe (status {})\n{}\n{}",
            engine.executable.display(),
            result.status,
            result.stdout,
            result.stderr,
        ));
    }
    engine.jit_proof = format!("{INTERPRETER_PROOF}\n{}", events.unwrap());
}

/// A single probe has one VM. Compilation can happen without an entry,
/// so check the compile counters as well as the events of that VM.
fn idle_trace(stderr: &str) -> Option<&str> {
    let mut events = None;
    for line in stderr.lines() {
        if let Some(json) = line.strip_prefix(TIER_EVENTS_MARKER) {
            let row: serde_json::Value = serde_json::from_str(json).ok()?;
            let keys = [
                "published",
                "entered",
                "completed",
                "left",
                "osr_entered",
                "osr_left",
            ];
            if events.is_some() || keys.iter().any(|key| row[*key].as_u64() != Some(0)) {
                return None;
            }
            events = Some(line);
        } else if let Some(stats) = line.strip_prefix("bjit-loops ") {
            for key in ["compiles=", "lane_body_compiles="] {
                let value = stats
                    .split_whitespace()
                    .find_map(|field| field.strip_prefix(key))?;
                if value != "0" {
                    return None;
                }
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_idle_events_even_if_no_loop_body_was_published() {
        let idle = format!(
            r#"{TIER_EVENTS_MARKER}{{"published":0,"entered":0,"completed":0,"left":0,"osr_entered":0,"osr_left":0}}"#
        );
        assert_eq!(idle_trace(&idle), Some(idle.as_str()));
        for invalid in [
            String::new(),
            format!("{TIER_EVENTS_MARKER}{{}}"),
            format!("{idle}\n{idle}"),
            idle.replace("\"osr_left\":0", "\"osr_left\":1"),
            format!("{idle}\nbjit-loops compiles=1 lane_body_compiles=0"),
            format!("{idle}\nbjit-loops compiles=0 lane_body_compiles=1"),
        ] {
            assert!(idle_trace(&invalid).is_none(), "{invalid}");
        }
    }
}
