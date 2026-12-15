//! The instruction queries of `Operation`: runtime only, as the stencils decode no instruction. A tier asks an
//! instruction's meaning here by its decoded operation, or by the opcode's catalog flags.

use super::*;

impl Operation<u64, ()> {
    /// The operation `instruction` denotes, decoded with no tables (`DecodeContext::EMPTY`): what a
    /// tier asks an instruction's meaning by, where the row's operands need no table.
    pub fn of(instruction: WideInstruction) -> Option<Self> {
        Self::decode(instruction, DecodeContext::EMPTY)
    }

    /// The Number operation `instruction` decodes to, where it denotes one: the row a tier specializes by its
    /// operands' facts (rule 1: domain, overflow) without naming the opcode.
    pub fn number_of(instruction: WideInstruction) -> Option<NumberOperation> {
        match Self::of(instruction)? {
            Self::Number(operation) => Some(operation),
            _ => None,
        }
    }

    /// Whether `instruction` is a call through its callee register (`Call`, including the eval
    /// forms that decode to no operation), which an inlined unit plans and admits as a call.
    pub fn is_plain_call(instruction: WideInstruction) -> bool {
        super::super::calls(instruction.op())
    }

    /// Whether `instruction` constructs (`Construct`), with its callee and arguments in registers.
    pub(crate) fn is_construction(instruction: WideInstruction) -> bool {
        super::super::constructs(instruction.op())
    }

    /// Whether `instruction` throws: its decoded operation is `Throw`, which leaves at the miss edge.
    pub fn is_throw(instruction: WideInstruction) -> bool {
        matches!(Self::of(instruction), Some(Self::Throw { .. }))
    }

    /// Whether `instruction` is a named field read (`GetField`), whatever its result flags.
    pub fn is_field_read(instruction: WideInstruction) -> bool {
        super::super::reads_named_field(instruction.op())
    }

    /// Whether `instruction` is a named field store (`SetField`, `SetThisField`, or a store of a
    /// field of `this`), whatever its operand.
    pub fn is_field_store(instruction: WideInstruction) -> bool {
        instruction.op().is_field_store()
    }

    /// The field cache sites `instruction` reads (`true`) or stores through (`false`), as the
    /// program's field sites name them: a named read's lookup (its site, or the sites of a
    /// nested lookup), and a field store's cache site.
    pub fn field_cache_sites(
        instruction: WideInstruction,
        field_sites: &[crate::bytecode::FieldSite],
    ) -> FieldCacheSites {
        let mut sites = FieldCacheSites::new();
        if Self::is_field_read(instruction) {
            match instruction.field_lookup() {
                Some(FieldLookup::Atom { cache_site, .. }) => sites.push((cache_site, true)),
                Some(FieldLookup::Site(index)) => {
                    if let Some(site) = field_sites.get(index) {
                        let reads = [Some(site.first), site.second].into_iter().flatten();
                        sites.extend(reads.map(|(_, cache)| (cache, true)));
                        sites.extend(site.sink.map(|(_, cache)| (cache, false)));
                    }
                }
                None => {}
            }
        } else if Self::is_field_store(instruction) {
            sites.push((instruction.cache_site_index(), false));
        }
        sites
    }

    /// Whether a unit holds `instruction` by its own rewrite or an exit rather than by renaming
    /// (the catalog's `UNIT_REWRITTEN` trait).
    pub fn is_unit_rewritten(instruction: WideInstruction) -> bool {
        instruction.op().is_unit_rewritten()
    }
}
