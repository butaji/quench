use super::*;

/// The staged Wasm operators a stencil row runs as its opcode's step (`staged::wasm`,
/// `wasm_float`, `wasm_memory`, `wasm_call`): the Wasm rows have no `step_*_of` family step.
pub(super) const STAGED_WASM_STEPS: &[&str] = &[
    "integer_binary",
    "float_binary",
    "unary_operator",
    "load",
    "store",
    "call_entry",
];

/// The regexp `Machine`'s instruction rows (`quench_regexp::backtrack::machine`, mounted in the
/// stencils as `m`) a regexp stencil row runs as its instruction's step: the regexp rows have no
/// `step_*_of` family step. Named with the module path, so a function of the same name elsewhere
/// is not one.
pub(super) const STAGED_REGEXP_ROWS: &[&str] = &[
    "m::unit",
    "m::unit_back",
    "m::unit_repeat",
    "m::unit_repeat_back",
    "m::assertion",
    "m::split",
    "m::guarded_split",
    "m::dispatch",
    "m::capture_open",
    "m::capture_close",
    "m::capture_close_back",
    "m::reset_captures",
    "m::loop_init",
    "m::loop_head",
    "m::loop_iterate",
    "m::empty_check",
    "m::loop_tail",
    "m::backreference",
    "m::class_widths",
    "m::resume",
];

/// Whether `body` calls a staged family step (`step_of`, `step_<family>_of`, with or without a
/// turbofish) or one of `STAGED_WASM_STEPS` or `STAGED_REGEXP_ROWS`, at an identifier boundary.
pub(super) fn runs_staged_step(body: &str) -> bool {
    let called = |at: usize, name: &str| {
        let rest = &body[at + name.len()..];
        !body[..at].ends_with(ident_char)
            && !body[..at].ends_with('.')
            && (rest.starts_with('(') || rest.starts_with("::<"))
    };
    let family = body.match_indices("step_").any(|(at, _)| {
        let name = ident_at(body, at);
        name.ends_with("_of") || name == "step_of"
    } && called(at, ident_at(body, at)));
    family
        || STAGED_WASM_STEPS
            .iter()
            .chain(STAGED_REGEXP_ROWS)
            .any(|name| body.match_indices(name).any(|(at, _)| called(at, name)))
}

/// The bodies (from the opening brace to its match) of the functions `code` defines.
pub(super) fn function_bodies(code: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    for (at, _) in code.match_indices("fn ") {
        if code[..at].ends_with(ident_char) {
            continue;
        }
        // The signature ends at the first `{` or `;` (a trait item with no body).
        let Some(open) = code[at..].find(['{', ';']).map(|n| at + n) else {
            continue;
        };
        if code.as_bytes()[open] == b';' {
            continue;
        }
        let mut depth = 0usize;
        for (offset, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        bodies.push(&code[open..open + offset + 1]);
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    bodies
}

/// Each function of `code` with a body, by name: the bodies of `function_bodies` with the name that
/// opens each.
pub(super) fn named_function_bodies(code: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    for (at, _) in code.match_indices("fn ") {
        if code[..at].ends_with(ident_char) {
            continue;
        }
        let Some(open) = code[at..].find(['{', ';']).map(|n| at + n) else {
            continue;
        };
        if code.as_bytes()[open] == b';' {
            continue;
        }
        let name = ident_at(code, at + 3);
        if let Some(body) = function_bodies(&code[at..]).into_iter().next() {
            found.push((name, body));
        }
    }
    found
}

/// Whether each function of a stencil rows file (`named_function_bodies`) runs its staged step: it
/// calls `step_of` / `step_*_of` (or names `staged::`) itself, or reaches one through functions of its
/// own file. A function that calls one such function runs that step; a dispatcher (one that calls
/// more than one function of the file) runs staged steps only where every function it calls does, so
/// one staged route does not clear a router that also reaches a hand-written row.
/// A call of a function another stencils file defines and stages (`staged_stencil_functions`) is that
/// staged step too: a row that runs its step through a shared wrapper of another file is no shortcut.
pub(super) fn stencil_functions_staged(
    code: &str,
    elsewhere: &std::collections::BTreeSet<String>,
) -> Vec<bool> {
    let functions = named_function_bodies(code);
    let own = |name: &str| functions.iter().any(|(function, _)| *function == name);
    let direct: Vec<bool> = functions
        .iter()
        .map(|(_, body)| {
            body.contains("staged::")
                || runs_staged_step(body)
                || elsewhere
                    .iter()
                    .any(|name| !own(name) && calls_function(body, name))
        })
        .collect();
    let callees: Vec<Vec<usize>> = functions
        .iter()
        .map(|(_, body)| {
            (0..functions.len())
                .filter(|&callee| {
                    functions[callee].1 != *body && calls_function(body, functions[callee].0)
                })
                .collect()
        })
        .collect();
    settle_staged(direct, &callees)
}

/// Marks each function whose callees are all staged, repeatedly, from the directly staged ones.
pub(super) fn settle_staged(direct: Vec<bool>, callees: &[Vec<usize>]) -> Vec<bool> {
    let mut staged = direct;
    loop {
        let mut grew = false;
        for index in 0..callees.len() {
            if staged[index] || callees[index].is_empty() {
                continue;
            }
            if callees[index].iter().all(|&callee| staged[callee]) {
                staged[index] = true;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    staged
}

/// The functions of the b-jit's stencils files that run a staged step within their own file
/// (`stencil_functions_staged` with nothing outside it), read once.
pub(super) fn staged_stencil_functions() -> &'static std::collections::BTreeSet<String> {
    static STAGED: std::sync::OnceLock<std::collections::BTreeSet<String>> =
        std::sync::OnceLock::new();
    STAGED.get_or_init(|| {
        let none = std::collections::BTreeSet::new();
        let directory = src_root().join("../../quench-bjit/stencils");
        let mut staged = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(code) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let functions = named_function_bodies(&code);
            for ((name, _), runs) in functions.iter().zip(stencil_functions_staged(&code, &none)) {
                if runs {
                    staged.insert((*name).to_owned());
                }
            }
        }
        staged
    })
}

/// Whether `body` calls the function `name` (`name(`, or `name::<..>(`), at an identifier boundary
/// and not as a method.
pub(super) fn calls_function(body: &str, name: &str) -> bool {
    body.match_indices(name).any(|(at, _)| {
        if body[..at].ends_with(|c: char| ident_char(c) || c == '.') {
            return false;
        }
        let rest = body[at + name.len()..].trim_start();
        let rest = match rest.strip_prefix("::<") {
            Some(generic) => generic.find('>').map_or("", |end| &generic[end + 1..]),
            None => rest,
        };
        rest.trim_start().starts_with('(')
    })
}
