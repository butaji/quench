//! Method calls on a union through a table of its classes' closures (`union_emit`), where the table costs less
//! than the compares: the table's bounds and entries, and the classes' calls made alike.
use super::*;

impl Emitter<'_, '_> {
    /// A method call on a union whose classes' methods are called alike, where the table costs less than compares
    /// (`ResidualDispatch::pick`)
    /// (one signature, the same parameters and return, no record, no handler to land in): one indirect call through a
    /// table of the methods indexed by the class word, where a compare chain would test the classes one by one. The
    /// classes with no method are tested first (`throw_arms`), so the table holds only the classes that have one.
    /// `None` where the targets differ or compares cost less, so the dispatch compares.
    /// Where every class's method is one function, the call is that function's direct call: the class needs no table.
    pub(in crate::aot::residual) fn table_dispatch(
        &mut self,
        pc: usize,
        state: &[Val],
        targets: &[Target],
        (object, window): (ir::Value, RegisterWindow),
        returns: &Val,
    ) -> Result<Option<Held>, String> {
        let Some(table) = self.uniform_targets(targets)? else {
            return Ok(None);
        };
        let direct = table.1.iter().all(|entry| *entry == table.1[0]);
        let throws = throwing_classes(targets);
        let first = table.0;
        let held = if direct && throws.is_empty() {
            self.call_function(state, first, None, Some(object), window)?
        } else {
            let word =
                closed::field_read(self.b, object, sealed::Place::word(0, sealed::Held::Word));
            self.throw_arms(pc, word, &throws)?;
            match direct {
                true => self.call_function(state, first, None, Some(object), window)?,
                false => self.table_call(state, table, (word, targets), (object, window))?,
            }
        };
        self.conform(held, &self.returns_of(first), returns)
            .map(Some)
    }

    /// One table call of a method call on a union (`table_dispatch`): the table's entries by the class word `word`.
    pub(in crate::aot::residual) fn table_call(
        &mut self,
        state: &[Val],
        (first, entries, lowest): (u32, Vec<u32>, i64),
        (word, targets): (ir::Value, &[Target]),
        (object, window): (ir::Value, RegisterWindow),
    ) -> Result<Held, String> {
        self.note_call();
        let (_, signature) = self.declaration_of(first)?;
        let arguments = self.call_arguments(state, first, None, Some(object), window)?;
        let table = self.data.table(self.b, entries, self.module.pointer);
        let signature = self.b.import_signature(signature);
        let collects = self.targets_collect(targets);
        let result = code::table_call(
            self.b,
            (table, lowest),
            word,
            (signature, collects),
            &arguments,
        );
        self.reload_headers();
        self.call_held(first, &result)
    }

    /// The first method, the table's module function indices (one per class from the lowest class on) and the lowest
    /// class, where every target calls a method alike: see `table_dispatch`. A union whose calls are all one function
    /// returns that function with one entry.
    fn uniform_targets(&self, targets: &[Target]) -> Result<Option<(u32, Vec<u32>, i64)>, String> {
        let calls = call_targets(targets);
        let Some(first) = calls.first().map(|(_, function)| *function) else {
            return Ok(None);
        };
        if calls.iter().all(|(_, function)| *function == first) {
            return Ok(Some((first, vec![self.declaration_of(first)?.0], 0)));
        }
        if !self.tabled(targets, &calls, first) {
            return Ok(None);
        }
        let Some((lowest, highest)) = table_bounds(&calls) else {
            return Ok(None);
        };
        let mut entries = vec![self.declaration_of(first)?.0; (highest - lowest + 1) as usize];
        for (class, function) in calls {
            entries[(class - lowest) as usize] = self.declaration_of(function)?.0;
        }
        Ok(Some((first, entries, i64::from(lowest))))
    }

    /// Whether a method call's targets dispatch through a table: every class holds its class word, the table costs less
    /// than the compares (`ResidualDispatch::pick`), and each function is called alike as the first is (`alike`).
    fn tabled(&self, targets: &[Target], calls: &[(u32, u32)], first: u32) -> bool {
        // Every class must hold its class word: a class the union tells apart last needs none (`tag`).
        let tagged = targets
            .iter()
            .all(|target| self.module.analysis.is_tagged(target.class()));
        let functions = calls
            .iter()
            .map(|(_, function)| *function)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let pick = ResidualDispatch::pick(targets.len() as u64, functions as u64);
        pick != ResidualDispatch::Compares
            && tagged
            && calls
                .iter()
                .all(|(_, function)| self.alike(first, *function))
    }

    /// Whether a call of any of `targets` may collect (`collects`).
    pub(in crate::aot::residual) fn targets_collect(&self, targets: &[Target]) -> bool {
        targets
            .iter()
            .any(|target| matches!(target, Target::Call(_, function) if self.collects(*function)))
    }

    /// Whether a call of `function` is made as a call of `first` is: the same signature, parameters, object and
    /// return, no record, and no handler a throw of it would land in.
    pub(in crate::aot::residual) fn alike(&self, first: u32, function: u32) -> bool {
        let (Ok(a), Ok(b)) = (self.callee(first), self.callee(function)) else {
            return false;
        };
        let signatures = self.declaration_of(first).ok().map(|d| d.1)
            == self.declaration_of(function).ok().map(|d| d.1);
        let landing = b.throws != Val::Unset && self.handler(self.at).is_some();
        let params = a.params.len() == b.params.len()
            && a.params
                .iter()
                .zip(&b.params)
                .all(|(x, y)| held_alike(x, y));
        signatures
            && params
            && a.this.is_pointer() == b.this.is_pointer()
            && held_alike(&a.returns, &b.returns)
            && same_return(&a.returns, &b.returns)
            && !self.module.analysis.facts.bound(function)
            && !landing
    }
}

/// The class and closure of each target that calls one (`Target::Call`), in order.
fn call_targets(targets: &[Target]) -> Vec<(u32, u32)> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Call(class, function) => Some((*class, *function)),
            Target::Throws(_) => None,
        })
        .collect()
}

/// The lowest and highest class of a table's `calls`, where the table covers fewer than `TABLE_SPAN` classes from its
/// lowest and that lowest class fits the bias of its load displacement (`TABLE_BIAS_BITS`); `None` where it does not.
fn table_bounds(calls: &[(u32, u32)]) -> Option<(u32, u32)> {
    let lowest = calls
        .iter()
        .map(|(class, _)| *class)
        .min()
        .unwrap_or_default();
    let highest = calls
        .iter()
        .map(|(class, _)| *class)
        .max()
        .unwrap_or_default();
    (highest - lowest < TABLE_SPAN && lowest < TABLE_SPAN << TABLE_BIAS_BITS)
        .then_some((lowest, highest))
}

/// The classes of `targets` with no method.
fn throwing_classes(targets: &[Target]) -> Vec<u32> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Throws(class) => Some(*class),
            Target::Call(..) => None,
        })
        .collect()
}

/// Whether two return kinds conform alike: the same kind, or two integers, whose ranges are no part of the word a
/// call returns (`conform` leaves an integer's held word as it is).
fn same_return(a: &Val, b: &Val) -> bool {
    a == b || matches!((a, b), (Val::Int(_), Val::Int(_)))
}

/// Whether two kinds are held in the same words: a call passes or returns one as it would the other.
fn held_alike(a: &Val, b: &Val) -> bool {
    a.held_rank() == b.held_rank()
        && a.is_pointer() == b.is_pointer()
        && (*a == Val::Boolean) == (*b == Val::Boolean)
        && a.held_pair() == b.held_pair()
}
