//! The property access steps of `call_out`: the named and indexed reads, the for-in key read, and
//! the named and keyed stores.

use super::*;

/// The value of a read with no destination: such a read inlines no getter.
fn unpushed(loaded: Loaded) -> Option<Value> {
    match loaded {
        Loaded::Value(value) => Some(value),
        Loaded::Pushed(_) => unreachable!("a read with no destination inlines no getter"),
    }
}

impl Vm {
    /// The frame reads of `call_out`: a named read by its lookup, and an indexed read of `first`
    /// by `operand`; neither takes a destination, so no getter runs in place.
    pub(super) fn frame_read_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        first: Option<Value>,
        operand: Value,
    ) -> Result<Option<Value>, JsError> {
        match operation {
            CallOut::LoadField { lookup } => {
                let frame = self
                    .owner_frame(site.owner)
                    .expect("a field read names its frame");
                self.load_field_step(p, frame, site.resume, lookup, None, false)
                    .map(unpushed)
            }
            CallOut::LoadElement { .. } => {
                let frame = self
                    .owner_frame(site.owner)
                    .expect("an element read names its frame");
                let base = first.expect("an element read names its base");
                self.load_element_step(p, frame, site.resume, (base, operand), None, false)
                    .map(unpushed)
            }
            _ => unreachable!("{operation:?} is no frame read step"),
        }
    }

    /// The read steps of `call_out`: an enumerated key's read, a getter accessor, and the next
    /// for-in key.
    pub(super) fn read_step(
        &mut self,
        p: &ResidualProgram,
        operation: CallOut,
        first: Option<Value>,
        operand: Value,
    ) -> Result<Option<Value>, JsError> {
        match operation {
            CallOut::EnumeratedGet { .. } => self
                .get_index(
                    p,
                    first.expect("an enumerated read names its base"),
                    operand,
                )
                .map(Some),
            CallOut::Accessor {
                atom, site: cache, ..
            } => self
                .get_field_cached(
                    p,
                    first.expect("an accessor read names its receiver"),
                    atom,
                    cache,
                )
                .map(Some),
            CallOut::ForInNext { .. } => Ok(Some(
                self.for_in_next(p, operand)?.unwrap_or(Value::DELETED),
            )),
            _ => unreachable!("{operation:?} is no read step"),
        }
    }

    /// The store steps of `call_out`: a named store to its object, and a keyed store, strict where
    /// the row or the function is.
    pub(super) fn store_step(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        operation: CallOut,
        first: Option<Value>,
        operand: Value,
        list: &[Value],
    ) -> Result<Option<Value>, JsError> {
        match operation {
            // A named store is the field store the row names, or the store to the frame's `this`: strict where the row
            // says so (no function's strictness).
            CallOut::StoreField {
                object,
                atom,
                site: cache,
                strict,
                ..
            } => {
                let object = self.named_store_object(p, site, object.is_some(), first)?;
                self.set_field_cached(p, object, atom, operand, cache, strict)
                    .map(|()| None)
            }
            // A keyed store: the value is the operand list's register, and strict where the row or the function is.
            CallOut::StoreElement { strict, .. } => {
                let (object, value) = (
                    first.expect("a keyed store names its object"),
                    list.first()
                        .copied()
                        .expect("a keyed store names its value"),
                );
                let strict = strict || p.function(site.function as usize).strict;
                self.set_index_mode(p, object, operand, value, strict)
                    .map(|()| None)
            }
            _ => unreachable!("{operation:?} is no store step"),
        }
    }

    /// The object a named store writes: the operand `first` when the store names one, else the
    /// running frame's `this`.
    fn named_store_object(
        &mut self,
        p: &ResidualProgram,
        site: CallSite,
        names_object: bool,
        first: Option<Value>,
    ) -> Result<Value, JsError> {
        if names_object {
            return Ok(first.expect("a store names its object"));
        }
        let frame = self
            .owner_frame(site.owner)
            .expect("a store to this names its frame");
        self.checked_this_binding(p, frame)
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
