//! The kinds a function's solve holds before each instruction (`kinds::solve`), every slot's at every pc it reaches.
//! A state holds a kind per slot (registers, locals, capture and `this`-field homes), and an instruction changes few of
//! them, so a whole state is kept only at each checkpoint, every `spacing` pcs; another pc keeps the slots whose kinds
//! differ from its checkpoint's. A module body declaring hundreds of bindings over thousands of pcs held their
//! product: earley-boyer's held 6.6M kinds (212 MB) where this holds about the square root of its width per pc.

use std::borrow::Cow;

use super::kinds::Val;

/// One pc's kinds: none where control never reaches it, all of them, or the slots, ascending, whose kinds differ from
/// those its checkpoint holds whole.
#[derive(Clone, Debug, Default)]
enum Point {
    #[default]
    Unreached,
    Whole(Box<[Val]>),
    Changed(Box<[(u32, Val)]>),
}

#[derive(Clone, Debug, Default)]
pub(super) struct States {
    points: Vec<Point>,
    width: usize,
    spacing: usize,
    /// The kinds a join reads a point into, refilled by each join.
    scratch: Vec<Val>,
}

/// The most kinds a function's states hold whole at every pc (`spacing`): 2^20 kinds of 16 bytes, 16 MB for its
/// compile. Under it each join reads and writes a pc's state in place; past it the states shrink to about the square
/// root of their width per pc, at a decode and an encode per join (raytrace: joins and sets were 58% of its compile).
const DENSE_KINDS: usize = 1 << 20;

/// The pcs between checkpoints for `len` pcs of `width` slots: every pc where the states held whole fit
/// `DENSE_KINDS`, else the least of a checkpoint's whole state spread over its pcs, `width / spacing`, against the
/// changes that grow along them, about one per pc: the square root of the width.
fn spacing(len: usize, width: usize) -> usize {
    match len.saturating_mul(width) <= DENSE_KINDS {
        true => 1,
        false => width.isqrt().max(1),
    }
}

impl States {
    pub(super) fn new(len: usize, width: usize) -> Self {
        Self {
            points: vec![Point::Unreached; len],
            width,
            spacing: spacing(len, width),
            scratch: Vec::new(),
        }
    }

    /// The kinds the states of `len` pcs over `width` slots hold where each pc changes about one slot.
    pub(super) fn estimate(len: usize, width: usize) -> u64 {
        match spacing(len, width) {
            1 => (len * width) as u64,
            spacing => (len * (width.div_ceil(spacing) + spacing)) as u64,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.points.len()
    }

    pub(super) fn width(&self) -> usize {
        self.width
    }

    pub(super) fn reached(&self, pc: usize) -> bool {
        matches!(self.points.get(pc), Some(Point::Whole(_) | Point::Changed(_)))
    }

    fn checkpoint(&self, pc: usize) -> usize {
        pc - pc % self.spacing
    }

    /// The whole state of `pc`'s checkpoint, which a changed point has.
    fn base(&self, pc: usize) -> &[Val] {
        match &self.points[self.checkpoint(pc)] {
            Point::Whole(values) => values,
            _ => unreachable!("a changed point's checkpoint holds its state whole"),
        }
    }

    /// The kind `slot` holds before `pc`, `None` where control never reaches `pc` or the slot is past its state.
    pub(super) fn slot(&self, pc: usize, slot: usize) -> Option<&Val> {
        match self.points.get(pc)? {
            Point::Unreached => None,
            Point::Whole(values) => values.get(slot),
            Point::Changed(changed) => {
                match changed.binary_search_by_key(&(slot as u32), |(at, _)| *at) {
                    Ok(at) => Some(&changed[at].1),
                    Err(_) => self.base(pc).get(slot),
                }
            }
        }
    }

    /// The kinds before `pc`, `None` where control never reaches it.
    pub(super) fn get(&self, pc: usize) -> Option<Cow<'_, [Val]>> {
        match self.points.get(pc)? {
            Point::Unreached => None,
            Point::Whole(values) => Some(Cow::Borrowed(values)),
            Point::Changed(changed) => {
                let mut values = self.base(pc).to_vec();
                apply(&mut values, changed);
                Some(Cow::Owned(values))
            }
        }
    }

    /// Each pc's kinds, in order.
    pub(super) fn iter(&self) -> impl Iterator<Item = Option<Cow<'_, [Val]>>> {
        (0..self.len()).map(|pc| self.get(pc))
    }

    /// Fills `into` with the kinds before `pc`: whether control reaches it.
    pub(super) fn load(&self, pc: usize, into: &mut Vec<Val>) -> bool {
        match self.points.get(pc) {
            Some(Point::Whole(values)) => refill(into, values),
            Some(Point::Changed(changed)) => {
                refill(into, self.base(pc));
                apply(into, changed);
            }
            _ => return false,
        }
        true
    }

    /// Every kind a state holds, each once per point that keeps it.
    pub(super) fn values(&self) -> impl Iterator<Item = &Val> {
        self.points.iter().flat_map(|point| {
            let (whole, changed): (&[Val], &[(u32, Val)]) = match point {
                Point::Unreached => (&[], &[]),
                Point::Whole(values) => (values, &[]),
                Point::Changed(changed) => (&[], changed),
            };
            whole.iter().chain(changed.iter().map(|(_, kind)| kind))
        })
    }

    /// Makes `state` the kinds before `pc`.
    pub(super) fn set(&mut self, pc: usize, state: &[Val]) {
        if let (1, Point::Whole(kept)) = (self.spacing, &mut self.points[pc]) {
            kept.copy_from_slice(state);
            return;
        }
        let at = self.checkpoint(pc);
        if at == pc {
            let old = std::mem::replace(&mut self.points[pc], Point::Whole(state.into()));
            if let Point::Whole(old) = old {
                self.rebase(pc, &old);
            }
            return;
        }
        self.points[pc] = match &self.points[at] {
            Point::Whole(base) => changes(base, state),
            _ => Point::Whole(state.into()),
        };
    }

    /// Re-states the changes of the pcs past the checkpoint at `at` against its new state, where they held `old`.
    fn rebase(&mut self, at: usize, old: &[Val]) {
        let Point::Whole(new) = std::mem::take(&mut self.points[at]) else {
            unreachable!("a checkpoint rebases once it holds its state whole");
        };
        let moved: Vec<u32> = (0..new.len())
            .filter(|slot| !same(&old[*slot], &new[*slot]))
            .map(|slot| slot as u32)
            .collect();
        if !moved.is_empty() {
            let end = (at + self.spacing).min(self.len());
            for point in &mut self.points[at + 1..end] {
                if let Point::Changed(changed) = point {
                    *changed = rebased(changed, &moved, old, &new);
                }
            }
        }
        self.points[at] = Point::Whole(new);
    }

    /// Joins `state` into the kinds before `pc`, each slot by `combine` (`Val::join` widens a back edge, `Val::hull`
    /// keeps a forward one); an unreached `pc` takes `state`. Whether the kinds before `pc` changed.
    pub(super) fn join(&mut self, pc: usize, state: &[Val], combine: fn(&Val, &Val) -> Val) -> bool {
        if let (1, Point::Whole(kept)) = (self.spacing, &mut self.points[pc]) {
            return join_values(kept, state, combine);
        }
        let mut kept = std::mem::take(&mut self.scratch);
        let changed = if self.load(pc, &mut kept) {
            join_values(&mut kept, state, combine)
        } else {
            refill(&mut kept, state);
            true
        };
        if changed {
            self.set(pc, &kept);
        }
        self.scratch = kept;
        changed
    }

    /// The states each pc's kinds become through `f`, `None` where control never reaches it.
    pub(super) fn map(&self, width: usize, f: impl Fn(&[Val]) -> Vec<Val>) -> Self {
        let mut mapped = Self::new(self.len(), width);
        for pc in 0..self.len() {
            if let Some(state) = self.get(pc) {
                mapped.set(pc, &f(&state));
            }
        }
        mapped
    }
}

/// Two states are the same where they reach the same pcs with the same kinds, however each keeps them.
impl PartialEq for States {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && (0..self.len()).all(|pc| self.get(pc) == other.get(pc))
    }
}

fn refill(into: &mut Vec<Val>, values: &[Val]) {
    into.clear();
    into.extend_from_slice(values);
}

fn apply(values: &mut [Val], changed: &[(u32, Val)]) {
    for (slot, kind) in changed {
        values[*slot as usize] = *kind;
    }
}

/// `state` against its checkpoint's `base`: its changes, or itself whole where they would hold half its slots.
fn changes(base: &[Val], state: &[Val]) -> Point {
    let changed: Vec<(u32, Val)> = state
        .iter()
        .enumerate()
        .filter(|(slot, kind)| !same(&base[*slot], kind))
        .map(|(slot, kind)| (slot as u32, *kind))
        .collect();
    match changed.len() * 2 < state.len() {
        true => Point::Changed(changed.into()),
        false => Point::Whole(state.into()),
    }
}

/// `changed`, stated against `old`, re-stated against `new`, which differs from `old` at the `moved` slots: a slot
/// stays changed where its kind differs from `new`'s, and a moved slot it did not change keeps `old`'s kind.
fn rebased(changed: &[(u32, Val)], moved: &[u32], old: &[Val], new: &[Val]) -> Box<[(u32, Val)]> {
    let mut slots: Vec<u32> = changed.iter().map(|(slot, _)| *slot).chain(moved.iter().copied()).collect();
    slots.sort_unstable();
    slots.dedup();
    slots
        .into_iter()
        .filter_map(|slot| {
            let kind = changed
                .binary_search_by_key(&slot, |(at, _)| *at)
                .map_or(old[slot as usize], |at| changed[at].1);
            (!same(&kind, &new[slot as usize])).then_some((slot, kind))
        })
        .collect()
}

/// Joins `state` into `kept` slot by slot: whether any slot changed.
fn join_values(kept: &mut [Val], state: &[Val], combine: fn(&Val, &Val) -> Val) -> bool {
    let mut changed = false;
    for (kept, incoming) in kept.iter_mut().zip(state) {
        // Both joins are idempotent: a slot that arrives as it is kept stays.
        if same(kept, incoming) {
            continue;
        }
        let joined = combine(kept, incoming);
        if !same(&joined, kept) {
            *kept = joined;
            changed = true;
        }
    }
    changed
}

/// `left == right`, decided in line for the kinds a state's slots mostly hold: a join compares every slot of every
/// successor's state, so the call the derived comparison costs was most of each comparison.
#[inline(always)]
fn same(left: &Val, right: &Val) -> bool {
    match (left, right) {
        (Val::Int(a), Val::Int(b)) | (Val::Integer(a), Val::Integer(b)) => a == b,
        (Val::Object(a), Val::Object(b))
        | (Val::Ref(a), Val::Ref(b))
        | (Val::Closure(a), Val::Closure(b))
        | (Val::Bound(a), Val::Bound(b)) => a == b,
        (Val::Unset, Val::Unset)
        | (Val::Undefined, Val::Undefined)
        | (Val::Number, Val::Number)
        | (Val::Null, Val::Null)
        | (Val::Top, Val::Top) => true,
        _ if std::mem::discriminant(left) != std::mem::discriminant(right) => false,
        _ => left == right,
    }
}
