//! The cost of a residual term, per residual function: one execution of its body along its most
//! expensive branch (`worst`) and along its cheapest (`best`). A call to another residual function
//! is `calls 1` (calls are not inlined). A call to the function itself is a loop's back edge: it
//! is not counted, so a loop's `worst` is its cost per iteration. A call to a function whose origin
//! is a generic Lua operation (`lua-*`) is flagged generic.

mod span;

use std::marker::PhantomData;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::cost::{CALL, Cost};
use crate::kernel;
use crate::residual::definitions;
use crate::term::{NodeRef, Store, Sym, T};
use span::{Priced, Pricing, Span};

/// Origins with this prefix are generic Lua operations (`lua-index`, `lua-call`, ...).
pub const GENERIC_PREFIX: &str = "lua-";
/// Bytes of the closure object an `fn` form allocates.
pub const CLOSURE_BYTES: u64 = 32;

const BRANCH: Cost = Cost {
    branches: 1,
    ..Cost::ZERO
};
const CLOSURE: Cost = Cost {
    allocs: 1,
    alloc_bytes: CLOSURE_BYTES,
    ..Cost::ZERO
};

/// The cost of one residual function, with what it calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnCost {
    pub name: Sym,
    /// One execution along the most expensive branch (self calls excluded).
    pub worst: Cost,
    /// One execution along the cheapest branch.
    pub best: Cost,
    /// The same paths priced: Ir and bytes from the kernel rows' prices.
    pub worst_priced: Priced,
    pub best_priced: Priced,
    /// The kernel rows the body calls, one entry per site (the code its run touches).
    pub rows: Vec<&'static str>,
    /// Calls to the function itself: nonzero makes it a loop, and `worst` its cost per iteration.
    pub self_calls: u64,
    /// The residual functions it calls directly, one entry per call site.
    pub calls: Vec<Sym>,
    /// The calls among `calls` to generic Lua operations.
    pub generic: Vec<Sym>,
    /// Rows in the body whose work depends on operand sizes (bytes ops, tuples, allocations by
    /// size), counted once per site.
    pub variable: u64,
}

impl FnCost {
    /// Whether the function calls itself.
    #[must_use]
    pub fn is_loop(&self) -> bool {
        self.self_calls > 0
    }
}

/// Costs every residual function of `code` (`(do (define f (fn params body)) ... main)`).
/// `origins` names what each function specializes (`pipeline`'s report).
#[must_use]
pub fn of_residual(st: &Store, code: T, origins: &FxHashMap<Sym, String>) -> Vec<FnCost> {
    let defs = definitions(st, code);
    let defined: FxHashSet<Sym> = defs.iter().map(|&(s, _)| s).collect();
    defs.iter()
        .map(|&(name, f)| function(st, &defined, origins, name, f))
        .collect()
}

/// The residual functions `main` (the last form of `code`) calls, one entry per call site.
#[must_use]
pub fn main_calls(st: &Store, code: T, origins: &FxHashMap<Sym, String>) -> Vec<Sym> {
    let defined: FxHashSet<Sym> = definitions(st, code).iter().map(|&(s, _)| s).collect();
    let Some(&main) = st.items(code).and_then(|items| items.last()) else {
        return Vec::new();
    };
    let mut walk: Walk<()> = Walk {
        st,
        defined: &defined,
        origins,
        me: None,
        self_calls: 0,
        calls: Vec::new(),
        generic: Vec::new(),
        variable: 0,
        rows: None,
        pricing: PhantomData,
    };
    walk.expr(main);
    walk.calls
}

/// The entries a static walk of the call graph predicts for each function, with no run. `main`
/// enters each function once per call site it has, and a function enters its callees once per call
/// site (self calls are loop iterations, not entries). Every site is assumed to run once per entry
/// of its caller, so a branch or a loop's trip count is where a run departs from the prediction.
/// A call cycle contributes nothing on its back edge.
#[must_use]
pub fn predicted_entries(costs: &[FnCost], main: &[Sym]) -> Vec<u64> {
    let index: FxHashMap<Sym, usize> = costs.iter().enumerate().map(|(i, c)| (c.name, i)).collect();
    let mut callers: Vec<Vec<usize>> = vec![Vec::new(); costs.len()];
    for (i, c) in costs.iter().enumerate() {
        for callee in c.calls.iter().filter_map(|s| index.get(s)) {
            callers[*callee].push(i);
        }
    }
    let mut from_main = vec![0u64; costs.len()];
    for s in main {
        if let Some(&j) = index.get(s) {
            from_main[j] += 1;
        }
    }
    let mut visits = vec![Visit::New; costs.len()];
    (0..costs.len()).map(|i| predict(i, &callers, &from_main, &mut visits)).collect()
}

/// A function's state in the entry count's depth-first walk: a caller cycle counts once.
#[derive(Clone, Copy)]
enum Visit {
    New,
    Open,
    Done(u64),
}

/// The predicted entries of function `i`: its direct entries from `main`, plus its callers' entries.
fn predict(i: usize, callers: &[Vec<usize>], from_main: &[u64], visits: &mut [Visit]) -> u64 {
    match visits[i] {
        Visit::Done(known) => return known,
        Visit::Open => return 0,
        Visit::New => visits[i] = Visit::Open,
    }
    let from_callers: u64 = callers[i].iter().map(|&c| predict(c, callers, from_main, visits)).fold(0, u64::saturating_add);
    let total = from_main[i].saturating_add(from_callers);
    visits[i] = Visit::Done(total);
    total
}

/// What one entry of a function costs: along its dearest path and its cheapest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub worst: Cost,
    pub best: Cost,
}

impl Entry {
    /// The expected cost of an entry: the midpoint of its two paths (the fit's feature).
    #[must_use]
    pub fn expected(&self) -> Cost {
        self.worst.midpoint(self.best)
    }
}

/// The cost of one entry of a function whose body is `body`. A residual call is one call site
/// (its callee's entries are counted on the callee).
#[must_use]
pub fn entry_cost(st: &Store, body: T) -> Entry {
    let defined = FxHashSet::default();
    let origins = FxHashMap::default();
    let mut walk: Walk<()> = Walk {
        st,
        defined: &defined,
        origins: &origins,
        me: None,
        self_calls: 0,
        calls: Vec::new(),
        generic: Vec::new(),
        variable: 0,
        rows: None,
        pricing: PhantomData,
    };
    let span = walk.expr(body);
    Entry { worst: span.worst, best: span.best }
}

/// The number of term nodes in `t`: the size of its printed code.
#[must_use]
pub fn size(st: &Store, t: T) -> u64 {
    match st.items(t) {
        Some(items) => 1 + items.iter().map(|&i| size(st, i)).sum::<u64>(),
        None => 1,
    }
}

fn function(
    st: &Store,
    defined: &FxHashSet<Sym>,
    origins: &FxHashMap<Sym, String>,
    name: Sym,
    f: T,
) -> FnCost {
    let mut walk: Walk<Priced> = Walk {
        st,
        defined,
        origins,
        me: Some(name),
        self_calls: 0,
        calls: Vec::new(),
        generic: Vec::new(),
        variable: 0,
        rows: Some(Vec::new()),
        pricing: PhantomData,
    };
    let body = st.items(f).and_then(|i| i.get(2).copied()).unwrap_or(f);
    let span = walk.expr(body);
    FnCost {
        name,
        worst: span.worst,
        best: span.best,
        worst_priced: span.worst_priced,
        best_priced: span.best_priced,
        rows: walk.rows.unwrap_or_default(),
        self_calls: walk.self_calls,
        calls: walk.calls,
        generic: walk.generic,
        variable: walk.variable,
    }
}

/// The walk over one function's body.
struct Walk<'a, P: Pricing> {
    st: &'a Store,
    /// Every residual function's name.
    defined: &'a FxHashSet<Sym>,
    /// What each residual function specializes.
    origins: &'a FxHashMap<Sym, String>,
    /// The function being costed (`None` when its body is costed alone).
    me: Option<Sym>,
    self_calls: u64,
    calls: Vec<Sym>,
    generic: Vec<Sym>,
    variable: u64,
    /// The kernel rows called, when the report wants them (`None` when the walk only prices a body).
    rows: Option<Vec<&'static str>>,
    pricing: PhantomData<P>,
}

impl<P: Pricing> Walk<'_, P> {
    fn expr(&mut self, e: T) -> Span<P> {
        match self.st.node(e) {
            NodeRef::List(items) if !items.is_empty() => self.form(items),
            _ => Span::ZERO,
        }
    }

    fn seq(&mut self, forms: &[T]) -> Span<P> {
        forms
            .iter()
            .fold(Span::ZERO, |acc, &e| acc.then(self.expr(e)))
    }

    fn form(&mut self, items: &[T]) -> Span<P> {
        let st = self.st;
        let Some((&head, args)) = items.split_first() else {
            return Span::ZERO;
        };
        match st.as_sym(head).map(|s| st.name(s)) {
            Some("quote") => Span::ZERO,
            Some("let") => self.let_form(args),
            Some("if") => self.if_form(args),
            Some("do" | "reset") => self.seq(args),
            Some("shift") => args
                .get(1)
                .map_or(Span::ZERO, |&body| self.expr(body))
                .then(Span::of(BRANCH)),
            Some("fn") => Span::of(CLOSURE),
            _ => self.call(head, args),
        }
    }

    /// `(let ((name init) ...) body)`: the initializers, then the body.
    fn let_form(&mut self, args: &[T]) -> Span<P> {
        let st = self.st;
        let &[bindings, body] = args else {
            return Span::ZERO;
        };
        let mut span = Span::ZERO;
        for &pair in st.items(bindings).unwrap_or(&[]) {
            if let Some(&[_, init]) = st.items(pair) {
                span = span.then(self.expr(init));
            }
        }
        span.then(self.expr(body))
    }

    /// `(if test then else?)`: the test, a branch, and the dearer or cheaper arm.
    fn if_form(&mut self, args: &[T]) -> Span<P> {
        let [test, then, rest @ ..] = args else {
            return Span::ZERO;
        };
        let test = self.expr(*test).then(Span::of(BRANCH));
        let taken = self.expr(*then);
        let other = rest.first().map_or(Span::ZERO, |&e| self.expr(e));
        test.then(Span::either(taken, other))
    }

    /// `(head args...)`: a residual call, a kernel row, or a call of a computed value.
    fn call(&mut self, head: T, args: &[T]) -> Span<P> {
        let st = self.st;
        let arguments = self.seq(args);
        let Some(s) = st.as_sym(head) else {
            return self.expr(head).then(arguments).then(Span::of(CALL));
        };
        if self.defined.contains(&s) {
            return self.residual_call(s).then(arguments);
        }
        match kernel::lookup(st, s) {
            Some(p) => {
                let row = p.cost();
                self.variable += u64::from(row.variable);
                if let Some(rows) = &mut self.rows {
                    rows.push(p.name);
                }
                Span::of_row(row).then(arguments)
            }
            None => Span::of(CALL).then(arguments),
        }
    }

    fn residual_call(&mut self, s: Sym) -> Span<P> {
        if Some(s) == self.me {
            self.self_calls += 1;
            return Span::ZERO;
        }
        self.calls.push(s);
        if self
            .origins
            .get(&s)
            .is_some_and(|o| o.starts_with(GENERIC_PREFIX))
        {
            self.generic.push(s);
        }
        Span::of(CALL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::Cost;
    use crate::read::read;

    /// A residual with a loop (`count`), a call to a generic helper (`index`) and a plain caller.
    const RESIDUAL: &str = "(do
        (define index (fn (x) (load x 0)))
        (define caller (fn (x) (index x)))
        (define count (fn (n) (if (< n 10) (count (+ n 1)) (list n))))
        (count 0))";

    /// The residual `src`, costed with the function `name` originating from `origin`.
    fn costs_of(src: &str, name: &str, origin: &str) -> (Store, Vec<FnCost>) {
        let mut store = Store::new();
        let code = read(&mut store, src).expect("the residual reads");
        let mut origins = FxHashMap::default();
        let helper = store.sym(name);
        origins.insert(helper, origin.to_owned());
        let costs = of_residual(&store, code, &origins);
        (store, costs)
    }

    fn named<'a>(store: &Store, costs: &'a [FnCost], name: &str) -> &'a FnCost {
        costs
            .iter()
            .find(|c| store.name(c.name) == name)
            .expect("the function is costed")
    }

    #[test]
    fn loop_costs_its_body_per_iteration() {
        let (store, costs) = costs_of(RESIDUAL, "index", "lua-index");
        let count = named(&store, &costs, "count");
        assert!(count.is_loop());
        assert_eq!(count.self_calls, 1);
        assert!(
            count.calls.is_empty(),
            "a self call is a back edge, not a call"
        );
        assert_eq!(
            count.worst,
            Cost {
                ops: 2,
                branches: 1,
                allocs: 1,
                alloc_bytes: 8,
                ..Cost::ZERO
            }
        );
        assert_eq!(
            count.best,
            Cost {
                ops: 2,
                branches: 1,
                ..Cost::ZERO
            }
        );
        assert_eq!(
            count.variable, 1,
            "the tuple in the exit branch is a variable row"
        );
    }

    #[test]
    fn calls_are_counted_and_generic_ones_flagged() {
        let (store, costs) = costs_of(RESIDUAL, "index", "lua-index");
        let index = named(&store, &costs, "index");
        assert_eq!(
            index.worst,
            Cost {
                loads: 1,
                ..Cost::ZERO
            }
        );
        assert!(!index.is_loop());
        let caller = named(&store, &costs, "caller");
        assert_eq!(
            caller.worst,
            Cost {
                calls: 1,
                ..Cost::ZERO
            }
        );
        assert_eq!(caller.calls.len(), 1);
        assert_eq!(caller.generic.len(), 1, "a call to lua-index is generic");
        assert_eq!(store.name(caller.generic[0]), "index");
    }

    #[test]
    fn branches_pick_the_dearer_and_the_cheaper_arm() {
        let src = "(do (define f (fn (x) (if x (load x 0) (+ x 1)))) (f 1))";
        let (store, costs) = costs_of(src, "f", "f");
        let f = named(&store, &costs, "f");
        assert_eq!(
            f.worst,
            Cost {
                branches: 1,
                loads: 1,
                ..Cost::ZERO
            }
        );
        assert_eq!(
            f.best,
            Cost {
                branches: 1,
                ops: 1,
                ..Cost::ZERO
            }
        );
    }
}
