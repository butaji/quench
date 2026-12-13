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
}

/// The most kinds a function's states hold whole at every pc (`spacing`): 2^20 kinds of 16 bytes, 16 MB for its
/// compile. Under it a set writes a pc's own state and a join moves no checkpoint's changes; past it the states shrink
/// to about the square root of their width per pc, at a diff per set (raytrace's compile: 1.55G Ir to 1.29G).
const DENSE_KINDS: usize = 1 << 14;
/// A point keeps its changes while they cover less than one `CHANGE_SHARE_DIVISOR`-th of its slots.
const CHANGE_SHARE_DIVISOR: usize = 2;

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
        matches!(
            self.points.get(pc),
            Some(Point::Whole(_) | Point::Changed(_))
        )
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
                let moved: Vec<(u32, Val)> = old
                    .iter()
                    .zip(state)
                    .enumerate()
                    .filter(|(_, (old, new))| !same(old, new))
                    .map(|(slot, (old, _))| (slot as u32, *old))
                    .collect();
                self.rebase(pc, &moved);
            }
            return;
        }
        self.points[pc] = match &self.points[at] {
            Point::Whole(base) => changes(base, state),
            _ => Point::Whole(state.into()),
        };
    }

    /// Re-states the changes of the pcs past the checkpoint at `at` against its new state, which moved from the kinds
    /// `moved` names (slots, ascending, and their old kinds).
    fn rebase(&mut self, at: usize, moved: &[(u32, Val)]) {
        if moved.is_empty() {
            return;
        }
        let Point::Whole(new) = std::mem::take(&mut self.points[at]) else {
            unreachable!("a checkpoint rebases once it holds its state whole");
        };
        let end = (at + self.spacing).min(self.len());
        for point in &mut self.points[at + 1..end] {
            if let Point::Changed(changed) = point {
                *changed = rebased(changed, moved, &new);
            }
        }
        self.points[at] = Point::Whole(new);
    }

    /// Joins `state` into the kinds before `pc`, each slot by `combine` (`Val::head_join` widens a back edge,
    /// `Val::hull` keeps a forward one); an unreached `pc` takes `state`. Whether the kinds before `pc` changed, and
    /// whether they are now `state` itself (`false` where a point kept as its changes does not tell), which spares a
    /// solve the reload of the state it holds (`kinds::solve`).
    pub(super) fn join(
        &mut self,
        pc: usize,
        state: &[Val],
        combine: crate::aot::residual::kinds::Widen<'_>,
    ) -> (bool, bool) {
        match &self.points[pc] {
            Point::Unreached => (self.set(pc, state), (true, true)).1,
            Point::Whole(_) => self.join_whole(pc, state, combine),
            Point::Changed(_) => (self.join_changed(pc, state, combine), false),
        }
    }

    /// `join` of a point kept whole, in place: a checkpoint with pcs past it re-states their changes by the slots that
    /// moved.
    fn join_whole(
        &mut self,
        pc: usize,
        state: &[Val],
        combine: crate::aot::residual::kinds::Widen<'_>,
    ) -> (bool, bool) {
        let checkpoint = self.spacing > 1 && self.checkpoint(pc) == pc;
        let Point::Whole(kept) = &mut self.points[pc] else {
            unreachable!("a whole point joins whole");
        };
        let (mut moved, mut changed, mut exact) = (Vec::new(), false, true);
        for (slot, (kept, incoming)) in kept.iter_mut().zip(state).enumerate() {
            // Both joins are idempotent: a slot that arrives as it is kept stays.
            if same(kept, incoming) {
                continue;
            }
            let joined = combine.kinds(kept, incoming);
            exact &= same(&joined, incoming);
            if !same(&joined, kept) {
                if checkpoint {
                    moved.push((slot as u32, *kept));
                }
                (*kept, changed) = (joined, true);
            }
        }
        self.rebase(pc, &moved);
        (changed, exact)
    }

    /// `join` of a point kept as its changes, in one walk of its checkpoint's state beside them.
    fn join_changed(
        &mut self,
        pc: usize,
        state: &[Val],
        combine: crate::aot::residual::kinds::Widen<'_>,
    ) -> bool {
        let Point::Changed(old) = std::mem::take(&mut self.points[pc]) else {
            unreachable!("a changed point joins its changes");
        };
        let base = self.base(pc);
        let (mut next, mut at, mut changed) = (Vec::with_capacity(old.len()), 0, false);
        for (slot, (incoming, based)) in state.iter().zip(base).enumerate() {
            let kept = match old.get(at) {
                Some((held, kind)) if *held as usize == slot => (at += 1, *kind).1,
                _ => *based,
            };
            let joined = joined(&kept, incoming, combine);
            changed |= !same(&joined, &kept);
            if !same(&joined, based) {
                next.push((slot as u32, joined));
            }
        }
        self.points[pc] = match (changed, next.len() * CHANGE_SHARE_DIVISOR < base.len()) {
            (false, _) => Point::Changed(old),
            (true, true) => Point::Changed(next.into()),
            (true, false) => {
                let mut whole = base.to_vec();
                apply(&mut whole, &next);
                Point::Whole(whole.into())
            }
        };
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
    let mut changed = Vec::new();
    for (slot, (based, kind)) in base.iter().zip(state).enumerate() {
        if !same(based, kind) {
            if (changed.len() + 1) * CHANGE_SHARE_DIVISOR >= state.len() {
                return Point::Whole(state.into());
            }
            changed.push((slot as u32, *kind));
        }
    }
    Point::Changed(changed.into())
}

/// `changed`, stated against a checkpoint that moved from the old kinds `moved` names to `new`, re-stated against
/// `new`: a slot stays changed where its kind differs from `new`'s, and a moved slot it did not change keeps its old
/// kind.
fn rebased(changed: &[(u32, Val)], moved: &[(u32, Val)], new: &[Val]) -> Box<[(u32, Val)]> {
    let (mut kept, mut old) = (changed.iter().peekable(), moved.iter().peekable());
    let mut next = Vec::with_capacity(changed.len() + moved.len());
    // A merge of the two ascending lists: a slot both name keeps its change, which the move does not undo.
    while let Some(&(slot, kind)) = match (kept.peek(), old.peek()) {
        (Some(a), Some(b)) if a.0 <= b.0 => {
            old.next_if(|b| b.0 == a.0);
            kept.next()
        }
        (_, Some(_)) => old.next(),
        _ => kept.next(),
    } {
        if !same(&kind, &new[slot as usize]) {
            next.push((slot, kind));
        }
    }
    next.into()
}

/// What a slot keeping `kept` holds once `incoming` joins it by `combine`; both joins are idempotent, so a slot that
/// arrives as it is kept stays.
#[inline(always)]
fn joined(kept: &Val, incoming: &Val, combine: crate::aot::residual::kinds::Widen<'_>) -> Val {
    match same(kept, incoming) {
        true => *kept,
        false => combine.kinds(kept, incoming),
    }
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
