//! Array and literal construction, prototype-free property reads and length reads.

use super::*;

impl Vm {
    /// A fresh array of the active realm holding `length` holes: `MakeArray`'s result.
    /// Its holes are defined next (`define_literal_element`), so no young run holds them.
    #[inline]
    pub fn hole_array(&mut self, length: usize) -> Value {
        self.hole_array_with_origin(length, false)
    }

    pub fn hole_array_with_origin(&mut self, length: usize, one_based: bool) -> Value {
        if one_based {
            if length <= crate::staged::object_encoding::INLINE_PROPERTY_COUNT {
                let slots =
                    [Value::DELETED; crate::staged::object_encoding::INLINE_PROPERTY_COUNT];
                return self
                    .heap
                    .alloc_fresh_inline_array(Value::NULL, slots, true)
                    .expect("DELETED fits narrow inline slots");
            }
            let elements =
                crate::heap::ArrayElements::holes_one_based(&mut self.heap.element_arena, length);
            return self.heap.alloc_fresh_array(Value::NULL, elements);
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        // `new Array(n)` starts double where backings take the kind (`double_elements`): a
        // numeric program then stores and loads raw doubles. Holes read `undefined` still,
        // and a value that is no Number widens the backing once (`make_mut`).
        let elements =
            crate::heap::ArrayElements::double_holes(&mut self.heap.element_arena, length);
        self.heap.alloc_fresh_array(prototype, elements)
    }

    /// `MakeArray`'s result (`Allocation::Array`): `hole_array`, or, for an empty literal whose
    /// binding a TypeScript annotation declares an array of Numbers (`numbers`), an array whose
    /// backing starts double (`ArrayElements::double_with_room`): its Numbers append unboxed
    /// from the first, with no int32 backing to convert later.
    #[inline]
    pub fn make_array(&mut self, length: usize, numbers: bool) -> Value {
        self.make_array_with_origin(length, numbers, false)
    }

    pub fn make_array_with_origin(
        &mut self,
        length: usize,
        numbers: bool,
        one_based: bool,
    ) -> Value {
        if !numbers || length != 0 {
            return self.hole_array_with_origin(length, one_based);
        }
        if one_based {
            return self.hole_array_with_origin(0, true);
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        let elements =
            crate::heap::ArrayElements::double_with_room_origin(&mut self.heap.element_arena, false);
        self.heap.alloc_fresh_array(prototype, elements)
    }

    /// An array literal of `length` elements, each the value `element` gives for its index:
    /// `hole_array` with each hole's definition (`define_literal_element`) made at once.
    #[inline]
    pub fn literal_array(&mut self, length: usize, element: impl FnMut(usize) -> Value) -> Value {
        self.literal_array_with_origin(length, false, element)
    }

    pub fn literal_array_with_origin(
        &mut self,
        length: usize,
        one_based: bool,
        mut element: impl FnMut(usize) -> Value,
    ) -> Value {
        if one_based {
            const INLINE_CAP: usize = crate::staged::object_encoding::INLINE_PROPERTY_COUNT;
            if length <= INLINE_CAP {
                let mut slots = [Value::DELETED; INLINE_CAP];
                for (index, slot) in slots.iter_mut().take(length).enumerate() {
                    let value = element(index);
                    *slot = if value.is_undefined() {
                        Value::DELETED
                    } else {
                        value
                    };
                }
                if let Some(array) = self.heap.alloc_fresh_inline_array(Value::NULL, slots, true) {
                    return array;
                }
                let elements = crate::heap::ArrayElements::from_fn_one_based(
                    &mut self.heap.element_arena,
                    length,
                    |index| slots[index],
                );
                return self.heap.alloc_fresh_array(Value::NULL, elements);
            }
            let elements = crate::heap::ArrayElements::from_fn_one_based(
                &mut self.heap.element_arena,
                length,
                |index| {
                    let value = element(index);
                    if value.is_undefined() {
                        Value::DELETED
                    } else {
                        value
                    }
                },
            );
            return self.heap.alloc_fresh_array(Value::NULL, elements);
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        self.heap.alloc_literal_array(prototype, length, element)
    }

    #[inline(always)]
    pub fn object_pair(
        &mut self,
        program: &ResidualProgram,
        site: usize,
        first: Value,
        second: Value,
    ) -> Value {
        let shape = self.object_site_shape(program, site);
        self.heap
            .alloc_object_pair(self.proto.object, shape, first, second)
    }
    #[inline(always)]
    pub fn object_site_shape(&mut self, program: &ResidualProgram, site: usize) -> u32 {
        self.object_site_header(program, site).shape()
    }

    /// The run header of an ordinary object of literal `site`'s shape (`InlineObjectHeader::of_run`),
    /// derived with the shape once per site, so an allocation interns no layout.
    #[inline]
    pub fn object_site_header(
        &mut self,
        program: &ResidualProgram,
        site: usize,
    ) -> crate::heap::InlineObjectHeader {
        if self.specialized && program.specialized {
            let header = self.shape.object.get(self.object_cache_index(site));
            if !header.is_empty() {
                return header;
            }
        }
        self.derive_object_site_header(program, site)
    }

    /// A nested literal of constants built from its template (`LiteralStep`). No guest code
    /// and no collection runs while it is built, so the values on the build stack need no
    /// roots; each container is made as `MakeObjectLiteral` and `MakeConstArray` make one.
    pub fn literal_template(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
        template: usize,
    ) -> Result<Value, JsError> {
        let program_id = self.frames[frame].program;
        let steps = &program.literal_templates[template];
        let mut values: Vec<Value> = Vec::new();
        for step in steps.iter().copied() {
            let value = match step {
                crate::bytecode::LiteralStep::Constant(index) => self
                    .programs
                    .constant(program_id, index as usize)
                    .ok_or_else(|| {
                        JsError::validation("literal constant is outside program".into())
                    })?,
                crate::bytecode::LiteralStep::Int(value) => Value::integer(value),
                crate::bytecode::LiteralStep::Array(count) => {
                    self.template_array_step(&mut values, count as usize)
                }
                crate::bytecode::LiteralStep::Object(site) => {
                    self.template_object_step(program, &mut values, site as usize)
                }
                crate::bytecode::LiteralStep::Json(start) => {
                    let text = program.data_literal_text(start).ok_or_else(|| {
                        JsError::validation("data literal is outside the program's source".into())
                    })?;
                    self.json_literal(text)?
                }
            };
            values.push(value);
        }
        Ok(values
            .pop()
            .expect("a validated template leaves its literal"))
    }

    /// The array a `LiteralStep::Array` step makes of the last `count` values on the build stack,
    /// which it takes off the stack.
    fn template_array_step(&mut self, values: &mut Vec<Value>, count: usize) -> Value {
        let elements = values.split_off(values.len() - count);
        self.heap.alloc_new_array(
            Self::empty_object(self.array_prototype_for_realm(self.realm.globals)),
            elements,
        )
    }

    /// The object a `LiteralStep::Object` step makes of the site's last values on the build stack,
    /// which it takes off the stack.
    fn template_object_step(
        &mut self,
        program: &ResidualProgram,
        values: &mut Vec<Value>,
        site: usize,
    ) -> Value {
        let shape = self.object_site_shape(program, site);
        let count = program.object_sites[site].atoms.len();
        let start = values.len() - count;
        let object =
            self.heap
                .alloc_object_with_properties(self.proto.object, shape, &values[start..]);
        values.truncate(start);
        object
    }

    /// Walks a literal site's transitions from the empty shape, recording the result when
    /// shape caches are active.
    #[inline(never)]
    fn derive_object_site_header(
        &mut self,
        program: &ResidualProgram,
        site: usize,
    ) -> crate::heap::InlineObjectHeader {
        let shape = self.literal_shape(&program.object_sites[site].atoms);
        let (extras, elements) = self.heap.arenas_mut();
        let header =
            crate::heap::InlineObjectHeader::of_run(self.proto.object, shape, extras, elements);
        if self.specialized && program.specialized {
            let cache_site = self.object_cache_index(site);
            self.shape.object.set(cache_site, header);
        }
        header
    }
    /// The shape an empty object reaches by adding `atoms` as data properties in order: the
    /// transitions an object literal with those keys walks.
    pub(in crate::vm) fn literal_shape(&mut self, atoms: &[Atom]) -> u32 {
        atoms.iter().fold(EMPTY_SHAPE, |shape, atom| {
            self.transition_shape(shape, *atom)
        })
    }
    /// A user function's own data `length`, as its closure's shape holds it: `None` for a
    /// native or bound function, whose `length` other paths answer, a shape with getter slots
    /// or an object with side descriptors (which may make it an accessor), and a deleted
    /// `length` (`Function.prototype`'s answers then).
    pub fn plain_function_length(&self, value: Value) -> Option<Value> {
        if !matches!(
            self.heap.function(value),
            Some(record) if matches!(record.kind(), FunctionKind::User(..))
        ) {
            return None;
        }
        let object = self.object_data(value)?;
        if object.has_side_descriptors(&self.heap.extras_arena)
            || self.shapes[object.shape() as usize].facts.slot_getters()
        {
            return None;
        }
        let slot = self.shape_slot(object.shape(), self.atom.length)?;
        self.heap
            .property_get(object, slot)
            .filter(|value| !self.is_accessor_pair(object.shape(), *value))
    }

    pub fn own_property(&self, object: Value, atom: Atom) -> Option<Value> {
        if atom == self.atom.length
            && let Some(length) = self.own_array_length(object)
        {
            return Some(Value::length(length));
        }
        let object = self.object_data(object)?;
        let slot = self.shape_slot(object.shape(), atom)?;
        self.slot_data_value(object, slot)
    }

    /// `own_property` of `atom` on `object` given its shape `slot` (`own_shape_slot`), so a walk
    /// that already resolved the slot does not resolve it again. An array's length is answered
    /// before the shape, as in `own_property`.
    pub(in crate::vm) fn own_property_at(
        &self,
        object: Value,
        atom: Atom,
        slot: Option<usize>,
    ) -> Option<Value> {
        if atom == self.atom.length
            && let Some(length) = self.own_array_length(object)
        {
            return Some(Value::length(length));
        }
        let object = self.object_data(object)?;
        self.slot_data_value(object, slot?)
    }
    /// The target and handler of a Proxy, copied out so callers need not clone its cell.
    #[inline]
    pub fn proxy_parts(&self, value: Value) -> Option<(Value, Value)> {
        match self.heap.get(value)? {
            Cell::Proxy {
                target, handler, ..
            } => Some((*target, *handler)),
            _ => None,
        }
    }
    #[inline]
    pub fn object_data(&self, value: Value) -> Option<&Object> {
        self.heap.object(value)
    }
    #[inline]
    pub fn is_object_like(&self, value: Value) -> bool {
        self.heap.object(value).is_some()
            || matches!(self.heap.get(value), Some(Cell::Error(_)))
            || self.is_wasm_gc_object(value)
    }
    #[inline(always)]
    pub fn get_field_cached(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Result<Value, JsError> {
        self.prepare_named_function_info_lookup(object, atom);
        // An array's own `length` answers before the cache ladder: no shape or holder entry
        // can shadow that data property, so the ladder would only find the same value.
        if let Some(length) = self.array_length_field(object, atom) {
            return Ok(length);
        }
        let probe = self.cached_field_hit(p, object, site);
        match probe {
            FieldCacheProbe::Hit(value) => Ok(value),
            FieldCacheProbe::OrdinaryMiss => {
                self.get_field_polymorphic(p, object, atom, site, object.heap_reference())
            }
            FieldCacheProbe::Ineligible => {
                self.get_field_uncached(p, object, atom, site, object.heap_reference())
            }
        }
    }

    /// `array.length`: an array's own `length` is a data property no definition can turn
    /// into an accessor or hide, so reading it needs no lookup.
    #[inline(always)]
    pub fn array_length_field(&self, object: Value, atom: Atom) -> Option<Value> {
        if atom != self.atom.length {
            return None;
        }
        // The staged row answers a direct array without extras; any other (an arguments object,
        // sparse elements, a length past int32) is `own_array_length`'s.
        self.heap
            .array_record_base()
            .and_then(|records| crate::staged::elements::concrete_array_length(records, object))
            .or_else(|| self.own_array_length(object).map(Value::length))
    }

    /// The `length` of an array, from the staged row (`staged::elements::array_length`) over a
    /// direct array without extras; any other array is `own_array_length`'s.
    #[inline(always)]
    pub fn array_length_value(&self, object: Value) -> Option<Value> {
        // The row inline, the other forms out of line, so the hit is a straight line.
        if let Some(length) = self
            .heap
            .array_record_base()
            .and_then(|records| crate::staged::elements::concrete_array_length(records, object))
        {
            return Some(length);
        }
        self.array_length_general(object)
    }

    #[inline(never)]
    fn array_length_general(&self, object: Value) -> Option<Value> {
        self.own_array_length(object).map(Value::length)
    }

    /// The `length` of a direct string, from the staged row over its record (`staged::strings`);
    /// the rows' other forms (a rope, a slice, a length past int32) are read through the string.
    #[inline(always)]
    pub fn string_length_value(&self, object: Value) -> Option<Value> {
        // The row inline, the other forms out of line, so the hit is a straight line.
        if let Some(length) = self.heap.string_bases().and_then(|bases| {
            crate::staged::string_length::concrete_string_length(bases, object)
        }) {
            return Some(length);
        }
        self.string_length_general(object)
    }

    #[inline(never)]
    fn string_length_general(&self, object: Value) -> Option<Value> {
        self.heap
            .string(object)
            .map(|text| Value::length(text.len()))
    }

    /// The `length` of a direct array or string, from the one staged row over both record
    /// tables (`staged::string_length::length_of`); any other form is the general read's.
    #[inline(always)]
    pub fn direct_array_or_string_length(&self, object: Value) -> Option<Value> {
        let (arrays, strings) = (
            self.heap.array_record_base()?,
            self.heap.string_bases()?,
        );
        crate::staged::string_length::concrete_length_of(arrays, strings, object)
    }
}
