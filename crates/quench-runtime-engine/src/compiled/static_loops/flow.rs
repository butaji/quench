use super::*;

impl Constants {
    pub(super) fn at(&self, pc: usize) -> Option<&[Option<Value>]> {
        let block = self.heads.binary_search(&pc).ok()?;
        self.rows[block].as_deref()
    }
}

/// `constants` as a forward problem of `dataflow::solve`. Blocks start at the region's leaders
/// and at every admission marker, so a marker's alternative edge leaves from the head of its
/// own block carrying the block's input, the row before the frame's entry rewrites it.
pub(super) struct ConstantFlow<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) unit: &'a Unit,
    pub(super) instructions: &'a [WideInstruction],
    pub(super) registers: usize,
    pub(super) entry: Option<usize>,
    /// Each block's first instruction, ascending, and one past its last.
    pub(super) heads: Vec<usize>,
    pub(super) ends: Vec<usize>,
    /// Each block's successors at `successor_starts[block]..[block + 1]`.
    pub(super) successors: Vec<usize>,
    pub(super) successor_starts: Vec<usize>,
    /// The frame a block's head admits, when its head is a marker, and that frame's
    /// alternative block with whether the block also reaches it by its own control.
    pub(super) frames: Vec<Option<(usize, Option<(usize, bool)>)>>,
    /// The input of the block `transfer` last ran, which a marker's alternative edge carries.
    pub(super) input: Row,
    /// Once the flow is solved, the residual computations `transfer` meets whose every input is
    /// Static (`static_input_row`): the Jones census (`static_rows`), off while solving.
    pub(super) census: Option<Vec<(usize, Option<bool>)>>,
}

impl quench_runtime::dataflow::Dataflow for ConstantFlow<'_> {
    type State = Row;

    fn blocks(&self) -> usize {
        self.heads.len()
    }

    fn edges(&self, block: usize) -> &[usize] {
        &self.successors[self.successor_starts[block]..self.successor_starts[block + 1]]
    }

    fn entry_state(&self, block: usize) -> Option<Row> {
        (self.entry == Some(block)).then(|| {
            let mut row = Row::new();
            row.resize(self.registers, None);
            row
        })
    }

    fn join(&self, into: &mut Row, incoming: &Row) -> bool {
        let mut changed = false;
        for (known, incoming) in into.iter_mut().zip(incoming) {
            if known.is_some() && known.map(Value::to_bits) != incoming.map(Value::to_bits) {
                *known = None;
                changed = true;
            }
        }
        changed
    }

    fn transfer(&mut self, block: usize, state: &Row) -> Row {
        let mut values = state.clone();
        let (head, end) = (self.heads[block], self.ends[block]);
        let mut from = head;
        if let Some((frame, alternative)) = self.frames[block] {
            if alternative.is_some() {
                self.input.clone_from(state);
            }
            let frame = self.unit.frames[frame];
            values[usize::from(frame.base)..usize::from(frame.base + frame.registers)]
                .fill(Some(Value::UNDEFINED));
            for (destination, source) in
                frame.passed_registers(self.program.function(frame.target.function as usize))
            {
                values[usize::from(destination)] = values[usize::from(source)];
            }
            from = head + 1;
        }
        for pc in from..end {
            if let Some(census) = self.census.as_mut()
                && static_input_row(self.program, &values, self.instructions[pc])
            {
                census.push((
                    pc,
                    decided_test(self.program, &values, self.instructions[pc]),
                ));
            }
            scalar(self.program, &mut values, self.instructions[pc]);
        }
        values
    }

    fn transfer_edge(&self, block: usize, target: usize, out: &Row) -> Row {
        match self.frames[block] {
            Some((_, Some((alternative, also_reached)))) if alternative == target => {
                let mut row = self.input.clone();
                if also_reached {
                    quench_runtime::dataflow::Dataflow::join(self, &mut row, out);
                }
                row
            }
            _ => out.clone(),
        }
    }
}

/// Whether the loop from `header` to `latch` (`(header, latch)`) has the shape a static
/// specialization takes: its exit lies past the latch, its body is scalar, no marker sits
/// inside it and no jump from outside enters it.
pub(super) fn loop_shape_admitted(
    program: &ResidualProgram,
    unit: &Unit,
    instructions: &[WideInstruction],
    (header, latch): (usize, usize),
    exit: usize,
) -> bool {
    if exit <= latch
        || !instructions[header + 1..latch]
            .iter()
            .copied()
            .all(|instruction| scalar_body(program, instruction))
        || unit.markers.iter().any(|pc| *pc > header && *pc < latch)
    {
        return false;
    }
    !instructions.iter().enumerate().any(|(pc, instruction)| {
        !(header..=latch).contains(&pc)
            && instruction.op().control_flow_layout().jumps()
            && (header + 1..=latch).contains(&(instruction.jump_target() as usize))
    })
}

/// Whether the loop's `condition` is decided by the constant rows at its header and latch:
/// true at the header and false at the latch.
pub(super) fn loop_test_decided(
    program: &ResidualProgram,
    known: &Constants,
    condition: WideInstruction,
    (header, latch): (usize, usize),
) -> bool {
    known
        .at(header)
        .and_then(|values| test(program, values, condition))
        == Some(true)
        && known
            .at(latch)
            .and_then(|values| test(program, values, condition))
            == Some(false)
}
