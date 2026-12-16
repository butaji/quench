//! The Cranelift depth: each block compiled to machine code on the shared frame and ABI.

use std::cell::{Cell, RefCell};

use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::default_libcall_names;
use quench_core::kernel::{BlockId, Built, Cost, Depth};

use crate::lower::compile;
use crate::toy::ToyBlocks;

/// Ir the estimate charges for building one block.
const ESTIMATE_BUILD_IR: u64 = 10;
/// Ir the estimate charges for one run of a compiled block.
const ESTIMATE_RUN_IR: u64 = 1;
/// Bytes the estimate charges for one compiled block.
const ESTIMATE_BYTES: u64 = 64;

/// Owns the JIT module whose finalized functions are the depth's code.
pub struct CraneliftDepth {
    module: RefCell<JITModule>,
    serial: Cell<u32>,
}

impl CraneliftDepth {
    /// A depth with an empty JIT module for the host.
    pub fn new() -> Self {
        let builder =
            JITBuilder::new(default_libcall_names()).expect("the host has a Cranelift ISA");
        Self {
            module: RefCell::new(JITModule::new(builder)),
            serial: Cell::new(0),
        }
    }

    fn next_name(&self) -> String {
        let serial = self.serial.get();
        self.serial.set(serial + 1);
        format!("quench_toy_block_{serial}")
    }
}

impl Default for CraneliftDepth {
    fn default() -> Self {
        Self::new()
    }
}

impl<P: ToyBlocks> Depth<P> for CraneliftDepth {
    fn estimate(&self, _program: &P, _block: BlockId) -> Option<Cost> {
        Some(Cost {
            build: ESTIMATE_BUILD_IR,
            per_run: ESTIMATE_RUN_IR,
            bytes: ESTIMATE_BYTES,
        })
    }

    fn build(&self, program: &P, block: BlockId) -> Option<Built> {
        let desc = program.block(block);
        let name = self.next_name();
        let mut module = self.module.borrow_mut();
        let compiled = compile(&mut module, &name, &desc)?;
        let cost = Cost {
            build: ESTIMATE_BUILD_IR,
            per_run: ESTIMATE_RUN_IR,
            bytes: compiled.bytes,
        };
        Some(Built {
            code: compiled.code,
            deps: Vec::new(),
            cost,
            tail: Some(compiled.tail),
        })
    }
}
