//! Fractional-stencil helpers for the indexed compositions: source generation, probes, reference values and row checks.

use super::*;

pub(super) fn stencil_body(pattern: StencilPattern, block_steps: usize) -> String {
    let paired = pattern.paired();
    let scheduled = pattern.scheduled();
    let first = if pattern == StencilPattern::SuitePair {
        // The first component precedes the second component's index increments.
        "lastX = outX[current] = (x0[current] + a * (lastX + x[current] + x[above] + x[below])) * inverse;"
    } else {
        "lastX = outX[current] = (x0[current] + a * (lastX + x[++current] + x[++above] + x[++below])) * inverse;"
    };
    let second = if paired {
        "lastY = outY[current] = (y0[current] + a * (lastY + y[++current] + y[++above] + y[++below])) * inverse;"
    } else {
        ""
    };
    let body = if scheduled {
        // Both schedules contain the same statements and one loop branch per block.
        // Only their order changes; each stream owns independent cursors and carry.
        let x_step = "lastX = outX[currentX] = (x0[currentX] + a * (lastX + x[++currentX] + x[++aboveX] + x[++belowX])) * inverse;";
        let y_step = "lastY = outY[currentY] = (y0[currentY] + a * (lastY + y[++currentY] + y[++aboveY] + y[++belowY])) * inverse;";
        match pattern {
            StencilPattern::Blocked => format!(
                "{}{}",
                x_step.repeat(block_steps),
                y_step.repeat(block_steps)
            ),
            StencilPattern::Interleaved => format!("{x_step}{y_step}").repeat(block_steps),
            _ => unreachable!(),
        }
    } else {
        format!("{first}{second}")
    };
    body
}

pub(super) fn stencil_declarations(scheduled: bool, aliased: bool) -> (&'static str, &'static str) {
    let cursors = if scheduled {
        "var currentX = current, currentY = current, aboveX = above, aboveY = above, belowX = below, belowY = below;"
    } else {
        ""
    };
    let output = if aliased {
        "var outX = x, outY = y;"
    } else {
        "var outX = x.slice(), outY = y.slice();"
    };
    (cursors, output)
}

pub(super) fn stencil_source(pattern: StencilPattern, aliased: bool, block_steps: usize) -> String {
    let offset = pattern.offset();
    let body = stencil_body(pattern, block_steps);
    let (cursors, output) = stencil_declarations(pattern.scheduled(), aliased);
    let source = format!(
        r#"
        var x = [], y = [], x0 = [], y0 = [];
        for (var i = 0; i < {length}; i++) {{
            x.push((i + 1) * {x_scale});
            y.push((i + 1) * {y_scale});
            x0.push(0); y0.push(0);
        }}
        for (var i = {start}; i < {end}; i++) {{
            x0[i] = x[i] / {inverse} - {a} * (x[i-1] + x[i+{right}] + x[i-{stride}-{offset}] + x[i+{stride}-{offset}]);
            y0[i] = y[i] / {inverse} - {a} * (y[i-1] + y[i+1] + y[i-{stride}] + y[i+{stride}]);
        }}
        {output}
        function stencil(x, x0, y, y0, outX, outY, steps, a, inverse) {{
            var current = {stride}, above = 0, below = {below};
            var lastX = x[current], lastY = y[current];
            ++current;
            {cursors}
            for (var i = 0; i < steps; i += {block_steps}) {{ {body} }}
            return lastX + lastY;
        }}
    "#,
        length = STENCIL_ROWS * STENCIL_STRIDE,
        stride = STENCIL_STRIDE,
        below = 2 * STENCIL_STRIDE,
        start = STENCIL_STRIDE + 1,
        end = STENCIL_STRIDE + 1 + ELEMENTS,
        x_scale = STENCIL_X_SCALE,
        y_scale = STENCIL_Y_SCALE,
        inverse = STENCIL_INVERSE_DIVISOR,
        a = STENCIL_COEFFICIENT,
        right = 1 - offset
    );
    source
}

pub(super) fn stencil_call(vm: &mut Vm, steps: usize) -> StencilCall {
    let global = |vm: &mut Vm, name| {
        let atom = vm.lookup_atom(name).unwrap();
        vm.own_property(vm.realm.globals, atom).unwrap()
    };
    let callee = global(vm, "stencil");
    let arrays = ["x", "x0", "y", "y0", "outX", "outY"].map(|name| global(vm, name));
    let args = [
        arrays[0],
        arrays[1],
        arrays[2],
        arrays[3],
        arrays[4],
        arrays[5],
        Value::integer(steps as i32),
        Value::number(STENCIL_COEFFICIENT),
        Value::number(STENCIL_INVERSE_DIVISOR),
    ];
    StencilCall {
        callee,
        arrays,
        args,
    }
}

pub(super) fn probe_stationary_rhs(
    vm: &mut Vm,
    program: &ResidualProgram,
    call: &StencilCall,
    block_steps: usize,
) {
    let callee = call.callee;
    let arrays = call.arrays;
    let args = call.args;
    // Stationary timing inputs alone could hide a missing store. Perturb one RHS,
    // require a changed destination at the pre-increment index, then restore it.
    let destination = STENCIL_STRIDE + 1;
    let key = Value::integer(destination as i32);
    let rhs = vm.get_index(program, arrays[1], key).unwrap();
    let original = vm.get_index(program, arrays[4], key).unwrap();
    vm.set_index(
        program,
        arrays[1],
        key,
        Value::number(rhs.as_number().unwrap() + STENCIL_PROBE_DELTA),
    )
    .unwrap();
    let mut probe_args = args;
    probe_args[6] = Value::integer(block_steps as i32);
    vm.call_value(program, callee, Value::UNDEFINED, &probe_args)
        .unwrap();
    let mut delta = STENCIL_PROBE_DELTA * STENCIL_INVERSE_DIVISOR;
    for step in 0..block_steps {
        let index = destination + step;
        let expected = (index + 1) as f64 * STENCIL_X_SCALE + delta;
        assert_eq!(
            vm.get_index(program, arrays[4], Value::integer(index as i32))
                .unwrap(),
            Value::number(expected)
        );
        delta *= STENCIL_COEFFICIENT * STENCIL_INVERSE_DIVISOR;
    }
    restore_probe(vm, program, arrays, block_steps, rhs, original);
}

pub(super) fn restore_probe(
    vm: &mut Vm,
    program: &ResidualProgram,
    arrays: [Value; 6],
    block_steps: usize,
    rhs: Value,
    original: Value,
) {
    let destination = STENCIL_STRIDE + 1;
    let key = Value::integer(destination as i32);
    let untouched = destination + block_steps;
    assert_eq!(
        vm.get_index(program, arrays[4], Value::integer(untouched as i32))
            .unwrap(),
        Value::number((untouched + 1) as f64 * STENCIL_X_SCALE)
    );
    vm.set_index(program, arrays[1], key, rhs).unwrap();
    vm.set_index(program, arrays[4], key, original).unwrap();
    for step in 1..block_steps {
        let index = destination + step;
        vm.set_index(
            program,
            arrays[4],
            Value::integer(index as i32),
            Value::number((index + 1) as f64 * STENCIL_X_SCALE),
        )
        .unwrap();
    }
}

pub(super) fn expected_stencil(
    steps: usize,
    paired: bool,
    offset: usize,
) -> (Vec<f64>, Vec<f64>, Value) {
    assert!(steps <= ELEMENTS);
    let initial = |scale| {
        (0..STENCIL_ROWS * STENCIL_STRIDE)
            .map(|i| (i + 1) as f64 * scale)
            .collect::<Vec<_>>()
    };
    let x = initial(STENCIL_X_SCALE);
    let y = initial(STENCIL_Y_SCALE);
    let (expected_x, expected_y, last_x, last_y) = stencil_reference(steps, paired, offset, &x, &y);
    assert_eq!(expected_x, x, "the measured input must remain stationary");
    assert_eq!(expected_y, y);
    (expected_x, expected_y, Value::number(last_x + last_y))
}

pub(super) fn stencil_reference(
    steps: usize,
    paired: bool,
    offset: usize,
    x: &Vec<f64>,
    y: &Vec<f64>,
) -> (Vec<f64>, Vec<f64>, f64, f64) {
    let mut expected_x = x.clone();
    let mut expected_y = y.clone();
    let mut last_x = x[STENCIL_STRIDE];
    let mut last_y = y[STENCIL_STRIDE];
    for step in 0..steps {
        let store = STENCIL_STRIDE + 1 + step;
        // Preserve guest left-associative addition, including its carried operand.
        let rhs_x = x[store] / STENCIL_INVERSE_DIVISOR
            - STENCIL_COEFFICIENT
                * (((x[store - 1] + x[store + 1 - offset]) + x[store - STENCIL_STRIDE - offset])
                    + x[store + STENCIL_STRIDE - offset]);
        last_x = (rhs_x
            + STENCIL_COEFFICIENT
                * (((last_x + x[store + 1 - offset]) + x[store - STENCIL_STRIDE - offset])
                    + x[store + STENCIL_STRIDE - offset]))
            * STENCIL_INVERSE_DIVISOR;
        expected_x[store] = last_x;
        if paired {
            let rhs_y = y[store] / STENCIL_INVERSE_DIVISOR
                - STENCIL_COEFFICIENT
                    * (((y[store - 1] + y[store + 1]) + y[store - STENCIL_STRIDE])
                        + y[store + STENCIL_STRIDE]);
            last_y = (rhs_y
                + STENCIL_COEFFICIENT
                    * (((last_y + y[store + 1]) + y[store - STENCIL_STRIDE])
                        + y[store + STENCIL_STRIDE]))
                * STENCIL_INVERSE_DIVISOR;
            expected_y[store] = last_y;
        }
    }
    (expected_x, expected_y, last_x, last_y)
}

pub(super) fn validate_stencil(
    vm: &mut Vm,
    program: &ResidualProgram,
    call: &StencilCall,
    expected_x: &Vec<f64>,
    expected_y: &Vec<f64>,
    expected_return: Value,
) {
    let arrays = call.arrays;
    assert_eq!(call_stencil(vm, program, call), expected_return);
    for (array, expected) in [(arrays[4], &expected_x), (arrays[5], &expected_y)] {
        for (index, &value) in expected.iter().enumerate() {
            assert_eq!(
                vm.get_index(program, array, Value::integer(index as i32))
                    .unwrap(),
                Value::number(value),
                "stored index {index}"
            );
        }
    }
    assert!(vm.frames.is_empty());
    assert!(vm.active_call_roots.is_empty());
}

pub(super) fn call_stencil(vm: &mut Vm, program: &ResidualProgram, call: &StencilCall) -> Value {
    vm.call_value(
        program,
        black_box(call.callee),
        Value::UNDEFINED,
        black_box(&call.args),
    )
    .unwrap()
}

pub(super) fn stencil_function_index(program: &ResidualProgram) -> usize {
    let function = (0..program.function_count())
        .find(|&index| {
            program
                .function_get(index)
                .unwrap()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "stencil")
        })
        .unwrap();
    function
}

// merge: `proved_read_handler`/`proved_store_handler`/`updated_read_add_handler` do not exist on
// either branch; the derivation's generated keyed rows stand in for them, and the fused
// update/read/add row has no equivalent, so it is no longer counted.
fn proved_row_kinds() -> [(&'static str, *const (), bool); 3] {
    [
        (
            "read",
            super::super::dispatch_fast::proved_element_read_row(),
            false,
        ),
        ("update_read_add", fused_read, false),
        (
            "store",
            super::super::dispatch_fast::proved_element_write_row(),
            true,
        ),
    ]
}

pub(super) fn indexed_row_counts(
    vm: &mut Vm,
    function: usize,
) -> (Vec<(&'static str, usize, bool)>, usize) {
    let views = vm.programs.views_in_lane(ProgramId::MAIN).unwrap();
    let view = super::super::program_store::derived_lane_view(&views[function]).unwrap();
    let kinds = proved_row_kinds();
    let mut counts = vec![0; kinds.len()];
    for record in view.records.iter() {
        let ip = record.get();
        // SAFETY: validation has returned; the view owns these live records and
        // their loop headers. No VM execution runs during this inspection.
        let handler = unsafe {
            if (*ip).handler == loop_header_miss as Handler as *const () {
                (*header_site_in_lane(ip)).header_handler.get()
            } else {
                (*ip).handler
            }
        };
        for (index, (_, candidate, _)) in kinds.iter().enumerate() {
            counts[index] += usize::from(handler == *candidate);
        }
    }
    let rows: Vec<(&'static str, usize, bool)> = kinds
        .iter()
        .zip(counts)
        .map(|((name, _, store), count)| (*name, count, *store))
        .collect();
    (rows, view.records.len())
}

pub(super) fn check_proved_rows(
    vm: &mut Vm,
    program: &ResidualProgram,
    pattern: StencilPattern,
    aliased: bool,
    steps: usize,
    block_steps: usize,
) {
    let scheduled = pattern.scheduled();
    let function = stencil_function_index(program);
    let (rows, records) = indexed_row_counts(vm, function);
    let stores: usize = rows
        .iter()
        .filter(|(_, _, store)| *store)
        .map(|(_, count, _)| count)
        .sum();
    assert!(
        rows.iter().map(|(_, count, _)| count).sum::<usize>() > stores,
        "expected proved indexed reads"
    );
    assert!(stores > 0, "expected proved indexed stores");
    if scheduled {
        // merge: the fused-read count was dropped with its row (see `kinds`); the store count stays.
        assert_eq!(
            stores,
            block_steps * STENCIL_STREAMS,
            "one store per stream update"
        );
    }
    println!(
        "stencil pattern={pattern:?} aliased={aliased} steps={steps} registers={} records={} indexed={:?}",
        program.function_get(function).unwrap().registers,
        records,
        rows.iter()
            .map(|(name, count, _)| (*name, *count))
            .collect::<Vec<_>>()
    );
}
