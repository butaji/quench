//! Which functions run a staged step: the lane handlers of a tier file and the rows of the b-jit's
//! stencils files, directly or through functions of their own file.

use super::scan::{ident_at, ident_char, src_root};
use super::*;

/// The staged Wasm operators a stencil row runs as its opcode's step (`staged::wasm`,
/// `wasm_float`, `wasm_memory`, `wasm_call`): the Wasm rows have no `step_*_of` family step.
const STAGED_WASM_STEPS: &[&str] = &[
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
const STAGED_REGEXP_ROWS: &[&str] = &[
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
    "m::look",
    "m::look_succeed",
];

/// Whether a stencil function reaches its opcode's staged step (`Staged`), or is a hand-written
/// row that runs none (`Hand`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Staged,
    Hand,
}

/// Whether each function of `bodies` runs a staged family step (`runs_staged_step`), itself or
/// through one function of the same file that does (a lane handler's shared step wrapper).
pub(super) fn lane_handlers_staged<'a>(bodies: &[(&'a str, &'a str)]) -> Vec<(&'a str, bool)> {
    let direct = bodies
        .iter()
        .map(|(_, body)| runs_staged_step(body))
        .collect::<Vec<_>>();
    bodies
        .iter()
        .map(|(name, body)| {
            (
                *name,
                runs_staged_step(body)
                    || bodies.iter().zip(&direct).any(|((callee, other), staged)| {
                        *staged && other != body && calls_function(body, callee)
                    }),
            )
        })
        .collect()
}

/// The functions of `code` that run a staged step themselves (`runs_staged_step`): the step wrappers
/// a lane handler of the same module family may call.
pub(super) fn staged_wrappers(code: &str) -> Vec<String> {
    named_function_bodies(code)
        .into_iter()
        .filter(|(name, body)| !name.is_empty() && runs_staged_step(body))
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// The calls by which a lane handler continues the threaded dispatch: its successor (`next!`), a
/// resumed activation (`resume!`) or another handler of the same record (`sibling!`).
const LANE_DISPATCH: &[&str] = &["next!(", "resume!(", "sibling!("];

/// The functions of `code` that continue the threaded dispatch (`LANE_DISPATCH`) without running a
/// staged step (`lane_handlers_staged`), itself or through a step wrapper of `family`: the module
/// files `code`'s file was split from or into (`staged_wrappers` of each), so a split never moves a
/// handler from its wrapper.
pub(super) fn unstaged_lane_handlers<'a>(code: &'a str, family: &[String]) -> Vec<&'a str> {
    let bodies = named_function_bodies(code);
    lane_handlers_staged(&bodies)
        .into_iter()
        .zip(&bodies)
        .filter(|((name, staged), (_, body))| {
            !name.is_empty()
                && !staged
                && !family.iter().any(|wrapper| calls_function(body, wrapper))
                && LANE_DISPATCH.iter().any(|call| body.contains(call))
        })
        .map(|((name, _), _)| name)
        .collect()
}

#[test]
fn a_lane_handler_is_known_by_its_dispatch_not_its_name() {
    let code = "fn wrap() { step_in_place_call_of(a, b) }\n\
        fn renamed_in_lane() { r.set(a, b); next!(cx, r, ip, view) }\n\
        fn staged_route() { if wrap().is_none() { sibling!(general, r, ip, view) } next!(cx, r, ip, view) }\n\
        fn general() { vm.step(code, frame, instruction, &mut next, false); next!(cx, r, ip, view) }\n\
        fn helper_in_lane() { r.set(a, b) }\n\
        fn row_route() { sibling!(generated_row!(LOAD_CONST_ROW, ACC_NONE, FLAG_UNREAD), r, ip, view) }\n";
    assert_eq!(unstaged_lane_handlers(code, &[]), ["renamed_in_lane"]);
}

#[test]
fn lane_handlers_run_their_step_directly_or_through_one_own_wrapper() {
    let code = "fn wrap() { step_in_place_call_of(a, b) }\n\
        fn lane_wrapped() { if wrap().is_none() { miss() } }\n\
        fn lane_hand() { r.set(a, b) }\n";
    let bodies = named_function_bodies(code);
    let staged = lane_handlers_staged(&bodies)
        .into_iter()
        .map(|(_, staged)| staged)
        .collect::<Vec<_>>();
    assert_eq!(staged, [true, true, false]);
}

/// The interpreter's whole-row steps on `Concrete`: the general step (`Vm::step`, which the lane
/// runs through its one wrapper `dispatch_fast::general_step`), a generated row's family step
/// (`row_step!`, which selects `staged::step_flow`, `step_local`, ...) and a jump to an opcode's
/// generated row (`generated_row!`), that row's projection.
const ROW_STEPS: &[&str] = &["vm.step(", "general_step(", "row_step!(", "generated_row!("];

/// Whether `body` calls a staged family step (`step_of`, `step_<family>_of`, with or without a
/// turbofish), one of `ROW_STEPS`, `STAGED_WASM_STEPS` or `STAGED_REGEXP_ROWS`, at an identifier boundary.
fn runs_staged_step(body: &str) -> bool {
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
        || ROW_STEPS.iter().any(|step| body.contains(step))
        || STAGED_WASM_STEPS
            .iter()
            .chain(STAGED_REGEXP_ROWS)
            .any(|name| body.match_indices(name).any(|(at, _)| called(at, name)))
}

/// The bodies (from the opening brace to its match) of the functions `code` defines.
fn function_bodies(code: &str) -> Vec<&str> {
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
pub(super) fn stencil_functions_staged(code: &str, elsewhere: &BTreeSet<String>) -> Vec<Reach> {
    let functions = named_function_bodies(code);
    let direct = direct_staged_functions(&functions, elsewhere);
    let callees = function_callees(&functions);
    settle_staged(direct, &callees)
}

/// Whether each function runs a staged step on its own: it names `staged::`, runs a family step, or
/// calls a function of `elsewhere` that its own file does not define.
fn direct_staged_functions(functions: &[(&str, &str)], elsewhere: &BTreeSet<String>) -> Vec<Reach> {
    let own = |name: &str| functions.iter().any(|(function, _)| *function == name);
    functions
        .iter()
        .map(|(_, body)| {
            let direct = body.contains("staged::")
                || runs_staged_step(body)
                || elsewhere
                    .iter()
                    .any(|name| !own(name) && calls_function(body, name));
            if direct { Reach::Staged } else { Reach::Hand }
        })
        .collect()
}

/// For each function, the indices of the other functions of the file that it calls.
fn function_callees(functions: &[(&str, &str)]) -> Vec<Vec<usize>> {
    functions
        .iter()
        .map(|(_, body)| {
            (0..functions.len())
                .filter(|&callee| {
                    functions[callee].1 != *body && calls_function(body, functions[callee].0)
                })
                .collect()
        })
        .collect()
}

/// Grows `direct` until nothing grows: a function is staged once every function it calls is. A
/// function that calls nothing keeps its direct verdict.
fn settle_staged(direct: Vec<Reach>, callees: &[Vec<usize>]) -> Vec<Reach> {
    let mut staged = direct;
    while grow_staged_once(&mut staged, callees) {}
    staged
}

/// One pass of `settle_staged`: marks each hand-written function whose callees are all staged, and
/// reports whether it marked any.
fn grow_staged_once(staged: &mut [Reach], callees: &[Vec<usize>]) -> bool {
    let mut grew = false;
    for index in 0..staged.len() {
        if staged[index] == Reach::Staged || callees[index].is_empty() {
            continue;
        }
        if callees[index]
            .iter()
            .all(|&callee| staged[callee] == Reach::Staged)
        {
            staged[index] = Reach::Staged;
            grew = true;
        }
    }
    grew
}

/// The functions of the b-jit's stencils files that run a staged step within their own file
/// (`stencil_functions_staged` with nothing outside it), read once.
pub(super) fn staged_stencil_functions() -> &'static BTreeSet<String> {
    static STAGED: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    STAGED.get_or_init(|| {
        let none = BTreeSet::new();
        let directory = src_root().join("../../quench-bjit/stencils");
        let mut staged = BTreeSet::new();
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(code) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let functions = named_function_bodies(&code);
            for ((name, _), reach) in functions.iter().zip(stencil_functions_staged(&code, &none)) {
                if reach == Reach::Staged {
                    staged.insert((*name).to_owned());
                }
            }
        }
        staged
    })
}

#[test]
fn stencil_rows_reach_their_step_through_own_helpers_only_when_every_route_is_staged() {
    let code = "fn helper() { step_of::<1, _, _>(a, b, c) }\n\
        fn row() { helper() }\n\
        fn hand() { word_at(1) }\n\
        fn mixed() { match k { 0 => row(), _ => hand() } }\n\
        fn routed() { match k { 0 => row(), _ => helper() } }\n";
    assert_eq!(
        stencil_functions_staged(code, &Default::default()),
        [
            Reach::Staged,
            Reach::Staged,
            Reach::Hand,
            Reach::Hand,
            Reach::Staged
        ]
    );
    // A macro's template rows (`fn $name`) are no callees of each other: each runs what it calls.
    let templates = "fn helper() { step_of::<1, _, _>(a, b, c) }\n\
        macro_rules! a { () => { fn $name() { helper() } } }\n\
        macro_rules! b { () => { fn $name() { word_at(1) } } }\n";
    assert_eq!(
        stencil_functions_staged(templates, &Default::default()),
        [Reach::Staged, Reach::Staged, Reach::Hand]
    );
}

/// Whether `body` calls the function `name` (`name(`, or `name::<..>(`), at an identifier boundary
/// and not as a method. A macro's template function (`fn $name`) has no name to call it by.
fn calls_function(body: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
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
