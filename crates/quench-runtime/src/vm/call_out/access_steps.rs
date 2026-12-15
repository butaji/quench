//! The property access steps a frame makes in place: the named and indexed reads, and the named and keyed
//! stores.

use super::*;
use crate::staged::{Strict, Sloppy};

impl Vm {
    /// The named store `store` at `site` (`NumericFrame::field_store`): to the object register it names, else to
    /// the running frame's `this`, strict where the store says so (no function's strictness).
    pub(in crate::vm) fn named_store(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        store: NamedStore,
    ) -> Result<(), JsError> {
        let value = self.owner_register(site.owner, store.value.raw());
        let object = match store.object {
            Some(object) => self.owner_register(site.owner, object.raw()),
            None => {
                let frame = self
                    .owner_frame(site.owner)
                    .expect("a store to this names its frame");
                self.checked_this_binding(p, frame)?
            }
        };
        match store.strict {
            true => self.set_field_cached::<Strict>(p, object, store.atom, value, store.site),
            false => self.set_field_cached::<Sloppy>(p, object, store.atom, value, store.site),
        }
    }

    /// The keyed store `store` at `site` (`NumericFrame::element_store`), strict where the store or the function is.
    pub(in crate::vm) fn keyed_store(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        store: KeyedStore,
    ) -> Result<(), JsError> {
        let [object, index, value] = [store.object, store.index, store.value]
            .map(|register| self.owner_register(site.owner, register.raw()));
        let strict = store.strict || p.function(site.function as usize).strict;
        match strict {
            true => self.set_index_mode::<Strict>(p, object, index, value),
            false => self.set_index_mode::<Sloppy>(p, object, index, value),
        }
    }

    /// The named read `lookup` of frame `frame` at resume PC `pc`: a nested chain's value, or the atom's value
    /// through its base. Where `destination` names the register the read writes and `allow_inline_calls` holds,
    /// a cached getter takes the staged getter row (`Vm::getter_read`), which may push it.
    pub(in crate::vm) fn load_field_step(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        pc: usize,
        lookup: FieldLookup,
        destination: Option<Register>,
        allow_inline_calls: bool,
    ) -> Result<Loaded, JsError> {
        let (atom, base, cache_site) = match lookup {
            FieldLookup::Site(site) => {
                return self.resolve_field(p, frame, site).map(Loaded::Value);
            }
            FieldLookup::Atom {
                atom,
                base,
                cache_site,
            } => (atom, base, cache_site),
        };
        let base = self.resolve_field_base(p, frame, base)?;
        // A read fused with its frame's return pushes the getter as a call whose completion returns from the frame
        // (`PendingGeneralCall::returns`); a getter is no tail call, so a strict frame pushes it too.
        if allow_inline_calls
            && let Some(destination) = destination
            && let Some(getter) =
                self.cached_field_getter(base, atom, self.field_cache_index(cache_site))
        {
            let read = getter_reads::GetterRead::Named { atom, cache_site };
            return self.getter_read(p, (frame, pc), getter, base, destination, read);
        }
        self.named_field_value(p, base, atom, cache_site)
            .map(Loaded::Value)
    }

    /// The value of the named read `base.atom`: a private field's element, else the ordinary [[Get]].
    pub(super) fn named_field_value(
        &mut self,
        p: &ResidualProgram,
        base: Value,
        atom: Atom,
        cache_site: u16,
    ) -> Result<Value, JsError> {
        // A private field reads straight from the object's private elements; methods, accessors and a missing
        // brand take the ordinary [[Get]].
        match self
            .is_private_name(atom)
            .then(|| self.private_field_value(p, base, atom))
            .flatten()
        {
            Some(value) => Ok(value),
            None => self.get_field_cached(p, base, atom, cache_site),
        }
    }

    /// `base[key]` at resume PC `pc` of frame `frame`: a proved symbol key's getter runs in place where
    /// `destination` and `allow_inline_calls` hold (`load_field_step`), else the VM's indexed read.
    pub(in crate::vm) fn load_element_step(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        pc: usize,
        (base, key): (Value, Value),
        destination: Option<Register>,
        allow_inline_calls: bool,
    ) -> Result<Loaded, JsError> {
        if allow_inline_calls
            && let Some(destination) = destination
            && let Some(getter) = self.proved_symbol_getter(base, key)
        {
            let read = getter_reads::GetterRead::Keyed(key);
            return self.getter_read(p, (frame, pc), getter, base, destination, read);
        }
        self.get_index(p, base, key).map(Loaded::Value)
    }
}
