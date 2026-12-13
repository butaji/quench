//! The program's objects as records: each allocation site the solve reaches holds, as words in a fixed order, the
//! fields its records are stored (`SetField`), each in the representation every value stored to it shares
//! (`homes::rep_of`). A field whose values the build holds whole (a method on a prototype) takes no word: its reads
//! and stores fold. A read or store of a field is then the sealed place its base's sites agree on.
use super::homes;
use super::module::Module;
use quench_layers::engine::closed::Rep;
use quench_runtime::bytecode::{FieldBase, FieldLookup, Register, WideInstruction};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Site;
use quench_runtime::staged::sealed::{Held, Place};
use quench_runtime::staged::{self, DecodeContext};
use std::collections::HashMap;

/// Bytes of one field's word.
const FIELD_BYTES: usize = 8;

/// The fields of each site's records, in their record order, with their representations.
#[derive(Default)]
pub(super) struct Layouts {
    fields: HashMap<Site, Vec<(u32, Option<Rep>)>>,
}

/// A named access an instruction makes: its base (`None`: the function's `this`) and atom, and the value register a
/// store writes or the register a read defines.
pub(super) enum Access {
    Read { base: Option<Register>, atom: u32, destination: Register },
    Store { base: Option<Register>, atom: u32, value: Register },
}

/// The named access `instruction` makes, where it makes one by an atom.
pub(super) fn access(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Access> {
    match staged::Operation::<(), ()>::decode(instruction, context)? {
        staged::Operation::GetField {
            lookup: FieldLookup::Atom { atom, base, .. },
            destination,
            ..
        } => Some(Access::Read {
            base: register_of(base)?,
            atom,
            destination,
        }),
        staged::Operation::SetField {
            value, base, atom, ..
        } => Some(Access::Store { base, atom, value }),
        _ => None,
    }
}

/// The register a field base names (`None` inside for `this`); `None` for a base no register or `this` names.
fn register_of(base: FieldBase) -> Option<Option<Register>> {
    match base == FieldBase::THIS {
        true => Some(None),
        false => base.register_index().map(Some),
    }
}

/// The slot a base names in `frame`.
pub(super) fn base_slot(frame: &AbstractFrame, base: Option<Register>) -> Slot {
    base.map_or(frame.this, |register| frame.slots[usize::from(register)])
}

impl Layouts {
    /// The layouts of every site a reached store writes.
    pub(super) fn of(module: &Module<'_>) -> Result<Self, String> {
        let mut layouts = Self::default();
        for (index, solved) in module.solved.iter().enumerate() {
            let Some(solved) = solved else { continue };
            let code: Vec<WideInstruction> = module.program.function(index).instructions().collect();
            for (pc, &instruction) in code.iter().enumerate() {
                let Some(Some(before)) = solved.before.get(pc) else { continue };
                let Some(Access::Store { base, atom, value }) = access(instruction, module.context) else {
                    continue;
                };
                let base = base_slot(before, base);
                if homes::host(&*module.stage(), base).is_some() {
                    continue;
                }
                let rep = homes::rep_of(&*module.stage(), before.slots[usize::from(value)]).map_err(|error| format!("function {index}: pc {pc} store: {error}"))?;
                for &site in &*module.stage().sites(base.value) {
                    layouts.add(site, atom, rep)?;
                }
            }
        }
        Ok(layouts)
    }

    fn add(&mut self, site: Site, atom: u32, rep: Option<Rep>) -> Result<(), String> {
        let fields = self.fields.entry(site).or_default();
        match fields.iter_mut().find(|(known, _)| *known == atom) {
            Some((_, known)) => *known = homes::join(*known, rep)?,
            None => {
                fields.push((atom, rep));
                fields.sort_unstable_by_key(|(atom, _)| *atom);
            }
        }
        Ok(())
    }

    /// Bytes of a record of `site`: a word per field that keeps one.
    pub(super) fn bytes(&self, site: Site) -> usize {
        self.fields
            .get(&site)
            .map_or(0, |fields| fields.iter().filter(|(_, rep)| kept(*rep)).count())
            .max(1)
            * FIELD_BYTES
    }

    /// The place of field `atom` in every record `base` may be: the one its sites agree on; `None` where the field
    /// keeps no word (its value the build holds whole).
    pub(super) fn place(&self, sites: &[Site], atom: u32) -> Result<Option<Place>, String> {
        let mut places = sites.iter().map(|&site| self.place_in(site, atom));
        let first = places.next().ok_or("a field of a value no record holds")??;
        for other in places {
            if other? != first {
                return Err("a field the records of its base keep at different places".into());
            }
        }
        Ok(first)
    }

    fn place_in(&self, site: Site, atom: u32) -> Result<Option<Place>, String> {
        let fields = self.fields.get(&site).map_or(&[][..], Vec::as_slice);
        let Some(at) = fields.iter().position(|(known, _)| *known == atom) else {
            return Err("a read of a field no store reaches".into());
        };
        let rep = fields[at].1;
        let Some(held) = rep.and_then(held_of) else {
            return Ok(None);
        };
        let index = fields[..at].iter().filter(|(_, rep)| kept(*rep)).count();
        Ok(Some(Place {
            property: Some(atom),
            ..Place::word(index, held)
        }))
    }
}

/// Whether a field of representation `rep` keeps a word.
fn kept(rep: Option<Rep>) -> bool {
    rep.and_then(held_of).is_some()
}

/// The word a field of representation `rep` keeps.
pub(super) fn held_of(rep: Rep) -> Option<Held> {
    match rep {
        Rep::Int32 => Some(Held::Int32),
        Rep::Float64 => Some(Held::Float64),
        Rep::Word | Rep::Optional => Some(Held::Word),
        Rep::Byte => Some(Held::Byte),
        Rep::Static => None,
    }
}
