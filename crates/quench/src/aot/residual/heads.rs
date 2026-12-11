//! A function's loop heads (the targets of its back edges) and the pcs one edge alone enters, read by each step of its
//! solve (`kinds::propagate`): a loop head takes the relations its entry proves (`candidates`), and a pc one edge enters
//! takes that edge's state with no join.

use super::kinds::Val;
use super::trails::{FactTable, LeTable};
use quench_runtime::bytecode::WideInstruction;

/// The loop heads of a function (the targets of its back edges), with the indexed registers `candidates` gives their rows,
/// and the pcs one edge alone enters (`entered_once`).
pub(super) struct Heads {
    bits: Vec<u64>,
    indexed: Vec<usize>,
    once: Vec<u64>,
}

impl Heads {
    /// The loop heads of `code`, with the `indexed` registers its array accesses name; the entry and the `handlers`'
    /// targets are entered besides the code's edges.
    pub(super) fn new(
        code: &[WideInstruction],
        handlers: impl Iterator<Item = usize>,
        indexed: Vec<usize>,
    ) -> Self {
        let words = code.len().div_ceil(u64::BITS as usize);
        let (mut bits, mut entered, mut again) =
            (vec![0; words], vec![0u64; words], vec![0u64; words]);
        let mut enter = |next: usize| {
            let (word, mask) = (next / u64::BITS as usize, 1 << (next % u64::BITS as usize));
            if let (Some(seen), Some(twice)) = (entered.get_mut(word), again.get_mut(word)) {
                *twice |= *seen & mask;
                *seen |= mask;
            }
        };
        enter(0);
        handlers.for_each(&mut enter);
        for (pc, instruction) in code.iter().enumerate() {
            quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| {
                if next <= pc {
                    bits[next / u64::BITS as usize] |= 1 << (next % u64::BITS as usize);
                }
                enter(next);
            });
        }
        let once = entered
            .iter()
            .zip(&again)
            .map(|(seen, twice)| seen & !twice)
            .collect();
        Self {
            bits,
            indexed,
            once,
        }
    }

    /// Whether one edge alone enters `pc`, so the state it brings is the state there, with nothing to join.
    pub(super) fn entered_once(&self, pc: usize) -> bool {
        self.once[pc / u64::BITS as usize] & (1 << (pc % u64::BITS as usize)) != 0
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
