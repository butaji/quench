//! The `JonesExact` law: each residual a Jones run installs keeps the exit edges its type claims, and its typed
//! exit census agrees with the edges it keeps.

use super::*;

/// The runs a Jones census reads: the default mode and the two JIT caps (the interpreter cap installs no residual).
const JONES_FLAGS: [&str; 3] = ["", "--b-jit", "--u-jit"];

/// The last `QUENCH_BJIT_EXITS` report of each code: a recompile reports the same key, and the code that stays
/// installed is the last one.
fn latest_per_code(trace: &[String]) -> BTreeMap<String, String> {
    trace
        .iter()
        .filter(|line| line.starts_with(INSTALL))
        .map(|line| (code_key(line), line.clone()))
        .collect()
}

/// A code's function, kind and first PC: the key a recompile of the same code reports.
fn code_key(line: &str) -> String {
    line.split_whitespace()
        .skip(1)
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

/// One census line that breaks the typed census: a malformed line, a class the census does not name, a line its type
/// claims exact that keeps an edge, or a typed census that disagrees with the edges the line keeps.
fn census_breach(line: &str) -> Option<String> {
    let (Some(exits), Some(typed)) = (field(line, "exits="), field(line, "typed=")) else {
        return Some(format!("malformed census: {line}"));
    };
    match token(line, "class=") {
        Some("exact") if exits != 0 => {
            Some(format!("claimed exact, keeps {exits} exit edge(s): {line}"))
        }
        Some("exact" | "exiting") if typed == exits => None,
        Some("exact" | "exiting") => Some(format!(
            "typed census {typed} for {exits} exit edge(s): {line}"
        )),
        _ => Some(format!("unknown class: {line}")),
    }
}

/// The breaches of one run: each line's census, and the reported total of edges against the type census's total.
fn census_breaches(flag: &str, codes: &BTreeMap<String, String>) -> Vec<String> {
    let mut breaches: Vec<String> = codes
        .values()
        .filter_map(|line| census_breach(line))
        .collect();
    let observed: u64 = codes
        .values()
        .filter_map(|line| field(line, "exits="))
        .sum();
    let typed: u64 = codes
        .values()
        .filter_map(|line| field(line, "typed="))
        .sum();
    if observed != typed {
        breaches.push(format!(
            "{flag:?}: reported total {observed} exit edges, the type census {typed}"
        ));
    }
    breaches
}

/// `JonesExact` over every installed code of each Jones run: a residual claimed exact keeps no exit edge, and the typed
/// census agrees with the edges kept. A program that installs no code has nothing to census.
pub(super) fn jones_exact(program: &Program) -> Result<Verdict, Violation> {
    let mut breaches = Vec::new();
    let mut installed = false;
    for flag in JONES_FLAGS {
        let codes = latest_per_code(&traced_run(flag, program.source()).trace);
        installed |= !codes.is_empty();
        breaches.extend(census_breaches(flag, &codes));
    }
    if !installed {
        return Ok(Verdict::NotApplicable("no compiled code is installed"));
    }
    judge(Law::JonesExact, program, breaches)
}
