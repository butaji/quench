//! The census's metrics: what each counts, where, and which way it moves toward done.

use quench_tier_corpus::paths::{DEFAULT_INVERSIONS, FALLBACKS, TIER_INVERSIONS, TIER_ORDER};

use super::{Direction, Extract, Metric, Source, extract};

/// The tier policy's own files: the one home that may read the mode (TOD-2456).
const MODE_POLICY: &[&str] = &[
    "crates/quench-runtime/src/jit_mode.rs",
    "crates/quench-runtime/src/vm/tier_policy.rs",
    "crates/quench-runtime/src/vm/tier_policy/modes.rs",
    "crates/quench-runtime/src/vm/tier_machine.rs",
    "crates/quench-compiled/src/compiled/admission.rs",
];

/// The opcode catalog: the `opcodes!` table every opcode's row is declared in.
const OPCODE_TABLE: &str = "crates/quench-runtime/src/bytecode/opcode_rows.rs";

const COMPILED: &str = "crates/quench-compiled/src/compiled";
const LOWERING_FRAGMENTS: &[&str] = &["lower", "region"];
const RUNTIME: &str = "crates/quench-runtime/src";
const ENGINE: &str = "crates/quench-runtime-engine/src";
/// The compiled tiers, cut out of the engine crate: scanned wherever the engine is.
const COMPILED_CRATE: &str = "crates/quench-compiled/src";
const LANE_DISPATCH: &str = "crates/quench-runtime-engine/src/dispatch_fast";
const STAGED: &str = "crates/quench-runtime/src/staged";
/// The lane's own staged rows (`dispatch_fast/lane_frame/staged_ops`): staged code the engine holds beside `STAGED`.
const LANE_STAGED: &str = "crates/quench-runtime-engine/src/dispatch_fast/lane_frame/staged_ops";
const BJIT_SRC: &str = "crates/quench-bjit/src";
const BJIT_STENCILS: &str = "crates/quench-bjit/stencils";
/// The AOT compiler's code (`quench/src/aot`, which holds the residual kinds and the fixpoint solvers); the `quench`
/// crate's other modules are the runtime's host, not tier code.
const AOT: &str = "crates/quench/src/aot";
/// Every tree tier code can live in: a metric over tier code scans all of them, so no tier is left unscanned.
const TIER_TREES: &[Source] = &[
    Source::Tree(RUNTIME, &[]),
    Source::Tree(ENGINE, &[]),
    Source::Tree(COMPILED_CRATE, &[]),
    Source::Tree(BJIT_SRC, &[]),
    Source::Tree(BJIT_STENCILS, &[]),
    Source::Tree(AOT, &[]),
];

pub(super) const METRICS: &[Metric] = &[
    // TOD-2417 (check once, facts travel, rows trust them): every guard a staged row takes itself is a re-check
    // a fact could carry instead; shrinks as rows take proof tokens (`staged::proof`) and held dependencies.
    Metric {
        name: "staged_rechecks",
        direction: Direction::Down,
        sources: &[Source::Tree(STAGED, &[]), Source::Tree(LANE_STAGED, &[])],
        extract: Extract::Text(extract::staged_rechecks),
    },
    // TOD-2417 (one handler definition for every tier): each place the u-jit composes Emit-stage words itself, instead
    // of running a staged row, is a second home of semantics the tiers can disagree on. Target 0.
    Metric {
        name: "hand_lowerings",
        direction: Direction::Down,
        // The lane-region lowering it counted is deleted; the residual compiler reports its own hand share
        // (`aot::residual` provenance), so this stays at 0 until a hand lowering returns here.
        sources: &[],
        extract: Extract::Text(extract::hand_lowerings),
    },
    // TOD-2417 step 2: a second row for one fact (`char_code_at_within` beside `char_code_at`) restates a row; the
    // fact folds the check into the one row instead. Target 0.
    Metric {
        name: "variant_rows",
        direction: Direction::Down,
        sources: &[Source::Tree(STAGED, &[]), Source::Tree(LANE_STAGED, &[])],
        extract: Extract::Text(extract::variant_rows),
    },
    // TOD-2417 step 3: a staged row's call into a helper no tier specializes (`vm_step`, `call_out`, `call_helper`,
    // `call_native`) is a hole in the projection. Target 0.
    Metric {
        name: "opaque_helper_calls",
        direction: Direction::Down,
        sources: &[Source::Tree(STAGED, &[]), Source::Tree(LANE_STAGED, &[])],
        extract: Extract::Text(extract::opaque_helper_calls),
    },
    // TOD-2417 step 3: raw memory lines written by hand in the stencils (not projected from a staged row). Target 0.
    Metric {
        name: "bjit_stencil_lines",
        direction: Direction::Down,
        sources: &[Source::Tree("crates/quench-bjit/stencils", &[])],
        extract: Extract::Text(extract::bjit_stencil_lines),
    },
    Metric {
        name: "opcodes",
        direction: Direction::Informational,
        sources: &[Source::File(OPCODE_TABLE)],
        extract: Extract::Syntax(extract::opcode_variants),
    },
    Metric {
        name: "opcodes_with_staged_operation",
        direction: Direction::Up,
        sources: &[Source::File(OPCODE_TABLE)],
        extract: Extract::Syntax(extract::staged_opcodes),
    },
    // The official purity debt: the summed counts of `staged/derivation_debt.txt` (its `# total`), not its lines,
    // which a change of the file's granularity moves without any debt paid or added.
    Metric {
        name: "derivation_debt",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/derivation_debt.txt",
        )],
        extract: Extract::Text(extract::debt_total),
    },
    Metric {
        name: "tier_opcode_arms",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-compiled/src/compiled/lane_unit.rs"),
            Source::File("crates/quench-compiled/src/compiled/osr_loop.rs"),
            Source::File("crates/quench-compiled/src/compiled.rs"),
            Source::File("crates/quench-compiled/src/js_compiled.rs"),
            Source::File("crates/quench-compiled/src/compiled/base_region/decode.rs"),
            Source::Tree(COMPILED, LOWERING_FRAGMENTS),
        ],
        extract: Extract::Syntax(extract::opcode_arms),
    },
    Metric {
        name: "frame_structs",
        direction: Direction::Down,
        sources: &[
            Source::Tree("crates/quench-runtime/src/vm", &[]),
            Source::Tree(ENGINE, &[]),
            Source::Tree(COMPILED_CRATE, &[]),
            Source::Tree(BJIT_SRC, &[]),
            Source::Tree(AOT, &[]),
        ],
        extract: Extract::Syntax(extract::frame_structs),
    },
    Metric {
        name: "exit_mechanisms",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-compiled/src/compiled.rs"),
            Source::Tree(COMPILED, &[]),
        ],
        extract: Extract::Syntax(extract::exit_mechanisms),
    },
    Metric {
        name: "tier_policy_constants",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime/src/vm/tier_policy.rs"),
            Source::Tree("crates/quench-runtime/src/vm/tier_policy", &[]),
        ],
        extract: Extract::Syntax(extract::tier_policy_literals),
    },
    Metric {
        name: "entry_kinds",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-compiled/src/compiled.rs"),
            Source::Tree(COMPILED, &[]),
        ],
        extract: Extract::Syntax(extract::entry_uses),
    },
    Metric {
        name: "untagged_memory_accesses",
        direction: Direction::Down,
        sources: &[Source::Tree(COMPILED, &[])],
        extract: Extract::Syntax(extract::untagged_memory_accesses),
    },
    Metric {
        name: "stencil_opcodes",
        direction: Direction::Up,
        sources: &[Source::File(
            "crates/quench-compiled/src/compiled/base_region/decode.rs",
        )],
        extract: Extract::Syntax(extract::decoder_classes),
    },
    Metric {
        name: "fact_homes",
        direction: Direction::Down,
        sources: TIER_TREES,
        extract: Extract::Syntax(extract::fact_homes),
    },
    Metric {
        name: "epoch_fields",
        direction: Direction::Down,
        sources: TIER_TREES,
        extract: Extract::Syntax(extract::epoch_fields),
    },
    Metric {
        name: "guest_reentries",
        direction: Direction::Down,
        sources: TIER_TREES,
        extract: Extract::Syntax(extract::guest_reentries),
    },
    Metric {
        name: "wall_clock_reads",
        direction: Direction::Down,
        sources: TIER_TREES,
        extract: Extract::Syntax(extract::wall_clock_reads),
    },
    Metric {
        name: "mode_reads_outside_policy",
        direction: Direction::Down,
        sources: &[
            Source::Outside(RUNTIME, MODE_POLICY),
            Source::Outside(ENGINE, MODE_POLICY),
            Source::Outside(COMPILED_CRATE, MODE_POLICY),
            Source::Outside(BJIT_SRC, MODE_POLICY),
            Source::Outside(AOT, MODE_POLICY),
        ],
        extract: Extract::Syntax(extract::mode_reads),
    },
    Metric {
        name: "stable_epoch_reads",
        direction: Direction::Down,
        sources: TIER_TREES,
        extract: Extract::Syntax(extract::stable_epoch_reads),
    },
    Metric {
        name: "tier_runtime_internals",
        direction: Direction::Down,
        sources: &[
            Source::Tree(ENGINE, &[]),
            Source::Tree(COMPILED_CRATE, &[]),
            Source::Tree(BJIT_SRC, &[]),
            Source::Tree(BJIT_STENCILS, &[]),
            Source::Tree(AOT, &[]),
            Source::File("crates/quench-runtime/src/tier_surface.rs"),
        ],
        extract: Extract::Text(extract::runtime_internals),
    },
    Metric {
        name: "fallback_jit_rejects",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_jit_rejects),
    },
    Metric {
        name: "fallback_helper_calls",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_helper_calls),
    },
    Metric {
        name: "fallback_deopts",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_deopts),
    },
    Metric {
        name: "fallback_opaque_natives",
        direction: Direction::Down,
        sources: &[Source::File(FALLBACKS)],
        extract: Extract::Text(extract::fallback_opaque_natives),
    },
    Metric {
        name: "tier_order_violations",
        direction: Direction::Down,
        sources: &[Source::File(TIER_ORDER)],
        extract: Extract::Text(extract::text_lines),
    },
    // The per-op tier ladder (quench-gate step `ir-budget`): ops b-jit runs in more than the
    // interpreter, and ops the default mode runs in more than b-jit.
    Metric {
        name: "tier_inversions_b_jit",
        direction: Direction::Down,
        sources: &[Source::File(TIER_INVERSIONS)],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "tier_inversions_default",
        direction: Direction::Down,
        sources: &[Source::File(DEFAULT_INVERSIONS)],
        extract: Extract::Text(extract::text_lines),
    },
    // The lane interpreter's code lines (`extract::code_lines`): imports, module declarations, attributes and
    // comments are left out, so splitting a file to the size rules moves nothing.
    Metric {
        name: "lane_dispatch_code_lines",
        direction: Direction::Down,
        sources: &[
            Source::File("crates/quench-runtime-engine/src/dispatch_fast.rs"),
            Source::Tree(LANE_DISPATCH, &[]),
        ],
        extract: Extract::Text(extract::code_lines),
    },
    // Slow paths (user 2026-12-12: "Can we remove slow executions at all?"): functions marked cold or named for a
    // miss, a slow, generic or general step, a fallback, a deopt or a bailout, in every tier and the AOT compiler.
    // Each is where a fact the edge did not prove sends execution; proving it deletes the path. Target 0.
    Metric {
        name: "slow_paths",
        direction: Direction::Down,
        sources: &[
            Source::Tree(RUNTIME, &[]),
            Source::Tree(ENGINE, &[]),
            Source::Tree(COMPILED_CRATE, &[]),
            Source::Tree("crates/quench-bjit/src", &[]),
            Source::Tree("crates/quench-bjit/stencils", &[]),
            Source::Tree("crates/quench/src/aot", &[]),
        ],
        extract: Extract::Syntax(extract::slow_paths),
    },
    // The duplication guards' allowances (SSOT 2, TOD-2232), each shrink-only in its own test: the
    // hand copies of a JS meaning (`semantics_duplication.rs`), the opcode and family names of the
    // derivation debt (`coverage.rs`), and the fixpoint drivers beside `dataflow::solve` (`fixpoint_drivers.rs`).
    Metric {
        name: "semantics_debt_lines",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/semantics_debt.txt",
        )],
        extract: Extract::Text(extract::text_lines),
    },
    Metric {
        name: "opcode_name_debt",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/derivation_debt.txt",
        )],
        extract: Extract::Text(extract::opcode_name_debt),
    },
    Metric {
        name: "fixpoint_drivers",
        direction: Direction::Down,
        sources: &[Source::File(
            "crates/quench-runtime/src/staged/fixpoint_debt.txt",
        )],
        extract: Extract::Text(extract::debt_total),
    },
];
