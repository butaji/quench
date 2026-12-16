//! Resolve a declared operation before it can release its arguments.
use super::*;
use crate::staged::Invocation;
use crate::staged::abstract_frame::Effect;
use crate::staged::abstract_host::HostObject;
use crate::staged::abstract_word::AbstractWord;
use crate::staged::host_rows::HostRow;
use crate::staged::program_set::ProgramSet;

impl AbstractFrame {
    /// A host call of `callee` made by the body of global function `source`, whose file numbers its rows.
    #[cold]
    pub(in crate::staged) fn host_call(
        &mut self,
        stage: &mut Abstract,
        set: &ProgramSet<'_>,
        source: u32,
        callee: Slot,
        site: &Invocation,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let HostObject::Operation(_, row) = stage.host_value(callee)? else {
            return None;
        };
        let (program, _) = set.function(source);
        match row {
            HostRow::ExactUnary(op) => {
                crate::staged::abstract_host::numbers::unary(op, callee, args, site, program, stage, self)
            }
            HostRow::Extremum(order) => extremum(order, program, site, args),
            HostRow::SetDescriptor { index } => self.set_descriptor(stage, program, site, args, (callee, index)),
            HostRow::Raise => raise(stage, args),
            HostRow::ReturnMulti | HostRow::ReturnTrailing => return_window(stage, program, site, args, (callee, row)),
            HostRow::LiteralChunk => self.chunk(stage, set, source, args),
            HostRow::ReturnMultiIfFirstHolds => returned_argument(stage, program, site, args),
            HostRow::ParseNumber(parser) => stage.parsed_number((callee, parser), site, args, program),
            HostRow::AppendTrailing |
            HostRow::PackTrailingReturns |
            HostRow::TakeFirstExtraReturn |
            HostRow::AsciiLine |
            HostRow::AsciiOrIntegerLine |
            HostRow::PlainText { .. } => None,
        }
    }
}

/// A host call that raises: its arguments are released to the host, and the call completes abruptly.
fn raise(stage: &mut Abstract, args: &[Slot]) -> Option<(Effect, Slot)> {
    stage.release(args.iter().copied());
    Some((Effect::Abrupt, Slot::UNSET))
}

/// Only exact integer comparisons can disappear here. Other comparisons
/// may need coercion or a user-defined ordering and keep their call.
fn extremum(
    order: crate::staged::host_rows::Extremum,
    program: &ResidualProgram,
    site: &Invocation,
    args: &[Slot],
) -> Option<(Effect, Slot)> {
    args.first()?;
    let best = order.winner(args.len(), |a, b| {
        let left = args[a].ty.int_range().ok_or(())?;
        let right = args[b].ty.int_range().ok_or(())?;
        if left.min > right.max {
            Ok(true)
        } else if left.max <= right.min {
            Ok(false)
        } else {
            Err(())
        }
    }).ok()?;
    let register = site.arguments.registers(&program.method_arguments).nth(best)?;
    Some((Effect::Alias(register), args[best]))
}

/// A fixed prefix can survive a dynamic tail. Release all extra
/// results until the projection can prove how they are consumed.
#[cold]
fn return_window(
    stage: &mut Abstract,
    program: &ResidualProgram,
    site: &Invocation,
    args: &[Slot],
    (callee, row): (Slot, HostRow),
) -> Option<(Effect, Slot)> {
    let prefix = args
        .len()
        .checked_sub(usize::from(row == HostRow::ReturnTrailing))?;
    let first = *args[..prefix].first()?;
    stage.release(args[1..].iter().copied());
    let effect = if matches!(args[..prefix], [_, _, ..]) {
        let mut regs = site.arguments.registers(&program.method_arguments);
        Effect::ReturnWindow {
            primary: regs.next()?,
            second: regs.next()?,
        }
    } else {
        Effect::Callee(callee)
    };
    Some((effect, first))
}

/// `assert(first, ...)` returns its whole argument window when `first` holds. An alias accounts
/// for both channels only when the window contains exactly one value; a longer window keeps its
/// first two positions as a return window, and releases the rest as `return_window` does.
fn returned_argument(
    stage: &mut Abstract,
    program: &ResidualProgram,
    site: &Invocation,
    args: &[Slot],
) -> Option<(Effect, Slot)> {
    let (first, rest) = args.split_first()?;
    if !first.presence().known()? {
        return None;
    }
    let mut regs = site.arguments.registers(&program.method_arguments);
    let source = regs.next()?;
    let effect = match rest.first() {
        Some(_) => Effect::ReturnWindow { primary: source, second: regs.next()? },
        None => Effect::Alias(source),
    };
    stage.release(rest.iter().copied());
    Some((effect, *first))
}

impl AbstractFrame {
    /// Use the same closure facts as MakeClosure. The compiler embeds
    /// only successfully parsed chunks with the default environment.
    #[cold]
    fn chunk(
        &self,
        stage: &mut Abstract,
        set: &ProgramSet<'_>,
        source: u32,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let [arg] = args else { return None };
        if arg.ty != Type::language(ValueType::String) {
            return None;
        }
        let &[index] = stage.string_indices(&arg.value)? else {
            return None;
        };
        let function = crate::staged::host_rows::literal_chunk(set, set.file(source), index)?;
        let position = Position::Chunk(self.at.0, self.at.1, function);
        let site = stage.site_at(position, Allocation::Closure { function });
        stage.closure_created(function, &self.stored);
        let value = stage.record_of(site, AbstractWord::TOP);
        let slot = Slot {
            value,
            ty: Type::language(ValueType::Function),
        };
        Some((Effect::Virtual, slot))
    }
}
