//! Statement compilation: switch lowering.

use super::*;

/// The factor by which a dense int switch's span may exceed its distinct label count: at
/// least half of the span must be labelled.
const DENSE_SWITCH_SPAN_FACTOR: i64 = 2;

impl FunctionCompiler<'_, '_> {
    /// The operand of `switch (typeof x)` whose every case is a string literal or `default`:
    /// each case then tests the index of its name among `TYPEOF_NAMES` against the index of
    /// `typeof x` (`UNARY_TYPEOF_INDEX`), which selects the same clause as comparing the two
    /// strings, and a literal no `typeof` yields matches nothing.
    pub(super) fn typeof_switch_operand<'s, 'a>(
        item: &'s SwitchStatement<'a>,
    ) -> Option<&'s Expression<'a>> {
        let mut discriminant = &item.discriminant;
        while let Expression::ParenthesizedExpression(parenthesized) = discriminant {
            discriminant = &parenthesized.expression;
        }
        let Expression::UnaryExpression(unary) = discriminant else {
            return None;
        };
        let literal_cases = item
            .cases
            .iter()
            .all(|case| matches!(&case.test, None | Some(Expression::StringLiteral(_))));
        (unary.operator == UnaryOperator::Typeof && literal_cases).then_some(&unary.argument)
    }

    /// The string constants of a switch whose every case test is a string literal, in case
    /// order, when there are enough of them that one selector (`StringCaseIndex`) beats a
    /// chain of comparisons.
    pub(super) fn string_switch_cases(item: &SwitchStatement<'_>) -> Option<Vec<Constant>> {
        const MINIMUM_CASES: usize = 4;
        let strings = item
            .cases
            .iter()
            .filter_map(|case| case.test.as_ref())
            .map(|test| match test {
                Expression::StringLiteral(literal) => {
                    Some(crate::compile::string::constant(literal))
                }
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        (strings.len() >= MINIMUM_CASES && strings.len() < usize::from(u16::MAX)).then_some(strings)
    }

    /// The labels of a switch whose tests are int literals (constant int32 Numbers, in case order, with the case index
    /// of each), when at least four of them cover a span of at most 1024 with at least half of it labelled. Any other
    /// test, a fraction or a larger Number, or a sparse set keeps the compare chain.
    pub(super) fn dense_int_switch_labels(item: &SwitchStatement<'_>) -> Option<Vec<(i32, usize)>> {
        const MINIMUM_CASES: usize = 4;
        const MAXIMUM_SPAN: i64 = 1024;
        let mut labels = Vec::new();
        for (index, case) in item.cases.iter().enumerate() {
            let Some(test) = &case.test else { continue };
            let Some(Constant::Number(number)) = binding_time::expression(test) else {
                return None;
            };
            if number.fract() != 0.0 || number < f64::from(i32::MIN) || number > f64::from(i32::MAX)
            {
                return None;
            }
            labels.push((number as i32, index));
        }
        if labels.len() < MINIMUM_CASES {
            return None;
        }
        let low = i64::from(labels.iter().map(|(label, _)| *label).min()?);
        let high = i64::from(labels.iter().map(|(label, _)| *label).max()?);
        let span = high - low + 1;
        let mut distinct: Vec<i32> = labels.iter().map(|(label, _)| *label).collect();
        distinct.sort_unstable();
        distinct.dedup();
        (span <= MAXIMUM_SPAN && distinct.len() as i64 * DENSE_SWITCH_SPAN_FACTOR >= span)
            .then_some(labels)
    }

    /// The selector and branch table of a dense int switch (`IntCaseIndex`, `WasmBranchTable`): one `Jump` per label slot
    /// in order, then the no-match `Jump` the selector's count names. Returns each slot's edge with its case (`None`
    /// where no label holds the slot) and the no-match edge.
    pub(super) fn dense_int_switch(
        &mut self,
        discriminant_binding: Atom,
        labels: &[(i32, usize)],
    ) -> (Vec<(usize, Option<usize>)>, usize) {
        let low = labels.iter().map(|(label, _)| *label).min().unwrap_or(0);
        let high = labels.iter().map(|(label, _)| *label).max().unwrap_or(0);
        let count = (i64::from(high) - i64::from(low) + 1) as u16;
        let discriminant = self.load_atom(discriminant_binding);
        let selector = self.reg();
        self.emit(Op::IntCaseIndex, selector, Register::from_raw(count), discriminant, low as u32);
        self.emit(
            Op::WasmBranchTable,
            selector,
            Register::from_raw(0),
            Register::from_raw(0),
            u32::from(count),
        );
        let mut edges = Vec::with_capacity(usize::from(count));
        for slot in 0..count {
            // The first case of a label holds it (`===` takes the first equal case).
            let value = low + i32::from(slot);
            let case = labels
                .iter()
                .find(|(label, _)| *label == value)
                .map(|(_, case)| *case);
            edges.push((
                self.emit(
                    Op::Jump,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                ),
                case,
            ));
        }
        (
            edges,
            self.emit(
                Op::Jump,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
        )
    }

    pub(super) fn switch_statement(&mut self, item: &SwitchStatement<'_>) {
        self.clear_statement_completion();
        let discriminant_binding = self.hidden_local("\0quench:switch-discriminant");
        let typeof_operand = Self::typeof_switch_operand(item);
        let discriminant = match typeof_operand {
            Some(argument) => self.typeof_index(argument),
            None => self.expression(&item.discriminant),
        };
        self.store_atom(discriminant_binding, discriminant);
        self.push_switch_lexical_scope(&item.cases);
        for case in &item.cases {
            self.emit_hoisted(&case.consequent);
        }
        let (case_edges, dense_edges, no_match) =
            self.switch_case_edges(item, typeof_operand, discriminant_binding);
        self.push_control(ControlKind::Switch, None);
        let mut targets = Vec::with_capacity(item.cases.len());
        for case in &item.cases {
            targets.push(self.code.len() as u32);
            self.statements(&case.consequent);
        }
        let control = self.controls.pop().unwrap();
        let end = self.code.len() as u32;
        for (edge, target) in case_edges.into_iter().zip(&targets) {
            if let Some(edge) = edge {
                self.patch_to(edge, *target);
            }
        }
        self.patch_switch_fallbacks(item, &targets, no_match, dense_edges, end);
        self.patch_edges(&control.breaks, end);
        self.resolve_control_destinations(&control, end, None);
        self.pop_lexical_scope();
    }

    /// The case edges of a switch's tests: its string cases, its dense integer labels, or its
    /// comparisons, with the dense edges and the edge taken when no case matches.
    fn switch_case_edges(
        &mut self,
        item: &SwitchStatement<'_>,
        typeof_operand: Option<&Expression<'_>>,
        discriminant_binding: Atom,
    ) -> (Vec<Option<usize>>, Vec<(usize, Option<usize>)>, usize) {
        let mut case_edges = Vec::with_capacity(item.cases.len());
        let mut dense_edges = Vec::new();
        let string_cases = typeof_operand
            .is_none()
            .then(|| Self::string_switch_cases(item))
            .flatten();
        let int_labels = typeof_operand
            .is_none()
            .then(|| Self::dense_int_switch_labels(item))
            .flatten();
        let no_match = if let Some(strings) = string_cases {
            let (edges, no_match) = self.string_case_edges(item, strings, discriminant_binding);
            case_edges = edges;
            no_match
        } else if let Some(labels) = int_labels {
            // Dense int labels: one selector finds the label's slot, a branch table enters its `Jump`.
            for _ in &item.cases {
                case_edges.push(None);
            }
            let (edges, no_match) = self.dense_int_switch(discriminant_binding, &labels);
            dense_edges = edges;
            no_match
        } else {
            let (edges, no_match) =
                self.comparison_case_edges(item, typeof_operand, discriminant_binding);
            case_edges = edges;
            no_match
        };
        (case_edges, dense_edges, no_match)
    }

    /// Patches the edge taken when no case matches and the dense edges to their cases: the
    /// `default` case when there is one, else the switch's end.
    fn patch_switch_fallbacks(
        &mut self,
        item: &SwitchStatement<'_>,
        targets: &[u32],
        no_match: usize,
        dense_edges: Vec<(usize, Option<usize>)>,
        end: u32,
    ) {
        let fallback = item
            .cases
            .iter()
            .position(|case| case.test.is_none())
            .map_or(end, |index| targets[index]);
        self.patch_to(no_match, fallback);
        for (edge, case) in dense_edges {
            self.patch_to(edge, case.map_or(fallback, |case| targets[case]));
        }
    }

    /// The case edges of a switch whose every test is a string literal: one selector finds the
    /// first case `===` the discriminant, and a table enters it.
    fn string_case_edges(
        &mut self,
        item: &SwitchStatement<'_>,
        strings: Vec<Constant>,
        discriminant_binding: Atom,
    ) -> (Vec<Option<usize>>, usize) {
        // Every test is a string literal, which evaluates to itself without effects: one
        // selector finds the first case `===` the discriminant, and a table enters it.
        let mut case_edges = Vec::with_capacity(item.cases.len());
        let count = strings.len();
        let start = self.owner.constant_run(strings);
        let discriminant = self.load_atom(discriminant_binding);
        let selector = self.reg();
        self.emit(
            Op::StringCaseIndex,
            selector,
            Register::from_raw(count as u16),
            discriminant,
            start,
        );
        self.emit(
            Op::WasmBranchTable,
            selector,
            Register::from_raw(0),
            Register::from_raw(0),
            count as u32,
        );
        for case in &item.cases {
            case_edges.push(case.test.as_ref().map(|_| {
                self.emit(
                    Op::Jump,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                )
            }));
        }
        let no_match = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        (case_edges, no_match)
    }

    /// The operand a case test compares against: a `typeof` switch's name index, a constant, or
    /// the test's value. `None` for a `typeof` case naming no type.
    fn case_test_operand(
        &mut self,
        typeof_operand: Option<&Expression<'_>>,
        test: &Expression<'_>,
    ) -> Option<Operand> {
        Some(match (typeof_operand, test) {
            (Some(_), Expression::StringLiteral(name)) => {
                let index = crate::bytecode::typeof_name_index(name.value.as_str())?;
                self.constant_operand(Constant::Number(index as f64))
            }
            _ => match binding_time::expression(test) {
                Some(constant) => self.constant_operand(constant),
                None => Operand::register(self.expression(test)),
            },
        })
    }

    /// The case edges of a switch whose tests are compared in turn against one loaded
    /// discriminant (`typeof` switches compare the index of their name instead).
    fn comparison_case_edges(
        &mut self,
        item: &SwitchStatement<'_>,
        typeof_operand: Option<&Expression<'_>>,
        discriminant_binding: Atom,
    ) -> (Vec<Option<usize>>, usize) {
        let mut case_edges = Vec::with_capacity(item.cases.len());
        // Every case test is an expression evaluated before any clause body runs, so no
        // statement boundary releases this register before the last test reads it: one load
        // serves every comparison, not one per case (`switch (node.kind)` with dozens of
        // cases tests them in turn).
        let discriminant = item
            .cases
            .iter()
            .any(|case| case.test.is_some())
            .then(|| self.load_atom(discriminant_binding));
        for case in &item.cases {
            case_edges.push(case.test.as_ref().and_then(|test| {
                let test = self.case_test_operand(typeof_operand, test)?;
                let discriminant =
                    discriminant.expect("a case with a test loaded the discriminant");
                // `!(d !== t)` is exactly `d === t`: one fused test selects the clause.
                Some(self.emit(
                    Op::JumpBinaryFalse,
                    Register::from_raw(BinaryOperator::StrictInequality as u16),
                    Register::from_raw(Operand::register(discriminant).0),
                    Register::from_raw(test.0),
                    0,
                ))
            }));
        }
        let no_match = self.emit(
            Op::Jump,
            Register::from_raw(0),
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        (case_edges, no_match)
    }
}
