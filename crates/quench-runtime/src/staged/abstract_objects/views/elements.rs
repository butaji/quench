//! A view's element type survives writes. Exact accesses share backing
//! bytes only while the final use check proves their order and isolation.
use super::*;
use crate::bitset::BitSet;
use crate::staged::program_set::{ProgramSet};
use quench_facts::ids::{ConstantId};
use crate::staged::typed_elements::{
    Bits, NATIVE_LITTLE_ENDIAN, NativeKind, ViewKind, element_number, element_word,
};
use crate::typed_ir::IntRange;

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
        self.watch(Location::Structure(site));
        let access = self.access(site, key.integer_range()?)?;
        self.backing_bytes(access.backing)?;
        let ty = NativeKind::new(access.kind)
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

    /// A window aliases the existing storage. Only the original zero
    /// constructor may introduce a backing in this activation.
    pub(in crate::staged) fn local_bytes(&self, site: Site) -> Option<Effect> {
        let view = self.objects.views.get(&site)?;
        let Position::View(owner, pc, _, source) = self.sites[site as usize].0 else {
            return None;
        };
        if source.is_some() {
            return Some(Effect::Virtual);
        }
        if view.initial != Initial::Zero || !self.at_most_once(owner, pc) {
            return None;
        }
        let bytes = self.element_kind(site)?.byte_length(view.length?)?;
        Some(Effect::LocalBytes {
            backing: view.backing,
            bytes: bytes.try_into().ok()?,
        })
    }

    pub(in crate::staged) fn local_element(
        &self,
        site: Site,
        range: IntRange,
        write: bool,
    ) -> Option<Effect> {
        let access = self.access(site, range)?;
        let native = NativeKind::new(access.kind)?;
        let view = self.objects.views.get(&site)?;
        Some(Effect::LocalElement(ViewAccess {
            backing: view.backing,
            offset: view.offset.try_into().ok()?,
            length: view.length?.try_into().ok()?,
            kind: ViewKind::Static(native),
            write,
        }))
    }

    /// A single in-bounds numeric element interpreted in backing coordinates.
    fn access(&self, site: Site, range: IntRange) -> Option<Access> {
        let kind = self.element_kind(site)?;
        let view = self.objects.views.get(&site)?;
        if !view.covers(range) {
            return None;
        }
        Some(Access {
            kind,
            backing: view.backing,
            start: view.offset + range.min as usize * kind.width(),
            fixed: range.min == range.max,
        })
    }
}

struct Access {
    kind: TypedArrayKind,
    backing: Site,
    start: usize,
    fixed: bool,
}

/// A straight-line sequence of exact writes to fresh storage. Edits are
/// provisional until the demand graph has checked every use of the backing.
#[derive(Default)]
pub(in crate::staged) struct Contents {
    local: BitSet,
    written: BitSet,
    outside: BitSet,
    bytes: BTreeMap<(Site, usize), u8>,
}

impl Contents {
    pub(in crate::staged) fn enter_block(&mut self) {
        self.local.clear();
        self.bytes.clear();
    }

    pub(in crate::staged) fn fresh(&mut self, stage: &Abstract, site: Site) {
        if let Position::View(owner, pc, _, None) = stage.sites[site as usize].0
            && stage.at_most_once(owner, pc)
        {
            self.local
                .insert_growing(stage.objects.views[&site].backing as usize);
        }
    }

    /// A read in another block cannot assume either the initial or final
    /// state of a modified backing. This also covers a previously seen read.
    pub(in crate::staged) fn invalidate(mut self, keep: &mut BitSet) {
        self.written.intersect_with(&self.outside);
        keep.subtract(&self.written);
    }

    pub(in crate::staged) fn write(
        &mut self,
        stage: &Abstract,
        site: Site,
        range: IntRange,
        number: f64,
    ) -> Option<Site> {
        let access = stage.access(site, range)?;
        if !access.fixed || !self.local.contains(access.backing as usize) {
            return None;
        }
        self.written.insert_growing(access.backing as usize);
        let word = element_word(access.kind, number);
        for (i, &byte) in word[..access.kind.width()].iter().enumerate() {
            self.bytes.insert((access.backing, access.start + i), byte);
        }
        Some(access.backing)
    }

    pub(in crate::staged) fn read(
        &mut self,
        stage: &Abstract,
        set: &ProgramSet<'_>,
        site: Site,
        range: IntRange,
    ) -> Option<(Site, Value)> {
        let access = stage.access(site, range)?;
        let backing = access.backing;
        if !self.local.contains(backing as usize) {
            self.outside.insert_growing(backing as usize);
        }
        let Position::Backing(root) = stage.sites[backing as usize].0 else {
            return None;
        };
        let initial = stage.objects.views.get(&root)?.initial;
        if initial == Initial::Zero && !self.written.contains(backing as usize) {
            return Some((backing, Value::number(0.0)));
        }
        if !access.fixed {
            return None;
        }
        let number = self.load(stage, set, root, initial, access)?;
        Some((backing, Value::number(number)))
    }

    fn load(
        &self,
        stage: &Abstract,
        set: &ProgramSet<'_>,
        root: Site,
        initial: Initial,
        access: Access,
    ) -> Option<f64> {
        let mut word = [0; size_of::<f64>()];
        let bytes = &mut word[..access.kind.width()];
        if let Initial::Constants(first) = initial {
            literal_bytes(
                set,
                first,
                stage.element_kind(root)?,
                access.start,
                bytes,
            )?;
        }
        for (i, byte) in bytes.iter_mut().enumerate() {
            match self.bytes.get(&(access.backing, access.start + i)) {
                Some(&saved) => *byte = saved,
                None if initial == Initial::Unknown => return None,
                None => {}
            }
        }
        Some(element_number(access.kind, bytes, NATIVE_LITTLE_ENDIAN))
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

/// A proved element operation. A projection supplies only the address
/// of the backing, the index word and, on a store, the value word.
#[derive(Clone, Copy, Debug)]
pub struct ViewAccess {
    backing: Site,
    offset: i32,
    length: u32,
    kind: ViewKind<core::convert::Infallible>,
    write: bool,
}

impl ViewAccess {
    pub(in crate::staged) fn packed_bits(self) -> Option<(Bits, u32)> {
        let ViewKind::Bits(bits) = self.kind else { return None };
        Some((bits, self.length))
    }

    pub(in crate::staged) fn packed(backing: Site, length: u32, initial: bool, write: bool) -> Self {
        Self { backing, offset: 0, length, kind: ViewKind::Bits(Bits::new(initial)), write }
    }

    pub fn backing(self) -> Site {
        self.backing
    }
    pub fn offset(self) -> i32 {
        self.offset
    }
    pub fn write(self) -> bool {
        self.write
    }
    pub fn integer(self) -> bool {
        match self.kind {
            ViewKind::Static(native) => native.is_int32(),
            ViewKind::Bits(_) => true,
        }
    }

    pub fn view<S: crate::staged::Stage>(
        self,
        stage: &mut S,
        values: S::Word,
    ) -> crate::staged::typed_elements::TypedView<S::Word> {
        use crate::staged::typed_elements::TypedView;
        TypedView {
            values,
            length: stage.constant(self.length.into()),
            kind: self.kind.map(|never| match never {}),
            within: true,
        }
    }

    pub fn load<S: crate::staged::NumericStage>(
        self,
        stage: &mut S,
        values: S::Word,
        index: S::Word,
        miss: S::Miss,
    ) -> Option<S::Word> {
        use crate::staged::typed_elements::{typed_read, typed_read_integer};
        let view = self.view(stage, values);
        let index = stage.uextend32(index);
        if let ViewKind::Bits(bits) = self.kind {
            return Some(bits.read(stage, values, index));
        }
        if self.integer() {
            typed_read_integer(stage, view, index, miss)
        } else {
            typed_read(stage, view, index, miss)
        }
    }
}
