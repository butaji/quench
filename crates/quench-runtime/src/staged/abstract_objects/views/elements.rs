//! A view's element type survives writes. Only the final use check can
//! prove that a read still observes the initial bytes of its backing.
use super::*;
use crate::typed_ir::IntRange;
use crate::staged::program_set::{ConstantId, ProgramSet};
use crate::staged::typed_elements::{
    NATIVE_LITTLE_ENDIAN, NativeKind, element_number, element_word,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Initial {
    Zero,
    Constants(ConstantId),
    Unknown,
}

impl View {
    fn covers(self, range: IntRange) -> bool {
        range.min >= 0 && self.length.is_some_and(|n| range.max < n as i64)
    }
}

impl Abstract {
    pub(super) fn initial_elements(&self, args: &[Slot]) -> Initial {
        let Some(source) = args.first() else {
            return Initial::Zero;
        };
        if source.ty.is_subtype(Type::NUMBER) {
            return Initial::Zero;
        }
        if let &[site] = self.sites(source.value)
            && let Allocation::ConstArray { constant, .. } = self.allocation(site)
        {
            return Initial::Constants(constant);
        }
        Initial::Unknown
    }

    /// Keep Uint32 in a Number home. Its full range exceeds the signed
    /// integer representation used for the other native integer reads.
    pub(in crate::staged) fn view_read(&mut self, base: Slot, key: Slot) -> Option<Slot> {
        if base.ty != Type::language(ValueType::Object) || self.escaped() {
            return None;
        }
        let &[site] = self.sites(base.value) else {
            return None;
        };
        let kind = self.element_kind(site)?;
        let range = key.integer_range()?;
        self.watch(Location::Structure(site));
        let view = *self.objects.views.get(&site)?;
        self.backing_bytes(view.backing)?;
        if !view.covers(range) {
            return None;
        }
        let ty = NativeKind::new(kind)
            .filter(|native| native.is_int32())
            .map_or(Type::NUMBER, NativeKind::element_type);
        Some(Slot { ty, ..Slot::ANY })
    }

    fn element_kind(&self, site: Site) -> Option<TypedArrayKind> {
        let Position::View(_, _, native, _) = self.sites[site as usize].0 else {
            return None;
        };
        TypedArrayKind::of_constructor(native).filter(|kind| !kind.is_bigint())
    }

    /// Uniform zero storage answers any proved interval. Other reads need
    /// just the bytes demanded by one fixed index, even across views
    /// with different element widths. Never materialize the entire array.
    pub(in crate::staged) fn initial_read(
        &self,
        set: &ProgramSet<'_>,
        site: Site,
        range: IntRange,
    ) -> Option<Value> {
        let kind = self.element_kind(site)?;
        let view = self.objects.views.get(&site)?;
        if !view.covers(range) {
            return None;
        }
        let Position::Backing(root) = self.sites[view.backing as usize].0 else {
            return None;
        };
        let number = match self.objects.views.get(&root)?.initial {
            Initial::Unknown => return None,
            Initial::Zero => 0.0,
            Initial::Constants(first) => {
                if range.min != range.max {
                    return None;
                }
                let start = view.offset + range.min as usize * kind.width();
                let source = self.element_kind(root)?;
                let mut word = [0; size_of::<f64>()];
                let bytes = &mut word[..kind.width()];
                literal_bytes(set, first, source, start, bytes)?;
                element_number(kind, bytes, NATIVE_LITTLE_ENDIAN)
            }
        };
        Some(Value::number(number))
    }
}

/// The bytes of the constants from `first` on, each typed under the file that holds it (`ProgramSet::constant_at`).
fn literal_bytes(
    set: &ProgramSet<'_>,
    first: ConstantId,
    kind: TypedArrayKind,
    mut start: usize,
    mut bytes: &mut [u8],
) -> Option<()> {
    let width = kind.width();
    while !bytes.is_empty() {
        let constant = set.constant_at(first, start / width)?;
        let word = element_word(kind, constant.value.as_number()?);
        let offset = start % width;
        let count = bytes.len().min(width - offset);
        bytes[..count].copy_from_slice(&word[offset..offset + count]);
        bytes = &mut bytes[count..];
        start += count;
    }
    Some(())
}
