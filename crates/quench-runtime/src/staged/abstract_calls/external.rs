//! External functions: the function of another file of an image that an import binds (`Allocation::External`). The
//! exporter lowers its body, so the solve knows of it only what the exporter proved: the value its calls return
//! (`ExportedFunction::returned`). A call of one releases its arguments and receiver, as a call of unknown code does.

use super::{Call, Passed, released};
use crate::staged::Allocation;
use crate::staged::abstract_frame::{Effect, Slot};
use crate::staged::abstract_modules::ExportedFunction;
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_stage::Abstract;
use crate::staged::abstract_word::AbstractWord;
use crate::typed_ir::Type;
use crate::ValueType;

/// The external function `slot` names: its file and function, when every site it names is the one function of another
/// file (`Allocation::External`).
pub fn external_function(stage: &Abstract, slot: Slot) -> Option<(u32, u32)> {
    let mut functions = stage.sites(slot.value).iter().map(|&site| match stage.allocation(site) {
        Allocation::External { file, function } => Some((file, function)),
        _ => None,
    });
    let first = functions.next()??;
    functions.all(|function| function == Some(first)).then_some(first)
}

impl Abstract {
    /// Binds the import in slot `slot` of the entry body to the external function `exported` of file `file`: a record of
    /// a site of its own, whose calls return `exported.returned`. Returns the value the slot holds.
    pub(in crate::staged) fn seed_external(
        &mut self,
        slot: u16,
        (file, exported): (u32, ExportedFunction),
    ) -> Slot {
        let allocation = Allocation::External {
            file,
            function: exported.function,
        };
        let site = self.site_at(Position::Import(slot), allocation);
        self.externals.insert(site, exported.returned);
        Slot {
            value: self.record_of(site, AbstractWord::TOP),
            ty: Type::language(ValueType::Function),
        }
    }

    /// What a call of the external function `callee` names returns: the join over its sites. `None` where `callee`
    /// names any other value.
    pub(in crate::staged) fn external_returned(&mut self, callee: Slot) -> Option<Slot> {
        external_function(self, callee)?;
        let sites = self.sites(callee.value).to_vec();
        let mut returned = Slot::UNSET;
        for site in sites {
            let value = self.externals.get(&site).copied()?;
            returned = returned.join(self, value);
        }
        Some(returned)
    }
}

/// The effect of a call of the external function `callee` names (`external_function`), if it names one.
#[cold]
pub(super) fn external_effect(stage: &Abstract, callee: Slot) -> Option<Effect> {
    let (file, function) = external_function(stage, callee)?;
    Some(Effect::External { file, function })
}

/// A call the solve cannot enter: an external function's call is released as any other, and answers what
/// its exporter proved it returns (`Abstract::external_returned`).
#[cold]
pub(super) fn external_or_released(stage: &mut Abstract, call: &Call<'_>, passed: &Passed) -> Slot {
    let returned = stage.external_returned(call.callee);
    let answer = released(stage, call, passed);
    returned.unwrap_or(answer)
}
