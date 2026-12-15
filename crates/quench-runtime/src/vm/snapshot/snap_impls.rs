//! How the VM's identity types are written to and read from a snapshot.
use super::*;
use crate::bytecode::{Atom, Register};
use quench_rows::{ShapeId, SlotIndex};

mod shape_records;
pub(super) use shape_records::{SHAPE_RECORD, shape_of_record, shape_record};

impl Snap for Native {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

impl Snap for WellKnownSymbols {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.0.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self(Snap::unsnap(reader)?))
    }
}

impl Snap for ShapeId {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

impl Snap for SlotIndex {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.word());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_word(reader.u32()?))
    }
}

impl Snap for ProgramId {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

impl Snap for Atom {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

impl Snap for Register {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u16(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u16()?))
    }
}

impl Snap for JsString {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

/// `PropertyKey` tags, in declaration order.
mod property_key_tag {
    pub(super) const STRING: u8 = 0;
    pub(super) const SYMBOL: u8 = 1;
    pub(super) const PRIVATE: u8 = 2;
}

impl Snap for property_key::PropertyKey {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        match *self {
            Self::String(atom) => {
                writer.u8(property_key_tag::STRING);
                writer.u32(atom.raw());
            }
            Self::Symbol(symbol) => {
                writer.u8(property_key_tag::SYMBOL);
                writer.value(symbol);
            }
            Self::Private(home, atom) => {
                writer.u8(property_key_tag::PRIVATE);
                writer.value(home);
                writer.u32(atom.raw());
            }
        }
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            property_key_tag::STRING => Self::String(Atom::from_raw(reader.u32()?)),
            property_key_tag::SYMBOL => Self::Symbol(reader.value()?),
            property_key_tag::PRIVATE => {
                Self::Private(reader.value()?, Atom::from_raw(reader.u32()?))
            }
            _ => return Err(SnapshotError("invalid snapshot property key".into())),
        })
    }
}

crate::snapshot::snap_struct!(PropertyAttributes { [writable, enumerable, configurable, accessor]; getter, setter });
crate::snapshot::snap_struct!(ShapeAttributes { [writable, enumerable, configurable, accessor]; accessors });
crate::snapshot::snap_struct!(DataAttributes { [writable, enumerable, configurable]; });
crate::snapshot::snap_struct!(ArgumentsObjectTemplate {
    anchor,
    length_slot,
    callee_slot,
    iterator_slot
});
crate::snapshot::snap_struct!(IteratorRealmPrototypes {
    helper,
    wrapper,
    generator,
    async_generator
});
crate::snapshot::snap_struct!(ErrorRealmIntrinsics {
    host_formatter,
    constructor,
    stack_getter,
    stack_setter,
    call_site_constructor,
    call_site_prototype,
});
crate::snapshot::snap_struct!(PrivateHomeKey {
    environment,
    program,
    function,
    name
});
crate::snapshot::snap_struct!(RuntimeAtoms {
    lexical_this,
    new_target,
    regexp_exec,
    regexp_flags,
    last_index,
    regexp_flag_accessors,
    then,
    constructor,
    value_of,
    to_string,
    next,
    name,
    empty,
    value,
    done,
    iterator_return,
    writable,
    enumerable,
    configurable,
    get,
    set,
    bound_target,
    bound_this,
    bound_args,
    copy_within,
    proxy_traps,
});
impl Snap for IntlRealmIntrinsics {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.0.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self(Snap::unsnap(reader)?))
    }
}

crate::snapshot::snap_struct!(RealmIntrinsics {
    arguments_objects,
    iterator_prototypes,
    builtin_prototypes,
    function_constructors,
    promise_constructors,
    error_intrinsics,
    regexp_intrinsics,
    intl,
});

crate::snapshot::snapshot_enum!(dictionary_trigger: DictionaryTrigger {
    PropertyCount, DeletionPattern, PrototypeUse, ModuleNamespace,
});

impl Snap for DictionaryTrigger {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        dictionary_trigger::write(writer, *self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        dictionary_trigger::read(reader)
    }
}

