//! Linking a class to its heritage: the prototype chain of its prototype object and the parent of
//! its constructor, each null where the heritage is `null`.

use super::*;
use crate::bytecode::{Emit as _, Operations as _};

impl FunctionCompiler<'_, '_> {
    /// Links a class to its heritage: the prototype chain and the constructor's parent.
    pub(super) fn link_heritage(
        &mut self,
        base: Register,
        prototype: Register,
        class_value: Register,
    ) {
        let base_prototype = self.reg();
        let null = self.literal(Constant::Null);
        let is_null = self.emit_binary(
            BinaryOperator::StrictEquality as u32,
            Operand::register(base),
            Operand::register(null),
        );
        self.link_prototype_chain(base, prototype, base_prototype, null, is_null);
        self.link_constructor_parent(base, class_value, is_null);
    }

    /// Sets the prototype object's chain to the heritage's `prototype`, or to null for a `null` heritage.
    fn link_prototype_chain(
        &mut self,
        base: Register,
        prototype: Register,
        base_prototype: Register,
        null: Register,
        is_null: Register,
    ) {
        let get_constructor_prototype = self.emit(
            JUMP_IF_FALSE,
            is_null,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.emit(
            REGISTER_MOVE,
            base_prototype,
            null,
            Register::from_raw(0),
            0,
        );
        let skip_constructor_prototype = self.emit(
            JUMP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(get_constructor_prototype);
        let prototype_atom = self.owner.atom("prototype");
        let prototype_cache = self.owner.cache_site();
        self.get_field(base_prototype, base, prototype_cache, prototype_atom);
        self.patch(skip_constructor_prototype);
        self.set_prototype(prototype, base_prototype);
    }

    /// Sets the constructor's parent to the heritage, or to null for a `null` heritage.
    fn link_constructor_parent(
        &mut self,
        base: Register,
        class_value: Register,
        is_null: Register,
    ) {
        let set_constructor_parent = self.emit(
            JUMP_IF_FALSE,
            is_null,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let skip_constructor_parent = self.emit(
            JUMP,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.patch(set_constructor_parent);
        self.set_prototype(class_value, base);
        self.patch(skip_constructor_parent);
    }
}
