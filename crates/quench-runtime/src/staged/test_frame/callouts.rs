//! The property, element and call callouts of `TestFrame`, each answered as its `Hooks` say.

use super::*;
use crate::bytecode::Atom;
use crate::staged::element_rows::ElementView;
use crate::staged::plan::WordList;
use crate::staged::property::Owner;
use crate::staged::test_words::ANSWER;
use crate::staged::{Entered, Invocation, RegisterList, Room, Shaped};

impl<'p, F: Copy> PropertyFrame<Concrete<Arenas>> for TestFrame<'p, F> {
    type Plans = Option<&'p SitePlans>;

    fn plans(&self) -> Self::Plans {
        self.plan_reads.set(self.plan_reads.get() + 1);
        self.plans
    }

    fn value_fact(&self, _register: Register) -> Type {
        self.hooks.value_type.unwrap_or(Type::ANY)
    }

    fn proven_shape(&mut self, _stage: &mut Concrete<Arenas>, _owner: Owner) -> Option<ShapeId> {
        self.hooks.proven
    }

    fn prove_shape(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _owner: Owner,
        (shape, _): (ShapeId, Shaped<u64>),
        _direct: bool,
    ) {
        self.proved.push(shape);
    }

    fn field_get_host(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _object: u64,
        _atom: Atom,
        _site: u16,
        _miss: (),
    ) -> Option<u64> {
        self.host_call("field_get_host").then_some(ANSWER)
    }

    fn field_add(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _object: u64,
        _atom: Atom,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.host_call("field_add").then_some(())
    }

    fn field_store_host(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _object: u64,
        _atom: Atom,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.host_call("field_store_host").then_some(())
    }

    fn field_store_bound(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _owner: Owner,
        _object: u64,
        (_atom, _site): (Atom, u16),
        _value: (u64, Type),
        _miss: (),
    ) -> Option<()> {
        self.host_call("field_store_bound").then_some(())
    }

    fn entry_slot_store(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _site: u16,
        _value: u64,
        _miss: (),
    ) -> Option<()> {
        self.host_call("entry_slot_store").then_some(())
    }

    fn delete_property(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: u64,
        _key: u64,
        strict: bool,
        _miss: (),
    ) -> Option<(u64, F)> {
        let name = if strict { "delete_strict" } else { "delete" };
        self.host_call(name).then_some((ANSWER, self.hooks.fact))
    }

    fn index_get_host(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: u64,
        _key: u64,
        _miss: (),
    ) -> Option<u64> {
        self.host_call("index_get_host").then_some(ANSWER)
    }

    fn hoisted(&mut self, _stage: &mut Concrete<Arenas>, _lookup: FieldLookup) -> Option<u64> {
        self.hooks.field
    }
}

impl<'p, F: Copy> ElementFrame<Concrete<Arenas>> for TestFrame<'p, F> {
    fn rests_on_ordinary(&self) -> bool {
        self.hooks.chain.is_some()
    }

    fn kept_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: u64,
        _writable: bool,
    ) -> Option<ElementView<u64>> {
        self.hooks.typed_view.map(ElementView::Typed)
    }

    fn proved_view(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: (Register, u64),
        _writable: bool,
    ) -> Option<DenseView<u64>> {
        self.hooks.span
    }

    fn array_records(&mut self, _stage: &mut Concrete<Arenas>) -> Option<()> {
        (self.hooks.records && self.hooks.span.is_none()).then_some(())
    }

    fn addition_records(&mut self, _stage: &mut Concrete<Arenas>) -> Option<()> {
        self.hooks.records.then_some(())
    }

    fn index_free_chain(&mut self, _stage: &mut Concrete<Arenas>) -> Option<u64> {
        self.hooks.chain
    }

    fn array_store_gate(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _base: u64,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        if !self.hooks.store_gate {
            return None;
        }
        self.log.push("gate");
        (!Value::from_bits(value).is_heap()).then_some(())
    }
}

impl<'p, F: Copy, A: Copy> CallFrame<Concrete<A>> for TestFrame<'p, F> {
    fn call_entry(&self, _site: &Invocation) -> CallEntry {
        self.hooks.entry.unwrap_or(CallEntry::Helper)
    }

    fn call_registers(&mut self, _stage: &mut Concrete<A>) -> Option<u64> {
        self.hooks.calls.then(|| self.registers.as_ptr() as u64)
    }

    fn call_list(&self, list: RegisterList) -> Option<&[Register]> {
        self.hooks
            .call_records
            .as_deref()
            .map(|records| list.registers(records))
    }

    fn call_constants(&self, list: WordList) -> Option<&[u64]> {
        self.hooks
            .calls
            .then(|| list.words(&self.hooks.constants))
    }

    fn call_link(&mut self, _stage: &mut Concrete<A>, _miss: ()) -> Option<()> {
        if !self.hooks.calls {
            return None;
        }
        self.linked = true;
        Some(())
    }

    fn call_native(
        &mut self,
        _stage: &mut Concrete<A>,
        native: NativeId,
        this: u64,
        (arguments, count): (u64, u16),
        _miss: (),
    ) -> Option<Entered<u64, ()>> {
        if !self.hooks.calls {
            return None;
        }
        // SAFETY: the arguments are `count` words of this frame's own registers or stack.
        let passed =
            unsafe { std::slice::from_raw_parts(arguments as *const u64, usize::from(count)) }
                .to_vec();
        self.natives.push((native, this, passed));
        Some(Entered {
            status: u64::from(self.hooks.native_status.unwrap_or(RETURNED)),
            word: Value::integer(55).to_bits(),
            unfinished: (),
        })
    }

    fn call_result(&mut self, _stage: &mut Concrete<A>, _site: &Invocation, value: u64) -> Option<()> {
        self.hooks.calls.then(|| self.settled = Some(value))
    }

    fn call_method(
        &mut self,
        _stage: &mut Concrete<A>,
        receiver: u64,
        atom: Atom,
        site: u32,
        _miss: (),
    ) -> Option<u64> {
        if !self.hooks.calls {
            return None;
        }
        self.loaded = Some((receiver, atom.raw(), site));
        self.hooks.method
    }

    fn call_receiver(&mut self, _stage: &mut Concrete<A>, _constructor: u64) -> Option<u64> {
        self.hooks.calls.then(|| Value::integer(77).to_bits())
    }

    fn call_room(&mut self, _stage: &mut Concrete<A>, _miss: ()) -> Option<Room<u64>> {
        if !self.hooks.calls {
            return None;
        }
        let top = self.stack.as_mut_ptr() as u64;
        Some(Room {
            cell: 0,
            top,
            next: top,
            shadow: 0,
        })
    }

    fn call_enter(
        &mut self,
        _stage: &mut Concrete<A>,
        this: u64,
        _room: Room<u64>,
    ) -> Option<Entered<u64, ()>> {
        if !self.hooks.calls {
            return None;
        }
        self.entered = self.stack[..3].to_vec();
        Some(Entered {
            status: u64::from(RETURNED),
            word: this,
            unfinished: (),
        })
    }

    fn call_settle(
        &mut self,
        _stage: &mut Concrete<A>,
        _site: &Invocation,
        _entered: Entered<u64, ()>,
        _room: Room<u64>,
        value: u64,
    ) -> Option<()> {
        self.hooks.calls.then(|| self.settled = Some(value))
    }

    fn call_helper(
        &mut self,
        _stage: &mut Concrete<A>,
        _site: &Invocation,
        direct: Option<u64>,
    ) -> Option<u64> {
        match direct {
            Some(word) => Some(word),
            None if self.hooks.calls => {
                self.helper = Some(1);
                Some(0)
            }
            None => None,
        }
    }
}
