//! The JIT's compile routes, which link only into a binary whose runtimes run them: `Vm::new`
//! installs them (`quench_layer_enable_jit`) as it makes a runtime, while a binary that only
//! resumes a runtime saved at rest (`Vm::new_at_rest`) never names them, so it links no
//! Cranelift. Without them every route declines and the interpreter runs, as under `--no-jit`.
//! The lane's handlers are installed the same way: every opcode's by `Vm::new`
//! (`install_all_lane_rows`), a saved program's own by its image (`install_lane_rows`).
#[allow(unused_imports)]
use crate::ext_traits::*;

pub(crate) use crate::compiled::jit_route_table::{JIT, JitRoutes, jit};

pub(crate) type LaneFusion = fn(
    &mut [crate::dispatch_fast::RecordDraft],
    &[quench_runtime::bytecode::WideInstruction],
    Option<&quench_runtime::compile::liveness::RegisterMasks>,
    bool,
    bool,
) -> Vec<(usize, usize)>;

static LANE_FUSION: std::sync::OnceLock<LaneFusion> = std::sync::OnceLock::new();

/// The lane's fusion pass, or `None` when built or initialized without lane rows.
#[inline]
pub(crate) fn lane_fusion() -> Option<LaneFusion> {
    LANE_FUSION.get().copied()
}

#[unsafe(no_mangle)]
fn quench_layer_enable_jit() {
    #[cfg(feature = "lane")]
    {
        install_all_lane_rows();
        install_lane_fusion();
    }
    #[cfg(feature = "jit")]
    {
        JIT.get_or_init(|| JitRoutes {
            lane: crate::dispatch_fast::jit_lane_body,
            region: crate::compiled::loop_pending,
            wasm: <quench_runtime::vm::Vm as crate::compiled::WasmCompileVm>::compile_wasm_program,
            regexp: crate::regexp_native::enable_compiler,
        });
    }
}
const _: quench_runtime::vm::layer_hooks::signatures::enable_jit = quench_layer_enable_jit;

use crate::dispatch_fast::{LaneHandler, LaneHandlers, TABLE_ROW, TABLE_ROWS, lane_handlers};

/// One opcode's lane handlers, by jump direction and accumulator field, as a static of its own
/// (`lane_rows`): a binary links an opcode's handlers exactly when it names the opcode's row,
/// which this crate instantiated, so naming it compiles nothing again.
pub struct JitLaneRow(u16, LaneHandlers);

impl JitLaneRow {
    const fn of<const OP: u16>() -> Self {
        Self(OP, lane_handlers::<OP>())
    }

    /// The bytecode opcode index this lane row belongs to.
    pub const fn opcode(&self) -> u16 {
        self.0
    }
}

/// Images may leave entries empty for opcodes outside the program.
type LaneGroup = [Option<&'static JitLaneRow>; TABLE_ROW as usize];
type LaneRows = [LaneGroup; TABLE_ROWS];

#[cfg(feature = "lane")]
macro_rules! lane_rows {
    ($($group:ident = $index:literal),*) => {
        /// Each opcode's row (`JitLaneRow`): opcode `LANE_ROW_GROUP * g + r` is `g{g}::R{r}`.
        pub mod lane_rows {
            $(pub mod $group {
                use super::super::{JitLaneRow, LaneGroup, TABLE_ROW};
                lane_rows!(@group $index R0 0 R1 1 R2 2 R3 3 R4 4 R5 5 R6 6 R7 7 R8 8 R9 9 R10 10 R11 11 R12 12 R13 13 R14 14 R15 15);
            })*
        }
        /// Every opcode's row: a binary that makes runtimes with `Vm::new` installs these.
        static ALL_LANE_ROWS: LaneRows = [$(lane_rows::$group::ROWS),*];
    };
    (@group $index:literal $($row:ident $offset:literal)*) => {
        $(pub static $row: JitLaneRow = JitLaneRow::of::<{ $index * TABLE_ROW + $offset }>();)*
        pub(in super::super) const ROWS: LaneGroup = [$(Some(&$row)),*];
    };
}
#[cfg(feature = "lane")]
lane_rows!(
    g0 = 0,
    g1 = 1,
    g2 = 2,
    g3 = 3,
    g4 = 4,
    g5 = 5,
    g6 = 6,
    g7 = 7,
    g8 = 8,
    g9 = 9,
    g10 = 10,
    g11 = 11,
    g12 = 12,
    g13 = 13,
    g14 = 14,
    g15 = 15,
    g16 = 16,
    g17 = 17,
    g18 = 18
);
/// An execution-only support names no opcode's handlers (`quench_layer_enable_jit`).
#[cfg(not(feature = "lane"))]
pub mod lane_rows {}

/// Opcodes per `lane_rows` group.
pub const LANE_ROW_GROUP: u16 = TABLE_ROW;

static LANE_ROWS: std::sync::OnceLock<&'static LaneRows> = std::sync::OnceLock::new();

/// Installs every opcode's lane handlers; the first installation holds.
pub fn install_all_lane_rows() {
    #[cfg(feature = "lane")]
    let _ = LANE_ROWS.set(&ALL_LANE_ROWS);
}

/// Installs the lane's superinstruction fusion pass (`fuse_chains`, `fuse_rows`); the first
/// installation holds. `loop_sites` is whether the view installs loop sites (every JS view; no Wasm
/// view).
pub fn install_lane_fusion() {
    #[cfg(feature = "lane")]
    let _ = LANE_FUSION.set(|records, decoded, live, loop_sites, raw_results| {
        use crate::dispatch_fast::lane_frame::{fuse_chains, fuse_rows};
        let mut fused = fuse_chains(records, decoded, live, raw_results);
        fused.extend(fuse_rows(records, decoded, live, loop_sites, raw_results));
        fused
    });
}

/// Installs only `rows` and the plain jump every view relies on: a program's image names the
/// rows of the opcodes its programs run and links no other opcode's handlers. An instruction of
/// another opcode has no lane handler and runs on the general path, as one whose fields do not
/// fit the lane does.
pub fn install_lane_rows(rows: &[&'static JitLaneRow]) {
    static JUMP: JitLaneRow = JitLaneRow::of::<{ quench_runtime::bytecode::index::JUMP }>();
    let mut installed: Box<LaneRows> =
        Box::new([[None; TABLE_ROW as usize]; TABLE_ROWS]);
    for row in rows.iter().copied().chain([&JUMP]) {
        installed[usize::from(row.0 / TABLE_ROW)][usize::from(row.0 % TABLE_ROW)] = Some(row);
    }
    let _ = LANE_ROWS.set(Box::leak(installed));
}

/// The installed handler of opcode `op` for one key rule (`typed`), jump direction and accumulator field.
#[inline]
pub(crate) fn handler_in_lane(typed: bool, backward: bool, acc: u8, op: usize) -> Option<LaneHandler> {
    let group = LANE_ROWS.get()?.get(op / usize::from(TABLE_ROW))?;
    group[op % usize::from(TABLE_ROW)]?.1[usize::from(typed)][usize::from(backward)][usize::from(acc)]
}
