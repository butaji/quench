//! The coverage tests: which opcodes the staged layer decodes, and that tiers derive from it.

mod layout;
mod lane_handlers;
mod stencil_rows;
mod opcode_names;
mod selector_aliases;
/// Hand-written decodes of the object and narrow layouts outside `staged`, per native-tier
/// file: each is a second home of a rule `staged` owns (AGENTS.md, manifesto 4). The counts
/// only go down; a new decode belongs in `staged` as an operation every tier runs.
const LAYOUT_DECODES: &[(&str, &str, usize)] = &[
    ("compiled.rs", include_str!("../../../quench-runtime-engine/src/compiled.rs"), 0),
    ("compiled/lane_region.rs", include_str!("../../../quench-runtime-engine/src/compiled/lane_region.rs"), 0),
    ("compiled/osr_loop.rs", include_str!("../../../quench-runtime-engine/src/compiled/osr_loop.rs"), 0),
    ("compiled/object_slots.rs", include_str!("../../../quench-runtime-engine/src/compiled/object_slots.rs"), 0),
    ("js_compiled.rs", include_str!("../../../quench-runtime-engine/src/js_compiled.rs"), 0),
    ("dispatch_fast.rs", include_str!("../../../quench-runtime-engine/src/dispatch_fast.rs"), 0),
];

/// The layout facts whose use is a decode: the bits a reader tests to learn a storage form or
/// a narrow value's meaning.
const LAYOUT_TOKENS: &[&str] = &[
    "extras_tag_mask",
    "inline_storage_mask",
    "storage_start_mask",
    "NarrowLayout::INTEGER_FLAG",
    "NarrowLayout::CODE_SHIFT",
    "proto_mask",
    "proto_record_base",
];

// ---------------------------------------------------------------------------------------------
// One semantics, every tier derived (Futamura): the derivation debt.
//
// An opcode's meaning lives in exactly one place, its staged row (`staged::step` over `Stage`).
// The interpreter's handlers are that row on `Concrete`, the b-jit stencils the row on
// `StencilStage`, u-jit and AOT the row on `Emit`. Any other code that singles out an opcode or
// an opcode family decides its meaning by hand, a second definition that can drift.
//
// The debt counts every spelling such a decision can take, so renaming does not pay it off:
// `Op::X`, the opcode-index constants (`index::X` and any `use bytecode::index as ...` alias),
// the catalog's opcode predicates (`.is_get_field()` ...), and the family tags `Class::X` and
// `JsDenotation::X`; plus every hand-written lane handler (`fn lane_*` outside a macro), and every
// opcode with no staged row. Only `staged/`, the catalog (`bytecode/`) and the compiler that
// emits opcodes (`compile/`, apart from the peephole rewriter) may name an opcode. `staged/derivation_debt.txt` lists the debt per
// file and token; it may only shrink. `QUENCH_DEBT_WRITE=1` rewrites it after a shrink.
// ---------------------------------------------------------------------------------------------

/// The trees whose code may execute, lower, profile or link opcodes, relative to `src`: this crate's
/// whole source, the engine crate that holds the lane and compiled tiers, and the b-jit crate. The
/// scan covers each tree whole, so a tier in any file of them is debt; a directory list would miss
/// a tier that a crate split moved out of it.
const DEBT_ROOTS: &[&str] = &["", "../../quench-runtime-engine/src", "../../quench-bjit/src", "../../quench-bjit/stencils", "../../quench/src/aot"];

/// Directories of this crate's source the scan leaves out: `staged/` holds the rows, `bytecode/` is
/// the catalog that defines the vocabulary, and `compile/` emits opcodes.
const DEBT_EXEMPT_DIRECTORIES: &[&str] = &["staged", "bytecode", "compile"];

/// Files of this crate's source the scan leaves out: the module roots of `staged` and `bytecode`.
const DEBT_EXEMPT_FILES: &[&str] = &["staged.rs", "bytecode.rs"];

/// Files inside the exempt directories that single out opcodes: the peephole rewriters and the
/// validator. They are scanned on their own.
const DEBT_FILES: &[&str] = &["compile/rewrite.rs", "compile/deferred_rewrite.rs", "bytecode/validate.rs"];

/// Whether `file` (relative to `src`, or `../` for another crate) is left out of the walk.
fn debt_exempt(file: &str) -> bool {
    !file.starts_with("../") && (DEBT_EXEMPT_FILES.contains(&file)
        || DEBT_EXEMPT_DIRECTORIES.iter().any(|directory| file.starts_with(&format!("{directory}/"))))
}

/// Files of `staged/` that name opcodes in code but decode none: no `match` over a record's opcode
/// (`.op()`) and no opcode or class arm (`Op::X =>`, `Class::X |`). A row decodes its records where it names their opcodes;
/// a table-only file that names opcodes without decoding them is a tier's opcode knowledge moved
/// into `staged/`, and counts as debt like any tier file. `wasm_emit/` is the Wasm compiler, which
/// emits opcodes as `compile/` does.
fn undecoding_staged_files(root: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.join("staged")];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() { pending.push(path); continue; }
            let file = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if !is_undecoding_scanned(&file) { continue; }
            let source = std::fs::read_to_string(&path).unwrap();
            let code = source.split("#[cfg(test)]\nmod ").next().unwrap();
            // Code only: an opcode named in a comment is no knowledge of it.
            let code = without_line_comments(code);
            if names_opcodes(&code) && !decodes_opcodes(&code) { found.push(file); }
        }
    }
    found
}

/// Whether `file` (relative to `src`) is a source file the decode check reads: a non-test `.rs`
/// file outside the Wasm compiler.
fn is_undecoding_scanned(file: &str) -> bool {
    file.ends_with(".rs") && !is_test_file(file) && !file.starts_with("staged/wasm_emit/")
}

/// Whether `code` names opcodes or opcode families (`Op::`, `Class::`).
fn names_opcodes(code: &str) -> bool { code.contains("Op::") || code.contains("Class::") }

/// Whether `code` decodes records or an opcode or class arm (`Op::X =>`, `Class::X |`).
fn decodes_opcodes(code: &str) -> bool {
    code.contains(".op()") || code.contains("Op::$") || opcode_arm(code, "Op::") || opcode_arm(code, "Class::")
}

/// Whether `code` has an arm `prefix X =>` or `prefix X |`.
fn opcode_arm(code: &str, prefix: &str) -> bool {
    code.match_indices(prefix).any(|(at, _)| {
        let rest = &code[at + prefix.len()..];
        let name_end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
        let after = rest[name_end..].trim_start();
        after.starts_with("=>") || after.starts_with('|')
    })
}

/// `code` without its line comments.
fn without_line_comments(code: &str) -> String {
    code.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// Opcode lists in the staged layer outside its decode arms: `op == Op::X`, `op != Op::X` and
/// `matches!(op, Op::A | Op::B ..)`. A decode arm (`Op::X => ..`) gives an opcode its meaning once;
/// a list beside it is a second home of the same knowledge, so each opcode such a list names
/// counts (`list:X`), as a tier's would.
fn count_staged_opcode_lists(root: &std::path::Path, words: &Vocabulary, debt: &mut std::collections::BTreeMap<(String, String), usize>) {
    for file in staged_source_files(root) {
        if !file.ends_with(".rs") || is_test_file(&file) { continue; }
        let source = std::fs::read_to_string(root.join(&file)).unwrap();
        let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap();
        let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
        let code = without_line_comments(code);
        for name in list_opcodes(&code) {
            if words.opcodes.contains(name.as_str()) { *debt.entry((file.clone(), format!("list:{name}"))).or_insert(0) += 1; }
        }
    }
}

/// Every file of `staged/`, and `staged.rs`, relative to `src`.
fn staged_source_files(root: &std::path::Path) -> Vec<String> {
    let mut files = vec!["staged.rs".to_owned()];
    let mut pending = vec![root.join("staged")];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() { pending.push(path); continue; }
            files.push(path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
    files
}

/// The opcodes the lists of `code` name: `== Op::X`, `!= Op::X`, and the alternatives of each `matches!`.
fn list_opcodes(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for operator in ["==", "!="] {
        for (at, _) in code.match_indices(operator) {
            names.extend(opcode_after(&code[at + 2..]));
        }
    }
    for (at, _) in code.match_indices("matches!(") {
        names.extend(matches_opcodes(code, at));
    }
    names
}

/// The opcode a path names at the start of `rest` (`Op::X`, behind an optional `bytecode::`).
fn opcode_after(rest: &str) -> Option<String> {
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("crate::bytecode::").or_else(|| rest.strip_prefix("bytecode::")).unwrap_or(rest);
    rest.strip_prefix("Op::").map(|rest| rest.chars().take_while(|c| ident_char(*c)).collect())
}

/// The opcodes named by the patterns of the `matches!(` at `at` in `code`; none for a single-opcode alias.
fn matches_opcodes(code: &str, at: usize) -> Vec<String> {
    let body = &code[at + 9..];
    let mut depth = 1usize;
    let end = body.char_indices().find_map(|(i, c)| { match c { '(' => depth += 1, ')' => { depth -= 1; if depth == 0 { return Some(i); } } _ => {} } None }).unwrap_or(body.len());
    let Some((_, patterns)) = body[..end].split_once(',') else { return Vec::new() };
    let patterns = patterns.split(" if ").next().unwrap();
    let alternatives: Vec<&str> = patterns.split('|').collect();
    // A single-opcode alias the selector test pins (`ALIAS_SELECTORS`) is a checked name of its row.
    if alternatives.len() == 1 && (ALIAS_SELECTORS.contains(&enclosing_function(code, at)) || CRATE_ALIAS_SELECTORS.contains(&enclosing_function(code, at))) { return Vec::new(); }
    alternatives.into_iter().filter_map(|alternative| opcode_after(alternative)).collect()
}

/// The name of the last function `code` opens before `at`: the function a position of a source falls in.
fn enclosing_function(code: &str, at: usize) -> &str {
    code[..at].rmatch_indices("fn ").find(|(start, _)| !code[..*start].ends_with(ident_char)).map_or("", |(start, _)| ident_at(code, start + 3))
}

/// Whether `file` (relative to `src`) holds only tests: a `tests` or `*_tests` module file or directory.
fn is_test_file(file: &str) -> bool {
    file.split('/').map(|part| part.strip_suffix(".rs").unwrap_or(part)).any(|part| part == "tests" || part.ends_with("_tests"))
}

fn src_root() -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src") }

/// The `is_*(self)` methods of every `impl Op` block in `source`: opcode predicates.
fn op_predicate_methods(source: &str, into: &mut std::collections::BTreeSet<String>) {
    for block in source.split("\nimpl Op {").skip(1) {
        let body = block.split("\n}\n").next().unwrap_or(block);
        for (at, _) in body.match_indices("fn is_") {
            let name: String = body[at + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if body[at + 3 + name.len()..].starts_with("(self)") { into.insert(name); }
        }
    }
    // The catalog's generated predicates: `is_x => X,` lines of `op_predicates!`.
    if let Some(list) = source.split("op_predicates! {").nth(1) {
        for line in list.split("\n}").next().unwrap().lines() {
            let line = line.trim();
            if let Some((name, _)) = line.split_once(" =>") {
                if name.starts_with("is_") { into.insert(name.to_owned()); }
            }
        }
    }
}

/// The variants of `enum name` declared in `source`.
fn enum_variants(source: &str, name: &str) -> Vec<String> {
    let body = source.split(&format!("enum {name} {{")).nth(1).unwrap().split("\n}").next().unwrap();
    body.lines().map(str::trim).filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
        .map(|line| line.chars().take_while(char::is_ascii_alphanumeric).collect()).collect()
}

/// The vocabulary that names an opcode or an opcode family.
struct Vocabulary {
    opcodes: std::collections::BTreeSet<&'static str>,
    predicates: std::collections::BTreeSet<String>,
    classes: std::collections::BTreeSet<String>,
    denotations: std::collections::BTreeSet<String>,
    /// The staged rows' variants (`staged::Operation`) and meanings (`staged::meaning::Meaning`): a
    /// tier that matches one and writes its own code for it is a hand-written arm of that row.
    operations: std::collections::BTreeSet<String>,
    meanings: std::collections::BTreeSet<String>,
}

fn vocabulary() -> Vocabulary {
    let root = src_root();
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let mut predicates = std::collections::BTreeSet::new();
    for file in ["bytecode.rs", "bytecode/op_classes.rs", "bytecode/field_store.rs", "bytecode/op_catalog.rs"] {
        op_predicate_methods(&read(file), &mut predicates);
    }
    Vocabulary {
        opcodes: quench_runtime::bytecode::Op::NAMES.iter().copied().collect(),
        predicates,
        classes: enum_variants(&read("bytecode/op_catalog.rs"), "Class").into_iter().filter(|v| v != "Other").collect(),
        denotations: enum_variants(&read("bytecode/denotation.rs"), "JsDenotation").into_iter().collect(),
        operations: enum_variants(&read("staged/operation.rs"), "Operation<W, P>").into_iter().collect(),
        meanings: enum_variants(&read("staged/meaning.rs"), "Meaning").into_iter().collect(),
    }
}

fn ident_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }

/// The identifier that follows `at` in `code`.
fn ident_at(code: &str, at: usize) -> &str {
    let end = code[at..].find(|c: char| !ident_char(c)).map_or(code.len(), |n| at + n);
    &code[at..end]
}

/// Adds each opcode decision in `code` to `debt` under `file`.
fn count_decisions(code: &str, file: &str, words: &Vocabulary, debt: &mut std::collections::BTreeMap<(String, String), usize>) {
    let mut add = |token: String| *debt.entry((file.to_owned(), token)).or_insert(0) += 1;
    op_identity_decisions(code, words, &mut add);
    predicate_and_family_decisions(code, words, &mut add);
    lane_handler_decisions(code, &mut add);
    // Hand-written b-jit stencil rows: a function of a `stencils/*_rows.rs` file whose body runs
    // no staged step of its opcode: it neither names `staged::` nor calls a family step
    // (`step_of`, `step_local_of`, ...), one of the staged Wasm operators of `STAGED_WASM_STEPS` or
    // one of the regexp `Machine`'s rows of `STAGED_REGEXP_ROWS`.
    // A call of a staged accessor or helper alone (`object_record_at`, `string_length::..`) is a
    // hand-written row built from staged parts, and still counts. The stencils name rows by code
    // numbers, not opcodes, so the terms above cannot see them.
    // A row may run its step through a function of its own file (a numeric row's `number`, an add
    // row's `add_row`): see `stencil_functions_staged`.
    if file.contains("quench-bjit/stencils/") && file.ends_with("_rows.rs") {
        let staged = stencil_functions_staged(code, staged_stencil_functions());
        for runs in staged { if !runs { add("fn:stencil_hand".to_owned()); } }
    }
}

/// Adds the opcode identities `code` names: `Op::X`, `index::X` and the file's own aliases of the index module.
fn op_identity_decisions(code: &str, words: &Vocabulary, add: &mut dyn FnMut(String)) {
    let mut paths = vec!["Op::".to_owned(), "index::".to_owned()];
    for (at, _) in code.match_indices("index as ") {
        paths.push(format!("{}::", ident_at(code, at + 9)));
    }
    for path in &paths {
        for (at, _) in code.match_indices(path.as_str()) {
            if code[..at].ends_with(ident_char) { continue; }
            let name = ident_at(code, at + path.len());
            if words.opcodes.contains(name) { add(format!("op:{name}")); }
        }
    }
}

/// Adds the opcode predicates (`.is_get_field()`) and family tags `code` names.
fn predicate_and_family_decisions(code: &str, words: &Vocabulary, add: &mut dyn FnMut(String)) {
    for (at, _) in code.match_indices(".is_") {
        let name = ident_at(code, at + 1);
        if words.predicates.contains(name) && code[at + 1 + name.len()..].starts_with('(') { add(format!("is:{name}")); }
    }
    for (tag, variants) in [("Class::", &words.classes), ("JsDenotation::", &words.denotations), ("Operation::", &words.operations), ("Meaning::", &words.meanings)] {
        for (at, _) in code.match_indices(tag) {
            if code[..at].ends_with(ident_char) { continue; }
            let name = ident_at(code, at + tag.len());
            if variants.contains(name) { add(format!("{}{name}", &tag[..tag.len() - 1])); }
        }
    }
}

/// Adds the hand-written lane handlers of `code`: a `fn lane_` a macro did not generate.
fn lane_handler_decisions(code: &str, add: &mut dyn FnMut(String)) {
    // A `#[test]` function is no handler: it checks the lane, whatever its name. A handler that
    // runs its staged step (`step_*_of`), itself or through a function of its own file that calls
    // it, is that step's projection, as a stencil row is (rule (a)).
    let bodies = named_function_bodies(code);
    let lane_staged = lane_handlers_staged(&bodies);
    for (at, _) in code.match_indices("fn lane_") {
        let test = code[..at].trim_end().rsplit('\n').next().is_some_and(|line| line.trim() == "#[test]");
        let name = ident_at(code, at + 3);
        let staged = lane_staged.iter().any(|(function, staged)| *function == name && *staged);
        if !code[..at].ends_with(ident_char) && !test && !staged { add("fn:lane_*".to_owned()); }
    }
}

/// Whether each function of `bodies` runs a staged family step (`runs_staged_step`), itself or
/// through one function of the same file that does (a lane handler's shared step wrapper).
fn lane_handlers_staged<'a>(bodies: &[(&'a str, &'a str)]) -> Vec<(&'a str, bool)> {
    let direct: Vec<bool> = bodies.iter().map(|(_, body)| runs_staged_step(body)).collect();
    bodies.iter().map(|(name, body)| (*name, runs_staged_step(body)
        || bodies.iter().zip(&direct).any(|((callee, other), staged)| *staged && other != body && calls_function(body, callee)))).collect()
}

/// The staged Wasm operators a stencil row runs as its opcode's step (`staged::wasm`,
/// `wasm_float`, `wasm_memory`, `wasm_call`): the Wasm rows have no `step_*_of` family step.
const STAGED_WASM_STEPS: &[&str] = &["integer_binary", "float_binary", "unary_operator", "load", "store", "call_entry"];

/// The regexp `Machine`'s instruction rows (`quench_regexp::backtrack::machine`, mounted in the
/// stencils as `m`) a regexp stencil row runs as its instruction's step: the regexp rows have no
/// `step_*_of` family step. Named with the module path, so a function of the same name elsewhere
/// is not one.
const STAGED_REGEXP_ROWS: &[&str] = &[
    "m::unit", "m::unit_back", "m::unit_repeat", "m::unit_repeat_back", "m::assertion", "m::split",
    "m::guarded_split", "m::dispatch", "m::capture_open", "m::capture_close", "m::capture_close_back",
    "m::reset_captures", "m::loop_init", "m::loop_head", "m::loop_iterate", "m::empty_check",
    "m::loop_tail", "m::backreference", "m::class_widths", "m::resume",
];

/// Whether `body` calls a staged family step (`step_of`, `step_<family>_of`, with or without a
/// turbofish) or one of `STAGED_WASM_STEPS` or `STAGED_REGEXP_ROWS`, at an identifier boundary.
fn runs_staged_step(body: &str) -> bool {
    let called = |at: usize, name: &str| {
        let rest = &body[at + name.len()..];
        !body[..at].ends_with(ident_char) && !body[..at].ends_with('.') && (rest.starts_with('(') || rest.starts_with("::<"))
    };
    let family = body.match_indices("step_").any(|(at, _)| {
        let name = ident_at(body, at);
        name.ends_with("_of") || name == "step_of"
    } && called(at, ident_at(body, at)));
    family || STAGED_WASM_STEPS.iter().chain(STAGED_REGEXP_ROWS).any(|name| body.match_indices(name).any(|(at, _)| called(at, name)))
}

/// The bodies (from the opening brace to its match) of the functions `code` defines.
fn function_bodies(code: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    for (at, _) in code.match_indices("fn ") {
        if code[..at].ends_with(ident_char) { continue; }
        // The signature ends at the first `{` or `;` (a trait item with no body).
        let Some(open) = code[at..].find(['{', ';']).map(|n| at + n) else { continue };
        if code.as_bytes()[open] == b';' { continue; }
        let mut depth = 0usize;
        for (offset, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 { bodies.push(&code[open..open + offset + 1]); break; }
                }
                _ => {}
            }
        }
    }
    bodies
}

/// Each function of `code` with a body, by name: the bodies of `function_bodies` with the name that
/// opens each.
fn named_function_bodies(code: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    for (at, _) in code.match_indices("fn ") {
        if code[..at].ends_with(ident_char) { continue; }
        let Some(open) = code[at..].find(['{', ';']).map(|n| at + n) else { continue };
        if code.as_bytes()[open] == b';' { continue; }
        let name = ident_at(code, at + 3);
        if let Some(body) = function_bodies(&code[at..]).into_iter().next() { found.push((name, body)); }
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
fn stencil_functions_staged(code: &str, elsewhere: &std::collections::BTreeSet<String>) -> Vec<bool> {
    let functions = named_function_bodies(code);
    let own = |name: &str| functions.iter().any(|(function, _)| *function == name);
    let direct: Vec<bool> = functions.iter().map(|(_, body)| body.contains("staged::") || runs_staged_step(body)
        || elsewhere.iter().any(|name| !own(name) && calls_function(body, name))).collect();
    let callees: Vec<Vec<usize>> = functions.iter().map(|(_, body)| (0..functions.len())
        .filter(|&callee| functions[callee].1 != *body && calls_function(body, functions[callee].0)).collect()).collect();
    settle_staged(direct, &callees)
}

/// Marks each function whose callees are all staged, repeatedly, from the directly staged ones.
fn settle_staged(direct: Vec<bool>, callees: &[Vec<usize>]) -> Vec<bool> {
    let mut staged = direct;
    loop {
        let mut grew = false;
        for index in 0..callees.len() {
            if staged[index] || callees[index].is_empty() { continue; }
            if callees[index].iter().all(|&callee| staged[callee]) { staged[index] = true; grew = true; }
        }
        if !grew { break; }
    }
    staged
}

/// The functions of the b-jit's stencils files that run a staged step within their own file
/// (`stencil_functions_staged` with nothing outside it), read once.
fn staged_stencil_functions() -> &'static std::collections::BTreeSet<String> {
    static STAGED: std::sync::OnceLock<std::collections::BTreeSet<String>> = std::sync::OnceLock::new();
    STAGED.get_or_init(|| {
        let none = std::collections::BTreeSet::new();
        let directory = src_root().join("../../quench-bjit/stencils");
        let mut staged = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(code) = std::fs::read_to_string(entry.path()) else { continue };
            let functions = named_function_bodies(&code);
            for ((name, _), runs) in functions.iter().zip(stencil_functions_staged(&code, &none)) {
                if runs { staged.insert((*name).to_owned()); }
            }
        }
        staged
    })
}

/// Whether `body` calls the function `name` (`name(`, or `name::<..>(`), at an identifier boundary
/// and not as a method.
fn calls_function(body: &str, name: &str) -> bool {
    body.match_indices(name).any(|(at, _)| {
        if body[..at].ends_with(|c: char| ident_char(c) || c == '.') { return false; }
        let rest = body[at + name.len()..].trim_start();
        let rest = match rest.strip_prefix("::<") { Some(generic) => generic.find('>').map_or("", |end| &generic[end + 1..]), None => rest };
        rest.trim_start().starts_with('(')
    })
}

/// The derivation debt of the tree, per (file, token).
fn derivation_debt() -> std::collections::BTreeMap<(String, String), usize> {
    let root = src_root();
    let words = vocabulary();
    let mut pending: Vec<std::path::PathBuf> = DEBT_ROOTS.iter().map(|directory| root.join(directory)).collect();
    // Keyed by path relative to `src`, so a file both walked and listed in `DEBT_FILES` counts once.
    let mut files: std::collections::BTreeSet<String> = DEBT_FILES.iter().map(|file| file.to_string()).collect();
    while let Some(directory) = pending.pop() {
        // A missing root is a moved tree: the scan must fail there, not read nothing.
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("derivation debt root {}: {error}", directory.display()));
        for entry in entries.map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() { pending.push(path); continue; }
            let file = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            if !debt_exempt(&file) { files.insert(file); }
        }
    }
    files.extend(undecoding_staged_files(&root));
    let mut debt = std::collections::BTreeMap::new();
    for file in files {
        if !file.ends_with(".rs") || is_test_file(&file) { continue; }
        let source = std::fs::read_to_string(root.join(&file)).unwrap();
        // Any inline test module closes the production code; its fixtures name opcodes freely.
        let code = source.split("\n#[cfg(test)]\nmod ").next().unwrap();
        let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
        count_decisions(code, &file, &words, &mut debt);
    }
    count_staged_opcode_lists(&root, &words, &mut debt);
    // Opcodes with no staged row: a JS opcode the catalog gives no staged decoder, a Wasm opcode
    // no `wasm_step::Step` describes. An op the catalog marks `NO_STEP` has no meaning to derive:
    // the wide prefix (`Wide`) is never dispatched, and `Nop` does nothing.
    for index in 0..quench_runtime::bytecode::Op::COUNT {
        let op = quench_runtime::bytecode::Op::from_index(index).unwrap();
        let staged = quench_runtime::staged::op_has_row(op);
        if !staged { debt.insert(("<catalog>".to_owned(), format!("unstaged:{}", quench_runtime::bytecode::Op::NAMES[index])), 1); }
    }
    debt
}

const DEBT_FILE: &str = include_str!("../../src/staged/derivation_debt.txt");

fn render_debt(debt: &std::collections::BTreeMap<(String, String), usize>) -> String {
    let total: usize = debt.values().sum();
    let mut out = format!("# Derivation debt: each place a tier decides an opcode's meaning outside its staged row\n\
        # (`tests/staged_guards/coverage.rs`, `tiers_derive_opcode_meaning_from_the_interpreter`). Lines are\n\
        # `file token count`; counts may only shrink, and a new line fails. Goal: an empty file.\n\
        # total {total}\n");
    for ((file, token), count) in debt { out.push_str(&format!("{file} {token} {count}\n")); }
    out
}

/// The staged single-opcode aliases (`staged::jumps`, `staged::calls`, ...) that `alias_selectors_name_one_row`
/// pins: each is true for exactly one opcode, whose record decodes to the operation its doc names. The debt
/// scan counts an alias's opcode as derived only when this list names the alias.
const ALIAS_SELECTORS: &[&str] = &[
    "reads_named_field", "reads_element", "writes_element", "computes_binary", "computes_unary", "loads_constant",
    "converts_numeric", "increments", "calls", "calls_array", "jumps", "returns", "reads_capture", "reads_name",
    "reads_environment_slot", "defines_array_element", "requires_object_coercible", "writes_this_field", "makes_closure",
    "clones_environment", "stores_environment_slot", "writes_environment_slot", "writes_capture", "jumps_when_false",
    "does_nothing", "stores_var_binding", "loads_this", "awaits", "constructs", "selects_string_case",
    "requires_iterator_result", "compare_jump", "binary", "copies_register", "calls_method_site",
];

/// The single-opcode aliases over crate-private operations (the Wasm families), which the crate's
/// `staged::alias_pins` pins as `alias_selectors_name_one_row` pins the public ones.
const CRATE_ALIAS_SELECTORS: &[&str] = &[
    "wasm_branch_table", "wasm_simd", "wasm_simd_shuffle", "wasm_memory_address", "wasm_memory_load", "wasm_memory_store",
    "wasm_f64_unary", "wasm_instance_binding", "wasm_fill_registers",
];
