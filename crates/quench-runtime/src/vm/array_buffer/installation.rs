//! Buffer constructors share a realm binding and publish each descriptor in key order.

use super::*;
use Member::{Getter, Method};

#[derive(Clone, Copy)]
enum Member {
    Method(Atom, Native),
    Getter(Atom, Native),
}

struct BufferFamily {
    name: Atom,
    constructor: Native,
    statics: &'static [(Atom, Native)],
    prototype: &'static [Member],
}

const ARRAY: BufferFamily = BufferFamily {
    name: crate::vm::static_atoms::static_atom!("ArrayBuffer"),
    constructor: Native::ArrayBuffer,
    statics: &[(crate::vm::static_atoms::static_atom!("isView"), Native::ArrayBufferIsView)],
    prototype: &[
        Getter(crate::vm::static_atoms::static_atom!("byteLength"), Native::ArrayBufferByteLengthGetter),
        Method(crate::vm::static_atoms::static_atom!("slice"), Native::ArrayBufferSlice),
        Getter(crate::vm::static_atoms::static_atom!("maxByteLength"), Native::ArrayBufferMaxByteLengthGetter),
        Getter(crate::vm::static_atoms::static_atom!("resizable"), Native::ArrayBufferResizableGetter),
        Method(crate::vm::static_atoms::static_atom!("resize"), Native::ArrayBufferResize),
        Method(crate::vm::static_atoms::static_atom!("transfer"), Native::ArrayBufferTransfer),
        Method(crate::vm::static_atoms::static_atom!("transferToFixedLength"), Native::ArrayBufferTransferToFixedLength),
        Getter(crate::vm::static_atoms::static_atom!("detached"), Native::ArrayBufferDetachedGetter),
        Getter(crate::vm::static_atoms::static_atom!("immutable"), Native::ArrayBufferImmutableGetter),
        Method(crate::vm::static_atoms::static_atom!("transferToImmutable"), Native::ArrayBufferTransferToImmutable),
        Method(crate::vm::static_atoms::static_atom!("sliceToImmutable"), Native::ArrayBufferSliceToImmutable),
    ],
};

const SHARED: BufferFamily = BufferFamily {
    name: crate::vm::static_atoms::static_atom!("SharedArrayBuffer"),
    constructor: Native::SharedArrayBuffer,
    statics: &[],
    prototype: &[
        Getter(crate::vm::static_atoms::static_atom!("byteLength"), Native::SharedArrayBufferByteLengthGetter),
        Method(crate::vm::static_atoms::static_atom!("slice"), Native::SharedArrayBufferSlice),
        Getter(crate::vm::static_atoms::static_atom!("maxByteLength"), Native::SharedArrayBufferMaxByteLengthGetter),
        Getter(crate::vm::static_atoms::static_atom!("growable"), Native::SharedArrayBufferGrowableGetter),
        Method(crate::vm::static_atoms::static_atom!("grow"), Native::SharedArrayBufferGrow),
    ],
};

impl Vm {
    pub(in crate::vm) fn install_array_buffer(&mut self) -> Result<(), JsError> {
        let global = self.realm.globals;
        let parent = self.proto.object;
        self.proto.array_buffer = self.install_array_buffer_for_realm(global, parent)?;
        self.proto.shared_array_buffer = self.install_shared_array_buffer_for_realm(global, parent)?;
        Ok(())
    }

    pub(in crate::vm) fn install_array_buffer_for_realm(
        &mut self,
        global: Value,
        parent: Value,
    ) -> Result<Value, JsError> {
        self.install_buffer(&ARRAY, global, parent)
    }

    pub(in crate::vm) fn install_shared_array_buffer_for_realm(
        &mut self,
        global: Value,
        parent: Value,
    ) -> Result<Value, JsError> {
        self.install_buffer(&SHARED, global, parent)
    }

    fn install_buffer(
        &mut self,
        family: &BufferFamily,
        global: Value,
        parent: Value,
    ) -> Result<Value, JsError> {
        let binding = (global != self.realm.globals).then_some((Value::NULL, global));
        let constructor = self.prepare_native_method(family.name, family.constructor, binding)?;
        let prototype = self.heap.alloc_object(Self::empty_object(parent));
        self.realm.intrinsics.builtin_prototypes.insert((global, family.constructor), prototype);
        self.link_frozen_constructor(constructor, prototype)?;
        for &(name, native) in family.statics {
            self.install_native_method(constructor, name, native, binding)?;
        }
        for &member in family.prototype {
            match member {
                Method(name, native) => self.install_native_method(prototype, name, native, binding)?,
                Getter(name, native) => self.install_native_getter(prototype, name, native, binding)?,
            }
        }
        self.install_buffer_species(constructor, prototype, global, family.name)?;
        self.set_builtin_value_named(global, family.name, constructor)?;
        Ok(prototype)
    }

    pub(in crate::vm) fn install_array_buffer_species(&mut self) -> Result<(), JsError> {
        for (family, prototype) in [
            (&ARRAY, self.proto.array_buffer),
            (&SHARED, self.proto.shared_array_buffer),
        ] {
            let constructor = self.native_value(family.constructor);
            self.install_buffer_species(constructor, prototype, self.realm.globals, family.name)?;
        }
        Ok(())
    }

    fn install_buffer_species(
        &mut self,
        constructor: Value,
        prototype: Value,
        global: Value,
        tag: Atom,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            self.install_builtin_to_string_tag(prototype, crate::vm::static_atoms::name_text(tag))?;
        }
        self.install_species(constructor, |vm| {
            vm.native_in(Native::ArrayBufferSpecies, Value::NULL, Some(global))
        })
    }
}
