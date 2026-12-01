//! The staged frame of a row's places: the `Frame` impl over the places (`places.rs` holds the representation rules).

use super::*;

impl Frame<Concrete> for Places {
    type Fact = Representation;
    type Control = ();

    #[inline(always)]
    fn fact(&self, register: Register) -> Representation {
        match register {
            LEFT => rep_of(self.a),
            RIGHT => rep_of(self.b),
            _ => rep_of(self.d),
        }
    }

    /// The type a register's place proves: an int32 place (`rep_of` Int32/Int64) an int32, a double place a Number; a tagged
    /// place proves nothing. The staged steps skip the tag tests this answers (`staged::numeric`, `staged::compare`).
    #[inline(always)]
    fn register_type(&self, register: Register) -> Option<crate::typed_ir::Type> {
        let place = match register {
            LEFT => self.a,
            RIGHT => self.b,
            DEST => self.d,
            _ => return None,
        };
        match place {
            CONST | IMM => None,
            _ => match rep_of(place) {
                Representation::Int32 | Representation::Int64 => Some(Type::INT32),
                Representation::Float64 => Some(Type::NUMBER),
                Representation::Tagged => None,
            },
        }
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        by_place!(self, register, read_place(&self.s))
    }

    #[inline(always)]
    fn tagged(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        by_place!(self, register, tagged_place(&self.s))
    }

    #[inline(always)]
    fn write(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        value: u64,
        fact: Representation,
    ) {
        self.refused |= !at_place!(self.d, |P| put::<P>(&mut self.s, value, fact));
    }

    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        context_word(self.s.frame, CONTEXT_THIS)
    }
    #[inline(always)]
    fn define_this(&mut self, _stage: &mut Concrete, _destination: Register, this: u64) {
        self.refused |= !at_place!(self.d, |P| put::<P>(
            &mut self.s,
            this,
            Representation::Tagged
        ));
    }
    /// A program constant as its tagged word (`Constant::value`, the runtime's `Value` bits): the staged rows read
    /// `void`'s `undefined` this way, where a Number row's constants are its places.
    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Representation) {
        (constant.value.to_bits(), Representation::Tagged)
    }
    #[inline(always)]
    fn truthiness(&mut self, _stage: &mut Concrete, register: Register) -> Option<bool> {
        by_place!(self, register, truthy(&self.s))
    }
    #[inline(always)]
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) {
        self.taken = condition;
    }
    fn jump(&mut self, _stage: &mut Concrete) {
        self.taken = true;
    }

    // The array operations' answers (`places_heap`).
    #[inline(always)]
    fn direct_array(&mut self, stage: &mut Concrete, source: Register) -> Option<()> {
        self.heap_direct_array(stage, source)
    }

    #[inline(always)]
    fn array_length(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, Representation)> {
        self.heap_array_length(stage, source)
    }

    #[inline(always)]
    fn typed_length(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, Representation)> {
        self.heap_typed_length(stage, source)
    }

    #[inline(always)]
    fn array_append(&mut self, stage: &mut Concrete, array: Register, value: u64) -> Option<()> {
        self.heap_array_append(stage, array, value)
    }

    /// ForInNext's fast arm (`places_names`).
    #[inline(always)]
    fn vm_step(
        &mut self,
        stage: &mut Concrete,
        operation: crate::staged::CallOut,
        _result: Option<Register>,
    ) -> Option<(u64, Representation)> {
        self.call_out_fast(stage, operation)
    }

    /// The typeof string table at hole 2 (`places_names`).
    #[inline(always)]
    fn typeof_string(&mut self, stage: &mut Concrete, name: u64) -> Option<(u64, Representation)> {
        self.typeof_entry(stage, name)
    }

    #[inline(always)]
    fn capture_slot(
        &mut self,
        stage: &mut Concrete,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Representation)> {
        self.capture_read(stage, depth, slot, root)
    }

    #[inline(always)]
    fn store_capture(
        &mut self,
        stage: &mut Concrete,
        depth: u16,
        slot: u16,
        value: u64,
    ) -> Option<()> {
        self.capture_store(stage, depth, slot, value)
    }

    #[inline(always)]
    fn environment(&mut self, _stage: &mut Concrete) -> Option<(u64, Representation)> {
        self.environment_storage()
    }

    #[inline(always)]
    fn environment_write(
        &mut self,
        stage: &mut Concrete,
        slot: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        self.environment_store(stage, slot, value, initialize)
    }

    /// A pending interrupt or due collection leaves the row (`numeric::interrupted`).
    #[inline(always)]
    fn safepoint(&mut self, _stage: &mut Concrete, _proof: ()) -> Option<()> {
        (!crate::numeric::interrupted(&self.s)).then_some(())
    }
    #[inline(always)]
    fn invalidation(&mut self, _stage: &mut Concrete) -> Option<u64> {
        Some(crate::places_guard::invalidation(&self.s))
    }
    #[inline(always)]
    fn realm_globals(&mut self, _stage: &mut Concrete) -> Option<u64> {
        Some(crate::places_guard::realm_globals(&self.s))
    }
    #[inline(always)]
    fn count_edge(&mut self, _stage: &mut Concrete) -> Option<()> {
        crate::places_guard::count_edge(&self.s).then_some(())
    }
    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, Representation) {
        (
            if condition {
                crate::Value::TRUE
            } else {
                crate::Value::FALSE
            }
            .to_bits(),
            Representation::Tagged,
        )
    }

    /// The activation's local slot `slot`, where it has locals and the slot is inside them.
    #[inline(always)]
    fn load_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Representation)> {
        let locals = local_slot(&self.s, slot)?;
        Some((word_at(locals, 0), Representation::Tagged))
    }

    /// The array and object record tables and the collection epoch the dispatch payload holds, where
    /// both tables are reserved (the lane frame's `heap_records`); `None` where one is absent.
    #[inline(always)]
    fn heap_records(&mut self, _stage: &mut Concrete) -> Option<(u64, u64, u64)> {
        let payload = payload(&self.s);
        let (arrays, objects) = (
            word_at(payload, JS_STEP_ARRAY_RECORD_BASE),
            word_at(payload, JS_STEP_OBJECT_RECORD_BASE),
        );
        (arrays != 0 && objects != 0).then(|| (arrays, objects, word_at(payload, JS_STEP_EPOCH)))
    }

    #[inline(always)]
    fn store_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        value: u64,
        _miss: Option<()>,
    ) -> bool {
        let Some(locals) = local_slot(&self.s, slot) else {
            return false;
        };
        // SAFETY: the slot is inside the activation's live local slots (`local_slot`).
        unsafe { (locals as *mut u64).write(value) };
        true
    }
}
