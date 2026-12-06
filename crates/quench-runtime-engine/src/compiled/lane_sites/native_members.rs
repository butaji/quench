//! The native functions a lane's calls read as members of the realm's prototypes: the callee each call site's register
//! holds, by PC, and the field reads that define it.
use super::*;
use quench_runtime::vm::global_facts::{GlobalRead, ReceiverLink};

#[quench_macros::ext(LaneSitesNativeMembers)]
impl Vm {
    /// The native function each call site's callee register holds, by PC, where a field read defines it: a method
    /// of strings or arrays (`method_native`), or a member of a Stable global read by name (`Math.floor`). Each
    /// with its identity, which the call guards, and the holder whose values the code depends on (the b-jit's
    /// builtin rows, `base_region::call_plan::builtin`).
    pub(crate) fn native_callees(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
    ) -> Vec<
        Option<(
            quench_runtime::value::Value,
            quench_runtime::tier_surface::Native,
            u32,
        )>,
    > {
        let entered = branch_targets(code);
        (0..code.len())
            .map(|call| {
                if !crate::compiled::meaning_compiled::is_call(code[call]) {
                    return None;
                }
                let member = straight_definition(code, &entered, call)?;
                self.native_member_callee(program, function, code, &entered, member)
            })
            .collect()
    }

    /// The field read `instruction` of a method of strings, arrays or DataViews that a call runs inline
    /// (`lane_region::native_calls`), where the realm's prototype holds that native as an own
    /// data property now. The receiver is not known: the call guards the callee it reads.
    pub(crate) fn method_native(
        &mut self,
        instruction: &quench_runtime::bytecode::WideInstruction,
    ) -> Option<GlobalRead> {
        if !crate::compiled::meaning_compiled::is_get_field(*instruction) {
            return None;
        }
        let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) =
            instruction.field_lookup()
        else {
            return None;
        };
        let name = self.atom_name(atom);
        let Some(row) = quench_runtime::vm::native_rows::lane_method(name) else {
            return self.cached_method_native(instruction);
        };
        let holder = self.method_holder(row.holder);
        let value = self.own_plain_data(holder, atom)??;
        let held = self.native_of(value)?;
        let link = match row.holder {
            quench_runtime::vm::native_rows::Holder::ArrayPrototype => {
                ReceiverLink::Array(quench_runtime::tier_surface::ProtoLink::of(holder).bits())
            }
            _ => ReceiverLink::None,
        };
        (held == row.native)
            .then(|| self.native_holder(holder))
            .flatten()
            .map(|holder| GlobalRead::NativeMember {
                value,
                native: row.native,
                holder,
                folds: false,
                cell: None,
                link,
            })
    }

    /// The object a method row's native is an own property of (`native_rows::Holder`): the string prototype
    /// where the row names none.
    fn method_holder(
        &self,
        holder: quench_runtime::vm::native_rows::Holder,
    ) -> quench_runtime::value::Value {
        match holder {
            quench_runtime::vm::native_rows::Holder::ArrayPrototype => self.prototypes.array_proto,
            quench_runtime::vm::native_rows::Holder::DataViewPrototype => {
                self.prototypes.data_view_proto
            }
            _ => self.prototypes.string_proto,
        }
    }

    /// The field read `instruction` of a method by a name some realm prototype holds as a native a loop
    /// calls in place (`lane_region::native_calls::Inline::InPlace`): `map.get`, `set.has`. That
    /// native is only the analysis's witness: the call checks its callee is such a native at each
    /// run (`lane_allocations::scalar_native_in_lane`), as a name may be several prototypes' (`has`).
    /// Where the read's cache saw a Map or Set receiver, the read folds on that receiver's shape
    /// and the prototype it saw hold the member (`ReceiverLink::Collection`).
    fn cached_method_native(
        &mut self,
        instruction: &quench_runtime::bytecode::WideInstruction,
    ) -> Option<GlobalRead> {
        let Some(quench_runtime::bytecode::FieldLookup::Atom {
            atom, cache_site, ..
        }) = instruction.field_lookup()
        else {
            return None;
        };
        let row = quench_runtime::vm::native_rows::in_place_method(self.atom_name(atom))?;
        let observed = self.field_cache_entry(cache_site);
        // The prototype the read's cache saw hold the member, where it is Map's or Set's: the read folds on
        // receivers of the shape it saw (`ReceiverLink::Collection`); else the row's own prototype names the call.
        let seen = self.seen_collection_prototype(observed);
        let holder = seen.or_else(|| self.in_place_holder(row.holder))?;
        let value = self.own_plain_data(holder, atom)??;
        let native = self.native_of(value)?;
        if !quench_runtime::vm::engine_calls::in_place_in_loop(native) {
            return None;
        }
        let link = collection_link(seen, observed);
        Some(GlobalRead::NativeMember {
            value,
            native,
            holder: self.native_holder(holder)?,
            folds: false,
            cell: None,
            link,
        })
    }

    /// The Map or Set prototype the read's cache `observed` saw hold the member, where it saw a collection's receiver.
    fn seen_collection_prototype(
        &mut self,
        observed: quench_runtime::vm::FieldCache,
    ) -> Option<quench_runtime::value::Value> {
        [self.prototypes.map_proto, self.prototypes.set_proto]
            .into_iter()
            .find(|prototype| {
                self.native_holder(*prototype) == Some(observed.holder)
                    && observed.receiver != quench_runtime::vm::NO_FIELD_RECEIVER
            })
    }

    /// The prototype a in-place method row's native is held on, where the row names one.
    fn in_place_holder(
        &self,
        holder: quench_runtime::vm::native_rows::Holder,
    ) -> Option<quench_runtime::value::Value> {
        match holder {
            quench_runtime::vm::native_rows::Holder::MapPrototype => {
                Some(self.prototypes.map_proto)
            }
            quench_runtime::vm::native_rows::Holder::SetPrototype => {
                Some(self.prototypes.set_proto)
            }
            quench_runtime::vm::native_rows::Holder::WeakMapPrototype => {
                Some(self.prototypes.weak_map_proto)
            }
            quench_runtime::vm::native_rows::Holder::WeakSetPrototype => {
                Some(self.prototypes.weak_set_proto)
            }
            _ => None,
        }
    }
}

/// The link a read takes where it saw the member held on the prototype `seen`, of the receiver shape it observed.
fn collection_link(
    seen: Option<quench_runtime::value::Value>,
    observed: quench_runtime::vm::FieldCache,
) -> ReceiverLink {
    match seen {
        Some(prototype) => ReceiverLink::Collection {
            shape: observed.receiver,
            link: quench_runtime::tier_surface::ProtoLink::of(prototype).bits(),
        },
        None => ReceiverLink::None,
    }
}
