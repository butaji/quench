//! The direct opcodes of the scalar memory32 accesses: each load and store has one opcode, which names its
//! `MemoryLoad` or `MemoryStore` operator (`direct_op`, `from_direct_op`), so dispatch needs no selector decode.
//! The access semantics stay with the `MemoryLoad` and `MemoryStore` rules in `wasm_memory`.

#[cfg(not(stencil_build))]
macro_rules! direct_accesses {
    ($kind:ty; others [$($other:ident)*]; non_direct [$($plain:ident)*]; $($name:ident => $op:ident;)+) => {
        impl $kind {
            pub(crate) const fn direct_op(self) -> Option<crate::bytecode::Op> {
                match self { $(Self::$name => Some(crate::bytecode::Op::$op),)+ $(Self::$plain => None,)* }
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub const fn from_direct_op(op: crate::bytecode::Op) -> Option<Self> {
                match op.wasm_memory_route() {
                    $(crate::bytecode::WasmMemoryRoute::$op => Some(Self::$name),)+
                    $(crate::bytecode::WasmMemoryRoute::$other => None,)*
                }
            }
        }
    }
}
#[cfg(not(stencil_build))]
direct_accesses! { crate::wasm::memory::MemoryLoad; others [WasmI32Store WasmI64Store WasmF32Store WasmF64Store WasmI32Store8 WasmI32Store16 WasmI64Store8 WasmI64Store16 WasmI64Store32 WasmMemoryCopy WasmMemoryFill WasmMemorySize WasmMemoryGrow None]; non_direct [V128Load V128Load8x8S V128Load8x8U V128Load16x4S V128Load16x4U V128Load32x2S V128Load32x2U V128Load8Splat V128Load16Splat V128Load32Splat V128Load64Splat V128Load32Zero V128Load64Zero];
    I32Load => WasmI32Load;
    I64Load => WasmI64Load;
    F32Load => WasmF32Load;
    F64Load => WasmF64Load;
    I32Load8S => WasmI32Load8S;
    I32Load8U => WasmI32Load8U;
    I32Load16S => WasmI32Load16S;
    I32Load16U => WasmI32Load16U;
    I64Load8S => WasmI64Load8S;
    I64Load8U => WasmI64Load8U;
    I64Load16S => WasmI64Load16S;
    I64Load16U => WasmI64Load16U;
    I64Load32S => WasmI64Load32S;
    I64Load32U => WasmI64Load32U;
}
#[cfg(not(stencil_build))]
direct_accesses! { crate::wasm::memory::MemoryStore; others [WasmI32Load WasmI64Load WasmF32Load WasmF64Load WasmI32Load8S WasmI32Load8U WasmI32Load16S WasmI32Load16U WasmI64Load8S WasmI64Load8U WasmI64Load16S WasmI64Load16U WasmI64Load32S WasmI64Load32U WasmMemoryCopy WasmMemoryFill WasmMemorySize WasmMemoryGrow None]; non_direct [V128Store];
    I32Store => WasmI32Store;
    I64Store => WasmI64Store;
    F32Store => WasmF32Store;
    F64Store => WasmF64Store;
    I32Store8 => WasmI32Store8;
    I32Store16 => WasmI32Store16;
    I64Store8 => WasmI64Store8;
    I64Store16 => WasmI64Store16;
    I64Store32 => WasmI64Store32;
}
