use super::*;

/// Names by symbol each hole of `row` and its parts that holds a process static a row takes: the narrow
/// decode's upper-word table (`NarrowLayout::upper_words`: field and element reads) and the attention byte
/// (`execution_interrupt::attention_address`: polls). An image's loader fills them, as the compiling
/// process's addresses mean nothing where the image runs.
pub(super) fn name_process_statics(row: &mut Planned) -> Result<(), Refusal> {
    let statics = process_statics();
    row.pre
        .iter_mut()
        .chain(row.post.iter_mut())
        .try_for_each(name_process_statics)?;
    for hole in 0..row.holes.len() {
        let Some(&(_, symbol)) = statics
            .iter()
            .find(|(address, _)| row.holes[hole] == *address)
        else {
            continue;
        };
        if row
            .symbolic
            .iter()
            .flatten()
            .any(|(named, _)| usize::from(*named) == hole)
        {
            continue;
        }
        name_hole(row, hole, symbol)?;
    }
    Ok(())
}

pub(super) fn name_hole(
    row: &mut Planned,
    hole: usize,
    symbol: crate::aot_image::Symbol,
) -> Result<(), Refusal> {
    let free = row
        .symbolic
        .iter_mut()
        .find(|slot| slot.is_none())
        .ok_or(Refusal::Link)?;
    *free = Some((hole as u8, symbol));
    Ok(())
}

fn process_statics() -> [(u64, crate::aot_image::Symbol); 2] {
    use crate::aot_image::Symbol;

    [
        (
            quench_runtime::value::narrow_upper_words() as u64,
            Symbol::NarrowUpperWords,
        ),
        (
            quench_runtime::execution_interrupt::attention_address(),
            Symbol::Attention,
        ),
    ]
}
