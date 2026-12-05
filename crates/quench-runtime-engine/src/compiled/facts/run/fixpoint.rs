//! The fixpoint of `transfer` as a forward problem of `dataflow::solve`: the block rows, the flow
//! that joins and transfers them, and the analysis that stores the solved rows as facts.

use super::*;

/// A block's input as `solve` holds it: the row of the block led by `heads[block]`, its types
/// and the length relations the run keeps (empty where it tracks none).
#[derive(Clone, PartialEq)]
struct Row {
    block: usize,
    types: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]>,
    length_of: Vec<Option<Register>>,
    below: Vec<Option<Register>>,
    under: Vec<Option<Register>>,
    atmost: Vec<Option<Register>>,
    twice: Vec<Option<Register>>,
}

impl Row {
    fn of(block: usize, point: Point) -> Self {
        let Relations {
            length_of,
            below,
            under,
            atmost,
            twice,
            ..
        } = point.relations;
        Self {
            block,
            types: point.types,
            length_of,
            below,
            under,
            atmost,
            twice,
        }
    }

    /// The state on entry to the block: its relations name the registers their rows do.
    fn point(&self) -> Point {
        Point {
            types: self.types.clone(),
            relations: Relations::of_rows(
                self.length_of.clone(),
                self.below.clone(),
                self.under.clone(),
                self.atmost.clone(),
                self.twice.clone(),
            ),
        }
    }
}

/// The fixpoint of `transfer` as a forward problem of `dataflow::solve`. Its blocks are the PCs
/// a row may be held at, ascending, so the driver's lowest-first order is the bytecode's (the
/// lowest pending leader is the next in reverse postorder, but for backedges). A block runs to
/// the first instruction that does not continue to the next or whose next leads a block, as the
/// lowering does, so where it ends depends on its state: `transfer` records the edges it took,
/// each with its own state, the exception edges of the instructions it passed included, in the
/// order the rows join them (the jump target, the fallthrough, then each raise by PC).
struct FactFlow<'t, 'a, 's> {
    text: &'t Text<'a>,
    seeds: Seeds<'s>,
    heads: Vec<usize>,
    entry: Option<Point>,
    /// How often a join changed each block's row: past `WIDENING_ROUNDS` a range that grows widens,
    /// at a loop header alone (`headers`): a block inside the loop follows the header's finite rows
    /// exactly, so the branch that guards it keeps the bound it proves.
    rounds: Vec<Cell<u8>>,
    /// The blocks a backward edge reaches, each marked as its edge is taken.
    headers: Vec<Cell<bool>>,
    reached: quench_runtime::dataflow::BitSet,
    /// Join of the entry's backedge inputs, without the unknown external input.
    backedge: smallvec::SmallVec<[Type; INLINE_ANALYSIS_ITEMS]>,
    /// The edges the last `transfer` took: their target blocks, and each one's state and whether
    /// it is a backward edge, which `transfer_edge_at` hands over.
    targets: Vec<usize>,
    sends: RefCell<Vec<(Option<Row>, bool)>>,
    raised: smallvec::SmallVec<[(usize, usize, Point); 2]>,
}

impl FactFlow<'_, '_, '_> {
    fn block_of(&self, pc: usize) -> Option<usize> {
        self.heads.binary_search(&pc).ok()
    }

    /// The edge to `pc` in the state `point`, backward where `backward`. An edge past the end
    /// reaches no row.
    fn send(&mut self, pc: usize, point: Point, backward: bool) {
        if pc >= self.text.instructions.len() {
            return;
        }
        let block = self.block_of(pc);
        debug_assert!(block.is_some(), "an edge's target PC {pc} leads no block");
        let Some(block) = block else { return };
        self.targets.push(block);
        self.sends
            .get_mut()
            .push((Some(Row::of(block, point)), backward));
    }

    /// The jump at `pc` to `target`, and the fallthrough of a conditional one, each edge in the
    /// state it proves.
    // HAND-WRITTEN [Meaning CompareJump]
    // Why: tests CompareJump meaning by hand to refine the two edges of a comparison jump.
    // Delete by: a refines query on the staged CompareJump row (staged/ rows) replaces this check and the edge refinement.
    fn branch(&mut self, (pc, target): (usize, usize), mut point: Point) {
        let text = self.text;
        let instruction = text.instructions[pc];
        let conditional =
            instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump;
        let comparison = quench_runtime::staged::meaning_facts::is_compare_jump(instruction);
        // Only a comparison refines its edges apart; any other conditional jump sends one state
        // both ways.
        let refines = conditional && comparison;
        let mut following = refines.then(|| point.clone());
        if comparison {
            point.refine(text.constants, instruction, false);
            if let Some(following) = following.as_mut() {
                following.refine(text.constants, instruction, true);
            }
        }
        if target == text.entry && target <= pc {
            self.join_backedge(&point.types);
        }
        match following {
            Some(following) => {
                self.send(target, point, target <= pc);
                self.send(pc + 1, following, false);
            }
            None if conditional => {
                self.send(target, point.clone(), target <= pc);
                self.send(pc + 1, point, false);
            }
            None => self.send(target, point, target <= pc),
        }
    }

    /// The join of the entry's backedge inputs, without the unknown external input.
    fn join_backedge(&mut self, types: &[Type]) {
        if self.backedge.is_empty() {
            self.backedge.extend_from_slice(types);
            return;
        }
        for (known, incoming) in self.backedge.iter_mut().zip(types) {
            *known = known.join(*incoming);
        }
    }

    /// What a join that `changed` the row of `block` does beside: it counts toward the block's
    /// widening, and a block a previous body left at forgets its types.
    fn joined(&self, row: &mut Row, changed: bool) {
        if !changed {
            return;
        }
        let rounds = &self.rounds[row.block];
        rounds.set(rounds.get().saturating_add(1));
        if self
            .seeds
            .model
            .is_some_and(|model| model.generic.contains(&self.heads[row.block]))
        {
            row.types.fill(Type::ANY);
        }
    }

    /// Sends the states a block's run leaves with: its fall-through or branch, or its table's entries.
    fn send_exit(&mut self, ended: (usize, Flow), point: Point, text: &Text) {
        match ended {
            (_, Flow::Leaves) => {}
            (last, Flow::Next) => self.send(last + 1, point, false),
            (last, Flow::To(target)) => self.branch((last, target), point),
            (last, Flow::Table) => {
                for entry in
                    quench_runtime::bytecode::branch_table_entries(last, text.instructions[last])
                {
                    self.send(entry, point.clone(), entry <= last);
                }
            }
        }
    }
}

impl quench_runtime::dataflow::Dataflow for FactFlow<'_, '_, '_> {
    type State = Row;

    fn blocks(&self) -> usize {
        self.heads.len()
    }

    fn edges(&self, _block: usize) -> &[usize] {
        &self.targets
    }

    fn entry_state(&self, block: usize) -> Option<Row> {
        if self.heads[block] != self.text.entry {
            return None;
        }
        let point = self.entry.clone()?;
        Some(self.admit(block, Row::of(block, point)))
    }

    fn admit(&self, block: usize, mut incoming: Row) -> Row {
        hold_contracts(self.seeds.contracts, self.heads[block], &mut incoming.types);
        self.joined(&mut incoming, true);
        incoming
    }

    fn join(&self, into: &mut Row, incoming: &Row) -> bool {
        let block = into.block;
        let widening = self.headers[block].get() && self.rounds[block].get() >= WIDENING_ROUNDS;
        let mut changed = join_types(&mut into.types, &incoming.types, widening);
        changed |= meet_relations(
            [
                &mut into.length_of,
                &mut into.below,
                &mut into.under,
                &mut into.atmost,
                &mut into.twice,
            ],
            [
                incoming.length_of.as_slice(),
                incoming.below.as_slice(),
                incoming.under.as_slice(),
                incoming.atmost.as_slice(),
                incoming.twice.as_slice(),
            ],
        );
        changed |= hold_contracts(self.seeds.contracts, self.heads[block], &mut into.types);
        self.joined(into, changed);
        changed
    }

    fn transfer(&mut self, block: usize, state: &Row) -> Row {
        let (text, seeds) = (self.text, self.seeds);
        self.targets.clear();
        self.sends.get_mut().clear();
        let mut point = state.point();
        let mut raised = std::mem::take(&mut self.raised);
        let reached = &mut self.reached;
        let ended = run_block(&mut point, text, seeds, self.heads[block], |pc, state| {
            reached.insert(pc);
            let first = text.raises.partition_point(|raise| raise.0 < pc);
            for &(_, target, bound) in text.raises[first..]
                .iter()
                .take_while(|raise| raise.0 == pc)
            {
                let mut caught = state.clone();
                if let Some(register) = bound {
                    set(&mut caught.types, register, Type::ANY);
                    caught.relations.kill(register);
                }
                raised.push((pc, target, caught));
            }
        });
        self.send_exit(ended, point, text);
        for (pc, target, caught) in raised.drain(..) {
            self.send(target, caught, target <= pc);
        }
        self.raised = raised;
        // The edges carry their own states (`transfer_edge_at`).
        Row {
            block,
            types: smallvec::SmallVec::new(),
            length_of: Vec::new(),
            below: Vec::new(),
            under: Vec::new(),
            atmost: Vec::new(),
            twice: Vec::new(),
        }
    }

    fn transfer_edge_at(&self, _block: usize, index: usize, _out: &Row) -> Row {
        let (row, backward) = std::mem::take(&mut self.sends.borrow_mut()[index]);
        let row = row.expect("each edge is taken once per transfer");
        if backward {
            self.headers[row.block].set(true);
        }
        row
    }
}

/// `analyze` over `text`.
pub(crate) fn analyze_text(text: &Text<'_>, initial: &[Type], seeds: Seeds<'_>) -> Facts {
    let length = text.instructions.len();
    let heads = heads(text);
    let blocks = heads.len();
    let mut flow = FactFlow {
        text,
        seeds,
        entry: (text.entry < length).then(|| Point::entering(initial, seeds)),
        rounds: (0..blocks).map(|_| Cell::new(0)).collect(),
        headers: (0..blocks).map(|_| Cell::new(false)).collect(),
        reached: quench_runtime::dataflow::BitSet::with_capacity(length),
        backedge: smallvec::SmallVec::new(),
        targets: Vec::new(),
        sends: RefCell::new(Vec::new()),
        raised: smallvec::SmallVec::new(),
        heads,
    };
    let rows = quench_runtime::dataflow::solve(&mut flow);
    let mut facts = Facts::new(length, initial.len());
    facts.reached = flow.reached;
    facts.backedge = flow.backedge;
    for (row, pc) in rows.into_iter().zip(flow.heads) {
        let Some(row) = row else { continue };
        facts.store_row(
            pc,
            &row.types,
            [
                &row.length_of,
                &row.below,
                &row.under,
                &row.atmost,
                &row.twice,
            ],
        );
    }
    facts
}
