//! Buffer constructors share a realm binding and publish each descriptor in key order.

use super::*;
use Member::{Getter, Method};

#[derive(Clone, Copy)]
enum Member {
    Method(&'static str, Native),
    Getter(&'static str, Native),
}

struct BufferFamily {
    name: &'static str,
    constructor: Native,
    statics: &'static [(&'static str, Native)],
    prototype: &'static [Member],
}

const ARRAY: BufferFamily = BufferFamily {
    name: "ArrayBuffer",
    constructor: Native::ArrayBuffer,
    statics: &[("isView", Native::ArrayBufferIsView)],
    prototype: &[
        Getter("byteLength", Native::ArrayBufferByteLengthGetter),
        Method("slice", Native::ArrayBufferSlice),
        Getter("maxByteLength", Native::ArrayBufferMaxByteLengthGetter),
        Getter("resizable", Native::ArrayBufferResizableGetter),
        Method("resize", Native::ArrayBufferResize),
        Method("transfer", Native::ArrayBufferTransfer),
        Method("transferToFixedLength", Native::ArrayBufferTransferToFixedLength),
        Getter("detached", Native::ArrayBufferDetachedGetter),
        Getter("immutable", Native::ArrayBufferImmutableGetter),
        Method("transferToImmutable", Native::ArrayBufferTransferToImmutable),
        Method("sliceToImmutable", Native::ArrayBufferSliceToImmutable),
    ],
};

const SHARED: BufferFamily = BufferFamily {
    name: "SharedArrayBuffer",
    constructor: Native::SharedArrayBuffer,
    statics: &[],
    prototype: &[
        Getter("byteLength", Native::SharedArrayBufferByteLengthGetter),
        Method("slice", Native::SharedArrayBufferSlice),
        Getter("maxByteLength", Native::SharedArrayBufferMaxByteLengthGetter),
        Getter("growable", Native::SharedArrayBufferGrowableGetter),
        Method("grow", Native::SharedArrayBufferGrow),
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
        let (_, constructor) = self.prepare_native_method(family.name, family.constructor, binding)?;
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
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            self.install_builtin_to_string_tag(prototype, tag)?;
        }
        self.install_species(constructor, |vm| {
            vm.native_in(Native::ArrayBufferSpecies, Value::NULL, Some(global))
        })
    }
}
