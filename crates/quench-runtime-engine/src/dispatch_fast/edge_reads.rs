//! The engine's answers to the edge's read facts: each `Reads` query is the VM query the old provers made, answered in
//! plain data. The edge mints the proofs; this file only states what the runtime holds.

use quench_edge::{LayoutId, Reads};
use quench_runtime::value::Value;
use quench_runtime::vm::Vm;
use crate::ext_traits::*;

/// The read facts' view of the VM. Borrowed for one proof, so the VM is read where the proof is made.
pub(crate) struct EdgeReads<'a>(pub(crate) &'a Vm);

impl Reads for EdgeReads<'_> {
    fn is_private_name(&self, atom: u32) -> bool {
        self.0.is_private_name(quench_runtime::bytecode::Atom::from_raw(atom))
    }

    fn reads_function_info(&self, atom: u32) -> bool {
        self.0.reads_function_info(quench_runtime::bytecode::Atom::from_raw(atom))
    }

    fn length_atom(&self) -> u32 {
        self.0.atom.length.raw()
    }

    fn is_string(&self, value: u64) -> bool {
        self.0.heap_reads().is_string(Value::from_bits(value))
    }

    fn field_site_hashed(&self, site: u16) -> bool {
        self.0.field_site_hashed(site)
    }

    fn tracks_slot_representations(&self) -> bool {
        self.0.heap_reads().tracks_slot_representations()
    }

    fn is_record_array(&self, value: u64) -> bool {
        self.0.heap_reads().record_array(Value::from_bits(value)).is_some()
    }

    fn cell_own_hint(&self, object: u64, site: u16) -> Option<(u32, u16)> {
        self.0.cell_own_hint(Value::from_bits(object), site)
    }

    fn holds_ordinary_elements(&self, value: u64) -> bool {
        self.0.heap_reads().holds_ordinary_elements(Value::from_bits(value))
    }

    fn has_cross_entry(&self, callee: u64) -> bool {
        self.0.cross_call_entry(Value::from_bits(callee)).is_some()
    }

    fn admits_across(&self) -> bool {
        !self.0.lane_stack.refuses() && self.0.lane_stack.hosts_script_calls_allowed()
    }

    fn native_index(&self, callee: u64) -> Option<u32> {
        match self.0.function_record(Value::from_bits(callee))?.kind() {
            quench_runtime::tier_surface::FunctionKind::Native(native) => Some(u32::from(native.code())),
            _ => None,
        }
    }

    fn has_length_read(&self, receiver: u64) -> bool {
        let receiver = Value::from_bits(receiver);
        self.0.arguments_object_length(receiver).is_some() || self.0.plain_function_length(receiver).is_some()
    }

    fn is_narrow_layout(&self, layout: u32) -> bool {
        let form = quench_runtime::tier_surface::layouts::auxiliary(LayoutId::from_raw(layout)) & quench_runtime::value_vec::STORAGE_FORM;
        form == quench_runtime::value_vec::NARROW_FORM
    }
}
