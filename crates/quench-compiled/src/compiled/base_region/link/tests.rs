use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::LaneHelper;
use crate::compiled::base_region::call_plan::DirectFacts;
use crate::compiled::base_region::declared::EntryGuard;
use crate::compiled::base_region::*;
use crate::compiled_ext_traits::*;
use quench_bjit::{HOLES, call, padded_holes};
use crate::compiled::base_region::link::entry::guard_mask;
use crate::compiled::base_region::link::entry::{EntryRow, INT32_BIT, entry_rows};
use crate::compiled::base_region::link::exits::{Stub, Target};
use crate::compiled::base_region::link::exits::{Leave, Leaves, append_routines, exit_addresses, exit_targets};
use crate::compiled::base_region::link::place::SymbolSite;
use crate::compiled::base_region::link::place::place_rows;
use crate::compiled::base_region::link::place::placed_rows;
use crate::compiled::base_region::link::proven::Proven;
use crate::compiled::stitcher::routine;
use crate::compiled::base_region::link::layout::{Layout, spill_list};
use crate::compiled::base_region::link::linking::*;
use crate::compiled::base_region::link::linked::*;
use crate::compiled::LaneHelpers;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{self, Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::typed_ir::{Representation, Type};
use quench_runtime::value::Value;
use quench_runtime::vm::in_presence::InPresence;
use std::collections::BTreeMap;
use std::sync::Mutex;
use crate::compiled::base_region::function::inlined_exit_key;
use crate::compiled::base_region::sites::*;
use crate::compiled::base_region::decode::*;
use crate::compiled::base_region::entry_facts::*;
use crate::compiled::base_region::globals::*;
use crate::compiled::base_region::link::row_entries;
use crate::compiled::base_region::link::*;
use crate::compiled::base_region::plan::*;
use crate::compiled::base_region::repr::*;
use crate::compiled::base_region::resume::ResumeTable;
use crate::compiled::base_region::resume::*;
use crate::compiled::base_region::span::*;
use crate::compiled::base_region::steps::covers;
use crate::compiled::base_region::steps::*;
use crate::compiled::base_region::stitch::*;
use crate::compiled::base_region::webs::*;

use crate::compiled::base_region::link::*;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use quench_bjit::{EXIT_STUB_LEN, Reloc};

/// The machine code of a bare return on the host architecture.
#[cfg(target_arch = "x86_64")]
fn ret() -> Vec<u8> {
    vec![quench_bjit::RET]
}

/// The machine code of a bare return on the host architecture.
#[cfg(target_arch = "aarch64")]
fn ret() -> Vec<u8> {
    quench_bjit::RET.to_vec()
}

/// A row that is one `jmp rel32` through its first exit hole.
#[cfg(target_arch = "x86_64")]
fn exiting() -> Stencil {
    let exit = Reloc {
        offset: 1,
        class: quench_bjit::REL32,
        index: quench_bjit::EXIT,
        addend: -(std::mem::size_of::<i32>() as i64),
    };
    Stencil {
        code: vec![quench_bjit::stub::JMP_REL32, 0, 0, 0, 0],
        relocs: vec![exit],
        imm32: Vec::new(),
        tail: None,
        hot_len: 5,
    }
}

/// A row that is one `b` through its first exit hole (its displacement counts from its start).
#[cfg(target_arch = "aarch64")]
fn exiting() -> Stencil {
    let exit = Reloc {
        offset: 0,
        class: quench_bjit::BRANCH26,
        index: quench_bjit::EXIT,
        addend: 0,
    };
    let code = quench_bjit::stub::A64_B.to_le_bytes().to_vec();
    Stencil {
        code,
        relocs: vec![exit],
        imm32: Vec::new(),
        tail: None,
        hot_len: 4,
    }
}

/// Where the row at `at` of `code` jumps to.
#[cfg(target_arch = "x86_64")]
fn jump_target(code: &[u8], at: usize) -> usize {
    let field = at + 1;
    let displacement = i32::from_le_bytes(
        code[field..field + std::mem::size_of::<i32>()]
            .try_into()
            .expect("a displacement"),
    );
    (field as i64 + std::mem::size_of::<i32>() as i64 + i64::from(displacement)) as usize
}

/// Where the row at `at` of `code` branches to (its `b` displacement counts from `at`).
#[cfg(target_arch = "aarch64")]
fn jump_target(code: &[u8], at: usize) -> usize {
    let insn = u32::from_le_bytes(code[at..at + JUMP_LEN].try_into().expect("an instruction"));
    (at as i64 + quench_bjit::patch::branch_delta(insn, quench_bjit::class::BRANCH26)) as usize
}

/// A row's stub and a leave row lie after every hot row, the stub after the routines, and each
/// exit reaches its own target.
#[test]
fn exits_land_in_the_cold_area_behind_the_hot_rows() {
    let (hot, leave) = (exiting(), leave_row(ret()));
    let hole = [0u64; HOLES];
    let rows = [
        Placed {
            stencil: &hot,
            hole: &hole,
            taken: None,
            cold: false,
        },
        Placed {
            stencil: &hot,
            hole: &hole,
            taken: None,
            cold: false,
        },
        Placed {
            stencil: &leave,
            hole: &hole,
            taken: None,
            cold: false,
        },
    ];
    let exits = [
        vec![Target::External(Stub { pc: 7, routine: 0 })],
        vec![Target::Row(2)],
        Vec::new(),
    ];
    let routines = [ret()];
    let (code, ..) =
        place_rows(Ending::Body, &rows, (&exits, &routines), &[], 0, &[]).expect("a layout");
    let head = thunk(Ending::Body, 0, 0).expect("a thunk").len();
    let (second, leave_at) = (head + hot.code.len(), head + 2 * hot.code.len());
    let stub = leave_at + leave.code.len() + routines[0].len();
    assert_exit_landings(&code, head, second, leave_at, stub);
    assert_eq!(code.len(), stub + EXIT_STUB_LEN);
}

fn assert_exit_landings(code: &[u8], head: usize, second: usize, leave_at: usize, stub: usize) {
    assert_eq!(
        jump_target(code, head),
        stub,
        "the first row's exit is its stub"
    );
    assert_eq!(
        jump_target(code, second),
        leave_at,
        "the second row's exit is the leave row"
    );
}
