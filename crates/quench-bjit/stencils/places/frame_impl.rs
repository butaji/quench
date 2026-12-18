//! The staged frame of a row's places: the `Frame` impl over the places (`places.rs` holds the representation rules).

use super::*;
use crate::layout::JS_STEP_FOR_IN_FLAGS;

impl<V: View> Frame<Concrete> for Places<V> {
    type Fact = Rep;
    type Control = ();

    #[inline(always)]
    fn fact(&self, register: Register) -> Rep {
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
                Rep::Int32 | Rep::Int64 => Some(Type::INT32),
                Rep::Float64 => Some(Type::NUMBER),
                Rep::Tagged => None,
            },
        }
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        match self.view.read_override(register) {
            Some(word) => word,
            None => by_place!(self, register, read_place(&self.s)),
        }
    }

    #[inline(always)]
    fn tagged(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        match self.view.tagged_override(register) {
            Some(word) => word,
            None if V::TAGGED_NUMBERS => by_place!(self, register, tagged_place_exact(&self.s)),
            None => by_place!(self, register, tagged_place(&self.s)),
        }
    }

    #[inline(always)]
    fn write(
        &mut self,
        _stage: &mut Concrete,
        register: Register,
        value: u64,
        fact: Rep,
    ) {
        if self.view.write_override(register, value) {
            return;
        }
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
            Rep::Tagged
        ));
    }
    /// A program constant as its tagged word (`Constant::value`, the runtime's `Value` bits): the staged rows read
    /// `void`'s `undefined` this way, where a Number row's constants are its places.
    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Rep) {
        (constant.value.to_bits(), Rep::Tagged)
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

    // The array operations' answers (`array_rows`).
    #[cfg(stencil_family = "array")]
    #[inline(always)]
    fn direct_array(&mut self, stage: &mut Concrete, source: Register) -> Option<()> {
        self.heap_direct_array(stage, source)
    }

    #[cfg(stencil_family = "array")]
    #[inline(always)]
    fn array_length(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, Rep)> {
        self.heap_array_length(stage, source)
    }

    #[cfg(stencil_family = "array")]
    #[inline(always)]
    fn typed_length(
        &mut self,
        stage: &mut Concrete,
        source: Register,
    ) -> Option<(u64, Rep)> {
        self.heap_typed_length(stage, source)
    }

    #[cfg(stencil_family = "array")]
    #[inline(always)]
    fn array_append(&mut self, stage: &mut Concrete, array: Register, value: u64) -> Option<()> {
        self.heap_array_append(stage, array, value)
    }

    /// The typeof string table at hole 2 (`places_names`).
    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn typeof_string(&mut self, stage: &mut Concrete, name: u64) -> Option<(u64, Rep)> {
        self.typeof_entry(stage, name)
    }

    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn capture_slot(
        &mut self,
        stage: &mut Concrete,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(u64, Rep)> {
        self.capture_read(stage, depth, slot, root)
    }

    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn store_capture(
        &mut self,
        stage: &mut Concrete,
        depth: u16,
        slot: u16,
        value: u64,
        _fact: Rep,
    ) -> Option<()> {
        self.capture_store(stage, depth, slot, value)
    }

    #[cfg(stencil_family = "control")]
    #[inline(always)]
    fn safepoint(&mut self, _stage: &mut Concrete, _proof: ()) -> Option<()> {
        self.poll_interrupt()
    }
    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn realm_globals(&mut self, _stage: &mut Concrete) -> Option<u64> {
        let vm = word_at(payload(&self.s), crate::layout::JS_STEP_VM) as usize;
        Some(word_at(vm, hole::<HOLE_A>()))
    }
    #[cfg(stencil_family = "control")]
    #[inline(always)]
    fn count_edge(&mut self, _stage: &mut Concrete) -> Option<()> {
        self.spend_budget()
    }
    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, Rep) {
        (
            if condition {
                crate::Value::TRUE
            } else {
                crate::Value::FALSE
            }
            .to_bits(),
            Rep::Tagged,
        )
    }

    /// The activation's local slot `slot`, where it has locals and the slot is inside them.
    #[inline(always)]
    fn load_local(
        &mut self,
        _stage: &mut Concrete,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(u64, Rep)> {
        let locals = local_slot(&self.s, slot)?;
        Some((word_at(locals, 0), Rep::Tagged))
    }

    /// The for-in valid-flag table the dispatch payload holds (the lane frame's `for_in_valid_flags`).
    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn for_in_valid_flags(&mut self, stage: &mut Concrete) -> Option<u64> {
        let payload = payload(&self.s);
        stage.bind_dispatch(payload);
        Some(word_at(payload, JS_STEP_FOR_IN_FLAGS))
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

impl<V: View> crate::staged::HostStepFrame<Concrete> for Places<V> {
    /// ForInNext's fast arm (`places_names`).
    #[cfg(stencil_family = "heap")]
    #[inline(always)]
    fn for_in_next(&mut self, stage: &mut Concrete, state: Register) -> Option<(u64, Rep)> {
        self.listed_next_key(stage, state)
    }
}

