//! `Snap` for the records of an AOT image and the native code they hold. The image file
//! (`quench-compiled`'s `aot_image::file`) writes and reads them through the snapshot's
//! `Writer` and `Reader`. A record writes its fields in declaration order, a fieldless enum
//! writes its position in its variants, and an `Option` writes a flag byte.

use super::*;
use crate::vm::engine_types::{
    AotFunction, AotRegexp, BaseImage, CallSite, ExitSig, ExitSite, ExitTable, FrameFacts,
    FrameMap, HeapValueRecipe, Home, LaneImage, ShapeRecipe, WasmRows,
};
use crate::vm::native_code::relocatable_code::{RelocKind, RelocatableCode, Relocation};
use quench_edge::LayoutId;
use quench_facts::call_facts::{ArgFact, ExactShape};

snapshot_enum!(exit_kind: crate::vm::engine_types::ExitKind {
    At,
    Inlined,
    Callee,
    Entry,
});

snapshot_enum!(exit_fact: crate::vm::engine_types::ExitFact {
    NumberKind,
    Shape,
    Callee,
    Element,
    Global,
    Unclassified,
});

snapshot_enum!(reloc_kind: RelocKind {
    Abs8,
    X86PCRel4,
    X86CallPCRel4,
    X86CallPLTRel4,
    Arm64Call,
    Aarch64AdrPrelPgHi21,
    Aarch64AddAbsLo12Nc,
    Abs4,
});

impl Snap for crate::vm::engine_types::ExitKind {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        exit_kind::write(writer, *self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        exit_kind::read(reader)
    }
}

impl Snap for crate::vm::engine_types::ExitFact {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        exit_fact::write(writer, *self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        exit_fact::read(reader)
    }
}

impl Snap for RelocKind {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        reloc_kind::write(writer, *self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        reloc_kind::read(reader)
    }
}

impl Snap for Home {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self::Scratch(at) = *self;
        writer.u16(at);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::Scratch(reader.u16()?))
    }
}

impl Snap for LayoutId {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

/// The wire tag of each `HeapValueRecipe` variant: `snap` writes it, `unsnap` matches it.
const RECIPE_INTRINSIC: u8 = 0;
const RECIPE_GLOBAL: u8 = 1;
const RECIPE_STRING: u8 = 2;
const RECIPE_PROTOTYPE_OF: u8 = 3;
const RECIPE_CLOSURE_OF: u8 = 4;

impl Snap for HeapValueRecipe {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (tag, key) = match *self {
            Self::Intrinsic(key) => (RECIPE_INTRINSIC, key),
            Self::Global(key) => (RECIPE_GLOBAL, key),
            Self::String(key) => (RECIPE_STRING, key),
            Self::PrototypeOf(key) => (RECIPE_PROTOTYPE_OF, key),
            Self::ClosureOf(key) => (RECIPE_CLOSURE_OF, key),
        };
        writer.u8(tag);
        writer.u32(key);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let key = reader.u32()?;
        Ok(match tag {
            RECIPE_INTRINSIC => Self::Intrinsic(key),
            RECIPE_GLOBAL => Self::Global(key),
            RECIPE_STRING => Self::String(key),
            RECIPE_PROTOTYPE_OF => Self::PrototypeOf(key),
            RECIPE_CLOSURE_OF => Self::ClosureOf(key),
            _ => return Err(SnapshotError("invalid snapshot heap value recipe".into())),
        })
    }
}

impl Snap for CallSite {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        // The record's callee is the loader's to bind, so only its planned words are written.
        let record = &self.record;
        writer.u32(self.function);
        writer.u32(self.pc);
        writer.u32(self.callee);
        writer.u64(record.packed);
        writer.u64(record.proven_args);
        for register in [
            record.callee_register,
            record.this_register,
            record.args_register,
            record.result_register,
        ] {
            writer.u16(register);
        }
        record.argument_places.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let (function, pc, callee) = (reader.u32()?, reader.u32()?, reader.u32()?);
        let packed = reader.u64()?;
        let proven_args = reader.u64()?;
        let [
            callee_register,
            this_register,
            args_register,
            result_register,
        ] = [reader.u16()?, reader.u16()?, reader.u16()?, reader.u16()?];
        let argument_places = Snap::unsnap(reader)?;
        Ok(Self {
            function,
            pc,
            callee,
            record: quench_facts::call_record::CallRecord {
                // Bound to no closure: the deleted marker, which no callee register holds at a call.
                callee: crate::value::Value::DELETED.to_bits(),
                packed,
                proven_args,
                callee_register,
                this_register,
                args_register,
                result_register,
                argument_places,
                ..Default::default()
            },
        })
    }
}

snap_struct!(ArgFact { languages, shape });
snap_struct!(ExactShape {
    shape,
    link,
    layout
});
snap_struct!(FrameMap { live });
snap_struct!(FrameFacts { regs });
snap_struct!(ExitSig { kind, live, facts });
snap_struct!(ExitSite {
    word,
    sig,
    id,
    unit_pc,
    fact
});
snap_struct!(ExitTable { sigs, sites });
snap_struct!(Relocation {
    offset,
    kind,
    namespace,
    key,
    addend
});
snap_struct!(RelocatableCode { code, relocations });
snap_struct!(ShapeRecipe {
    prototype,
    constructor,
    fields
});
snap_struct!(BaseImage {
    code,
    pc_offsets,
    generic,
    scratch
});
snap_struct!(LaneImage {
    code,
    fault_poll,
    exits
});
snap_struct!(AotFunction { id, base, lane });
snap_struct!(WasmRows {
    memory_slot,
    functions
});
snap_struct!(AotRegexp { key, code });
