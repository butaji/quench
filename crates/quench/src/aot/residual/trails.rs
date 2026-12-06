//! Relations between int registers (`Le`): `x <= y + c` at a point of a residual function. The table is data beside the
//! register values (`LeTable`, one per pc, as `states`): a row is established where a register is copied from another
//! (`copy`) or where a loop head's entry bounds it (`candidates`), moves with the `++` or `--` of either side (`settle`),
//! survives a join only where both arms hold it (`FactTable::join`), and is dropped where its bound grows across a back
//! edge, so the loop's fixpoint ends. A store or read is in bounds where its index is related by `c <= 0` to a register
//! that is `Below` the array's length (`in_bounds`).
use super::kinds::{Context, Val};
use super::ops::loaded_local;
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::meaning;
use quench_runtime::typed_ir::IntRange;

/// The largest `c` of a row that keeps `x` below `y`'s bound: `x <= y + c` with `c` at most 0.
const BELOW_BY: i32 = 0;
/// How far a `++` (or `--`) moves an int's value.
const STEP: i32 = 1;

/// `x <= y + c`: register `x` is at most register `y` plus `c`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Le {
    x: u16,
    y: u16,
    c: i32,
}

impl LeTable {
    /// The rows with each register renamed to its `column`; `None` where a row names a register `column` drops. The
    /// renaming keeps the registers' order, so the rows stay sorted.
    pub(super) fn renamed(&self, column: &[Option<u16>]) -> Option<Self> {
        let renamed = |register: u16| *column.get(usize::from(register))?;
        self.0
            .iter()
            .map(|row| {
                Some(Le {
                    x: renamed(row.x)?,
                    y: renamed(row.y)?,
                    c: row.c,
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(Self)
    }
}

/// A table of facts a point holds: the lattice its arms join in (`join`), and how a loop's head widens it (`widen`).
pub(super) trait FactTable: Sized {
    /// The facts both arms hold.
    fn join(&self, other: &Self) -> Self;
    /// `self`, a join at a loop's head whose previous table is `previous`: the facts that grew past `previous` are dropped,
    /// so the loop's fixpoint ends.
    fn widen(self, previous: &Self) -> Self;
}

/// The rows of one point, sorted by `(x, y)`, at most one per pair: the relations `x <= y + c` that hold there.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct LeTable(Vec<Le>);

impl FactTable for LeTable {
    /// The rows both arms hold, with the larger `c`.
    fn join(&self, other: &Self) -> Self {
        Self(
            self.0
                .iter()
                .filter_map(|row| {
                    let at = other
                        .0
                        .binary_search_by_key(&(row.x, row.y), |other| (other.x, other.y))
                        .ok()?;
                    Some(Le {
                        c: row.c.max(other.0[at].c),
                        ..*row
                    })
                })
                .collect(),
        )
    }

    /// The rows whose `c` did not grow past `previous`'s.
    fn widen(mut self, previous: &Self) -> Self {
        self.0.retain(|row| {
            previous
                .0
                .binary_search_by_key(&(row.x, row.y), |old| (old.x, old.y))
                .is_ok_and(|at| row.c <= previous.0[at].c)
        });
        self
    }
}

impl LeTable {
    /// Adds `x <= y + c`, keeping the least `c` where the pair already has a row.
    fn add(&mut self, x: u16, y: u16, c: i32) {
        if x == y {
            return;
        }
        match self.0.binary_search_by_key(&(x, y), |row| (row.x, row.y)) {
            Ok(at) => self.0[at].c = self.0[at].c.min(c),
            Err(at) => self.0.insert(at, Le { x, y, c }),
        }
    }

    /// Whether `other` holds each row of `self` with a `c` no larger: both sorted by `(x, y)`, walked once.
    fn covered_by(&self, other: &Self) -> bool {
        let mut others = other.0.iter();
        self.0.iter().all(|row| {
            others
                .find(|candidate| (candidate.x, candidate.y) >= (row.x, row.y))
                .is_some_and(|candidate| {
                    (candidate.x, candidate.y) == (row.x, row.y) && candidate.c <= row.c
                })
        })
    }

    /// Whether no row holds.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Drops every row that names `register`.
    fn forget(&mut self, register: u16) {
        self.0.retain(|row| row.x != register && row.y != register);
    }

    /// Moves the rows of `register` by its `++` (`step` +1) or `--` (`step` -1): `register <= y + c` becomes `c + step`,
    /// and `x <= register + c` becomes `c - step`.
    fn step(&mut self, register: u16, step: i32) {
        for row in &mut self.0 {
            if row.x == register {
                row.c += step;
            }
            if row.y == register {
                row.c -= step;
            }
        }
    }

    /// Gives `dst`, which is `src` plus `step`, the rows of `src` shifted by it: `src <= y + c` gives `dst <= y + c + step`,
    /// and `x <= src + c` gives `x <= dst + c - step`. Called after `dst`'s rows are dropped.
    fn step_copy(&mut self, dst: u16, src: u16, step: i32) {
        let rows: Vec<Le> = self
            .0
            .iter()
            .filter(|row| row.x == src || row.y == src)
            .copied()
            .collect();
        for row in rows {
            if row.x == src {
                self.add(dst, row.y, row.c + step);
            } else {
                self.add(row.x, dst, row.c - step);
            }
        }
    }

    /// Gives `dst` what `src` holds: the rows of `src`, and the equality of the two.
    fn copy(&mut self, dst: u16, src: u16) {
        // A source no row names gives nothing: rows only start at a loop head, so the equality alone would carry none.
        let rows: Vec<Le> = self
            .0
            .iter()
            .filter(|row| row.x == src || row.y == src)
            .copied()
            .collect();
        if rows.is_empty() {
            return;
        }
        for row in rows {
            if row.x == src {
                self.add(dst, row.y, row.c);
            } else {
                self.add(row.x, dst, row.c);
            }
        }
        self.add(dst, src, 0);
        self.add(src, dst, 0);
    }

    /// The bounds `x` is at most: the `(y, c)` of each row `x <= y + c`.
    fn bounds(&self, x: u16) -> impl Iterator<Item = (u16, i32)> + '_ {
        self.0
            .iter()
            .filter(move |row| row.x == x)
            .map(|row| (row.y, row.c))
    }
}

/// The step `instruction` at `pc` gives `written` when it is `written++` (`+STEP`) or `written--` (`-STEP`): an `IncDec`
/// that writes `written` from `written`'s own value, which is `written` itself or a load of it (`loaded_local`).
pub(super) fn self_step(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    written: usize,
) -> Option<i32> {
    if !meaning::is_inc_dec(instruction) || usize::from(instruction.result_register()) != written {
        return None;
    }
    let source = instruction.register_b();
    let own = usize::from(source) == written || loaded_local(cx, pc, source) == Some(written);
    if !own {
        return None;
    }
    Some(if instruction.boolean_flag()? {
        -STEP
    } else {
        STEP
    })
}

/// The local register a store or a definition of a local slot names (past the registers).
pub(super) fn local_register(cx: &Context<'_>, instruction: WideInstruction) -> usize {
    cx.registers + usize::from(quench_runtime::staged::window_slot(instruction.imm()))
}

/// The registers a row of `rels` names that `instruction` writes, ascending: those whose value it changed between
/// `before` and `after`, and those it names as written (`named_writes`). A register no row names is left out, its
/// step or end being no change to the rows.
fn written(
    cx: &Context<'_>,
    instruction: WideInstruction,
    (before, after): (&[Val], &[Val]),
    rels: &LeTable,
) -> Vec<u16> {
    let named = named_writes(cx, instruction);
    let mut rowed = quench_runtime::bitset::BitSet::new(after.len());
    for row in &rels.0 {
        rowed.insert_growing(usize::from(row.x));
        rowed.insert_growing(usize::from(row.y));
    }
    rowed
        .iter()
        .filter(|at| before.get(*at) != after.get(*at) || named.contains(at))
        .map(|at| at as u16)
        .collect()
}

/// The registers `instruction` names as written: its results, its numeric local target, and the local slot it stores
/// or initializes.
pub(super) fn named_writes(cx: &Context<'_>, instruction: WideInstruction) -> Vec<usize> {
    let mut written: Vec<usize> = instruction.written_registers().map(usize::from).collect();
    written.extend(instruction.numeric_local_target().map(usize::from));
    let traits = instruction.op().traits();
    if traits.has(Traits::STORES_LOCAL_SLOT) || traits.has(Traits::TDZ_INITIALIZE) {
        written.push(local_register(cx, instruction));
    }
    written
}

/// The `(dst, src)` an instruction copies: a store of a register into a local, or a load of a local into a register.
pub(super) fn copy(cx: &Context<'_>, instruction: WideInstruction) -> Option<(u16, u16)> {
    let (dst, src) = if instruction.op().traits().has(Traits::STORES_LOCAL_SLOT) {
        (
            local_register(cx, instruction),
            usize::from(instruction.register_a()),
        )
    } else if meaning::is_load_local(instruction) {
        (
            usize::from(instruction.result_register()),
            local_register(cx, instruction),
        )
    } else if meaning::is_move(instruction) || meaning::is_to_numeric(instruction) {
        // A number's ToNumeric is the number itself: an int's copy, as its `Move` (the key of `a[i++]` is one).
        (
            usize::from(instruction.result_register()),
            usize::from(instruction.register_b()),
        )
    } else {
        return None;
    };
    let (dst, src) = (u16::try_from(dst).ok()?, u16::try_from(src).ok()?);
    (dst != src).then_some((dst, src))
}

/// Settles the rows `rels` holds once `instruction` at `pc` has written the state `before` into `after`. Every register
/// it may write ends its rows, except where the write is that register's own `++` or `--`; a copy gives its target the
/// source's rows; a call may write the locals a closure captures, so it ends them all.
pub(super) fn settle(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    (before, after): (&[Val], &[Val]),
    rels: &mut LeTable,
) {
    if rels.is_empty() {
        return;
    }
    if meaning::is_call_record(instruction) {
        rels.0.clear();
        return;
    }
    for register in written(cx, instruction, (before, after), rels) {
        match self_step(cx, pc, instruction, usize::from(register)) {
            Some(step) => rels.step(register, step),
            None => rels.forget(register),
        }
    }
    if let Some((dst, src)) = copy(cx, instruction) {
        rels.forget(dst);
        rels.copy(dst, src);
    }
    if let Some((dst, src, step)) = increment(instruction) {
        rels.forget(dst);
        rels.step_copy(dst, src, step);
    }
}

/// The `(dst, src, step)` of an `IncDec` that writes `src` plus or minus `STEP` to another register `dst`.
pub(super) fn increment(instruction: WideInstruction) -> Option<(u16, u16, i32)> {
    if !meaning::is_inc_dec(instruction) {
        return None;
    }
    let (dst, src) = (instruction.result_register(), instruction.register_b());
    if dst == src {
        return None;
    }
    let step = if instruction.boolean_flag()? {
        -STEP
    } else {
        STEP
    };
    Some((dst, src, step))
}

/// The rows a loop head gets on entry: each indexed register `x` (`indexed`) that `entry` holds an int for gets a row
/// `x <= y + c` to each other register `y` that holds an int there, `c` the entry's gap (`x`'s largest value less `y`'s
/// least, which holds at entry whatever the values are). A gap past int32 is no row. The body keeps the ones it
/// re-derives (`FactTable::widen`): a `++` of `x` alone grows `c`, so only a counter stepping with `x` keeps its row.
fn candidates(indexed: &[usize], entry: &[Val], rels: &mut LeTable) {
    for &x in indexed {
        let Some(Val::Int(bound)) = entry.get(x) else {
            continue;
        };
        if bound.min < 0 {
            continue;
        }
        for (y, least) in entry.iter().enumerate() {
            let Val::Int(least) = least else {
                continue;
            };
            let gap = bound.max - least.min;
            if y == x {
                continue;
            }
            if let (Ok(x), Ok(y), Ok(c)) = (u16::try_from(x), u16::try_from(y), i32::try_from(gap))
            {
                rels.add(x, y, c);
            }
        }
    }
}

/// `state` with each int's range clipped by the rows of `rels`: `x <= y + c` bounds `x` by `y`'s largest value plus `c`,
/// so a counter a relation holds below another stops widening at that other's bound.
pub(super) fn narrowed<'s>(state: &'s [Val], rels: &LeTable) -> std::borrow::Cow<'s, [Val]> {
    let mut out = std::borrow::Cow::Borrowed(state);
    for row in &rels.0 {
        let (Some(x), Some(y)) = (state.get(usize::from(row.x)), state.get(usize::from(row.y)))
        else {
            continue;
        };
        let (Some(range), Some(bound)) = (x.range(), y.range()) else {
            continue;
        };
        let max = bound.max + i64::from(row.c);
        if max >= range.max || max < range.min {
            continue;
        }
        let clipped = IntRange { max, ..range };
        out.to_mut()[usize::from(row.x)] = match x {
            Val::Int(_) => Val::Int(clipped),
            Val::Below(bound, _) => Val::Below(*bound, clipped),
            _ => continue,
        };
    }
    out
}

/// Whether the index in register `key` is below the length of the array literal at `site`: the register is `Below` it, or
/// an int at least 0 that a row bounds by a register `Below` it with `c` at most `BELOW_BY`.
pub(super) fn in_bounds(
    state: &[Val],
    rels: &LeTable,
    key: u16,
    array: super::kinds::Bound,
) -> bool {
    let below = |register: u16| matches!(state.get(usize::from(register)), Some(Val::Below(at, _)) if *at == array);
    let nonnegative = state
        .get(usize::from(key))
        .and_then(Val::range)
        .is_some_and(|range| range.min >= 0);
    below(key) || (nonnegative && rels.bounds(key).any(|(y, c)| c <= BELOW_BY && below(y)))
}

/// The register a key was copied (or stepped) from by the `Move` or `IncDec` that last defined it before `pc` (whatever the register is: a
/// temporary's copy of a local's register carries the local's rows, `copy`). Only seeds the loop head's rows.
fn copy_source(cx: &Context<'_>, pc: usize, key: u16) -> Option<usize> {
    let code = cx.bodies.code(cx.function);
    let (_, def) = code[..pc]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, instruction)| instruction.defined_register() == Some(key))?;
    let copies =
        meaning::is_move(*def) || meaning::is_inc_dec(*def) || meaning::is_to_numeric(*def);
    copies.then(|| usize::from(def.register_b()))
}

/// The registers the function indexes an array with: each array access's key register, and the local it was loaded from
/// (`loaded_local`). Only these get rows at a loop head, so the rows stay sparse.
pub(super) fn indexed_keys(cx: &Context<'_>, code: &[WideInstruction]) -> Vec<usize> {
    let mut keys: Vec<usize> = code
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| {
            let key = if instruction.op().stores_element() {
                instruction.register_c()
            } else if meaning::is_get_index(*instruction) {
                instruction.operand_c().register_index()?
            } else {
                return None;
            };
            Some(
                loaded_local(cx, pc, key)
                    .into_iter()
                    .chain(copy_source(cx, pc, key))
                    .chain([usize::from(key)]),
            )
        })
        .flatten()
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The loop heads of a function (the targets of its back edges), with the indexed registers `candidates` gives their rows.
pub(super) struct Heads {
    bits: Vec<u64>,
    indexed: Vec<usize>,
}

impl Heads {
    /// The loop heads of `code`, with the `indexed` registers its array accesses name.
    pub(super) fn new(code: &[WideInstruction], indexed: Vec<usize>) -> Self {
        let mut bits = vec![0; code.len().div_ceil(u64::BITS as usize)];
        for (pc, instruction) in code.iter().enumerate() {
            quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| {
                if next <= pc {
                    bits[next / u64::BITS as usize] |= 1 << (next % u64::BITS as usize);
                }
            });
        }
        Self { bits, indexed }
    }

    /// The indexed registers, if `head` is a loop head.
    fn of_head(&self, head: usize) -> Option<&[usize]> {
        let set = self.bits[head / u64::BITS as usize] & (1 << (head % u64::BITS as usize)) != 0;
        set.then_some(self.indexed.as_slice())
    }

    /// The rows the edge `pc -> next` brings to `next`, whose rows so far are `previous` (none on the first arrival): a
    /// forward edge into a loop head adds the head's entry rows (`candidates`); a back edge widens the head's rows, which
    /// the body must re-derive. `None` where the rows are `previous`'s, unchanged.
    pub(super) fn arriving(
        &self,
        rels: &LeTable,
        state: &[Val],
        (pc, next): (usize, usize),
        previous: Option<&LeTable>,
    ) -> Option<LeTable> {
        let head = if next > pc { self.of_head(next) } else { None };
        let arriving = match head {
            Some(indexed) => {
                let mut arriving = rels.clone();
                candidates(indexed, state, &mut arriving);
                std::borrow::Cow::Owned(arriving)
            }
            None => std::borrow::Cow::Borrowed(rels),
        };
        let table = match previous {
            // The join (and a back edge's widening) keeps each row `previous` holds where the arriving one bounds it
            // no looser: it is `previous`, unchanged.
            Some(previous) if previous.covered_by(&arriving) => None,
            Some(previous) if next <= pc => Some(previous.join(&arriving).widen(previous)),
            Some(previous) => Some(previous.join(&arriving)),
            None => Some(arriving.into_owned()),
        };
        table.filter(|table| Some(table) != previous)
    }
}
