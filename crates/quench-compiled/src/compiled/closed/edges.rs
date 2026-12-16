//! The host rows a closed frame answers by its caller's edges: a clock reading, a line of output (`console.log`), and a
//! text conversion or concatenation. The frame calls each edge by its `HostEdge` id through the caller's `EdgeEmitter`
//! (the AOT image's support imports), and reads every operand in the representation its home holds
//! (`ClosedFrame::operand`), so the row's arguments and their dispatch come from the row's facts, not from the caller.
use super::frame::ClosedFrame;
use super::*;
use quench_runtime::staged::Invocation;
use quench_runtime::staged::closed_numbers::Absent;
use quench_facts::host_edges::HostEdge;
use quench_facts::thrown::Thrown;
use quench_runtime::staged::closed_words::{self, AbsentNumbers};
use quench_runtime::staged::proofs::{Host, Raised, TextPart, text_word};

/// The caller's edges: calls the host edge `edge` over `arguments` (words of its parameters' wires), and returns its
/// results in its declared order. A closed frame reaches the image's support imports only through this.
pub trait EdgeEmitter {
    fn emit_edge(&self, builder: &mut Builder<'_>, edge: HostEdge, arguments: &[ir::Value]) -> Vec<ir::Value>;
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The host edge `edge` called over `arguments` by the caller's emitter: its first result with the representation its
    /// wire names, a placeholder where it returns none. `None` where the frame has no emitter.
    pub(super) fn edge_call(
        &mut self,
        stage: &mut Emit<'_, '_>,
        edge: HostEdge,
        arguments: &[ir::Value],
    ) -> Option<(ir::Value, Rep)> {
        let results = self.emitters.edges?.emit_edge(stage.builder, edge, arguments);
        Some(match (results.first(), edge.row().returns.first()) {
            (Some(&value), Some(&wire)) => (value, Rep::from_wire(wire)),
            _ => (stage.constant(0), Rep::Static),
        })
    }

    /// The host call a row's plans name (`ClosedPlans::clock`, `ClosedPlans::line`): the clock's reading, defined as the
    /// call's result, or a line of output whose call defines no word. `None` where the frame cannot make the call.
    pub(super) fn host_call(&mut self, stage: &mut Emit<'_, '_>, site: &Invocation) -> Option<ir::Value> {
        if site.forwards {
            return None;
        }
        if self.plans.clock {
            let (word, rep) = self.edge_call(stage, HostEdge::TimeValue, &[])?;
            self.homes.write(stage.builder, site.result, word, rep);
            return Some(word);
        }
        let arguments = self.homes.call_registers(site.arguments)?;
        self.line(stage, &arguments)?;
        Some(stage.constant(0))
    }

    /// A line of output: each argument's text in order, a space between them, then the line's end. An argument is written
    /// by its home's representation (`Homes::read`): an int32 or binary64 Number by its edge, a Number-or-undefined by
    /// `print_maybe`, a word the row's facts prove a string by the string edge. `None` for any other home.
    fn line(&mut self, stage: &mut Emit<'_, '_>, arguments: &[Register]) -> Option<()> {
        for (at, &register) in arguments.iter().enumerate() {
            if at > 0 {
                self.edge_call(stage, HostEdge::LineSpace, &[])?;
            }
            let read = self.operand(stage, Operand::register(register))?;
            self.line_part(stage, register, read)?;
        }
        self.edge_call(stage, HostEdge::LineEnd, &[]).map(|_| ())
    }

    /// The edge that writes one argument of `line`, by the representation its home holds.
    fn line_part(&mut self, stage: &mut Emit<'_, '_>, register: Register, (value, rep): (ir::Value, Rep)) -> Option<()> {
        match rep {
            Rep::Int32 => {
                let wide = closed_code::sign_extended(stage.builder, value);
                self.edge_call(stage, HostEdge::LineInteger, &[wide]).map(|_| ())
            }
            Rep::Float64 => self.edge_call(stage, HostEdge::LineNumber, &[value]).map(|_| ()),
            Rep::MaybeNumber => self.print_maybe(stage, value, (HostEdge::LineNumber, HostEdge::LineString)),
            Rep::Word if self.homes.text_held(register) => {
                self.edge_call(stage, HostEdge::LineString, &[value]).map(|_| ())
            }
            _ => None,
        }
    }

    /// Emits the edge of a Number-or-undefined binary64 `value`: `number` of its Number where it holds one, else `text` of
    /// `undefined`'s string word. Both edges take the shape of their argument.
    fn print_maybe(
        &mut self,
        stage: &mut Emit<'_, '_>,
        value: ir::Value,
        (number, text): (HostEdge, HostEdge),
    ) -> Option<()> {
        let present = closed_code::maybe_present(stage.builder, value);
        let holds = stage.builder.create_block();
        let absent = closed_code::cold_block(stage.builder);
        let join = stage.builder.create_block();
        closed_code::branch(stage.builder, present, holds, absent);
        stage.builder.switch_to_block(holds);
        let as_number = closed_code::maybe_number(stage.builder, value);
        self.edge_call(stage, number, &[as_number])?;
        closed_code::jump(stage.builder, join, &[]);
        stage.builder.switch_to_block(absent);
        let undefined = closed_code::absent(stage.builder, Absent::Undefined);
        self.edge_call(stage, text, &[undefined])?;
        closed_code::jump(stage.builder, join, &[]);
        stage.builder.switch_to_block(join);
        Some(())
    }

    /// The value `operand` holds converted to representation `rep`, `None` where no conversion makes it.
    fn as_rep(&mut self, stage: &mut Emit<'_, '_>, operand: Operand, rep: Rep) -> Option<ir::Value> {
        let (value, from) = self.operand(stage, operand)?;
        convert(stage.builder, value, from, rep).ok()
    }

    /// The number a string operand converts to (`Host::TextNumber`), by the string edge.
    fn text_number(&mut self, stage: &mut Emit<'_, '_>, source: Operand) -> Option<(ir::Value, Rep)> {
        let word = self.as_rep(stage, source, Rep::Word)?;
        self.edge_call(stage, HostEdge::StringNumber, &[word])
    }

    /// The Number a text converts to by the Lua numeral edges (`Host::ParseNumber`): nil (a `MaybeNumber`) where the
    /// text is none and no `or` follows, else the `or`'s integer (a Number).
    fn parse_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        source: Operand,
        default: Option<i32>,
    ) -> Option<(ir::Value, Rep)> {
        let word = self.as_rep(stage, source, Rep::Word)?;
        match default {
            None => {
                let (value, _) = self.edge_call(stage, HostEdge::LuaNumber, &[word])?;
                Some((value, Rep::MaybeNumber))
            }
            Some(default) => {
                let fallback = closed_code::number(stage.builder, f64::from(default));
                self.edge_call(stage, HostEdge::LuaNumberOr, &[word, fallback])
            }
        }
    }

    /// The text of a concatenation (`Host::Concatenate`): its parts appended in order, then the text's word.
    fn concatenate(&mut self, stage: &mut Emit<'_, '_>, parts: [TextPart; 2]) -> Option<(ir::Value, Rep)> {
        self.edge_call(stage, HostEdge::TextBegin, &[])?;
        for part in parts {
            self.text_part(stage, part)?;
        }
        self.edge_call(stage, HostEdge::TextValue, &[])
    }

    /// Appends one part of a concatenation to the text being built, by the representation the part's operand holds.
    fn text_part(&mut self, stage: &mut Emit<'_, '_>, part: TextPart) -> Option<()> {
        match part {
            TextPart::Text(op) => {
                let word = self.as_rep(stage, op, Rep::Word)?;
                self.edge_call(stage, HostEdge::TextString, &[word]).map(|_| ())
            }
            TextPart::Number(op) => {
                let number = self.as_rep(stage, op, Rep::Float64)?;
                self.edge_call(stage, HostEdge::TextNumber, &[number]).map(|_| ())
            }
            TextPart::MaybeNumber(op) => {
                let value = self.as_rep(stage, op, Rep::MaybeNumber)?;
                self.print_maybe(stage, value, (HostEdge::TextNumber, HostEdge::TextString))
            }
        }
    }

    /// The value a host step defines: the text a row converts or concatenates (`ClosedPlans::text`), else the value the
    /// caller read at the edge (`ClosedPlans::host`).
    pub(super) fn host_word(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        match self.plans.text {
            Some(Host::TextNumber(source)) => self.text_number(stage, source),
            Some(Host::ParseNumber { source, default }) => self.parse_number(stage, source, default),
            Some(Host::Concatenate(parts)) => self.concatenate(stage, parts),
            Some(Host::Assert { source, message, thrown }) => self.assert_value(stage, source, message, thrown),
            Some(Host::Raise { raised, thrown }) => self.raise(stage, raised, thrown),
            _ => self.plans.host,
        }
    }

    /// The value of an undecided `assert` (`Host::Assert`): the source's word where it is truthy, which the row defines as
    /// its result; else the throw edge raises the message (`raise_assertion`), which never returns.
    fn assert_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        source: Register,
        message: Option<Register>,
        thrown: Thrown,
    ) -> Option<(ir::Value, Rep)> {
        let (word, Rep::Word) = self.operand(stage, Operand::register(source))? else {
            return None;
        };
        let ty = self.homes.proven_type(source)?;
        let holds = closed_words::truth(stage, word, text_word(ty));
        let (pass, fail) = (stage.builder.create_block(), closed_code::cold_block(stage.builder));
        closed_code::branch(stage.builder, holds, pass, fail);
        stage.builder.switch_to_block(fail);
        self.raise_message(stage, message, thrown)?;
        stage.builder.switch_to_block(pass);
        Some((word, Rep::Word))
    }

    /// A row that always raises (`Host::Raise`): throws its value through the throw edge. The block after the throw is
    /// unreachable, so the row defines a placeholder on no path.
    fn raise(&mut self, stage: &mut Emit<'_, '_>, raised: Raised, thrown: Thrown) -> Option<(ir::Value, Rep)> {
        let message = match raised {
            Raised::Value(register) => Some(register),
            Raised::Text | Raised::Nil => None,
        };
        self.raise_message(stage, message, thrown)?;
        let after = stage.builder.create_block();
        stage.builder.switch_to_block(after);
        Some((stage.constant(0), Rep::Static))
    }

    /// Raises a message of kind `thrown` through the throw edge (`throw_value`). Shared by an assert's failure and a raise.
    fn raise_message(&mut self, stage: &mut Emit<'_, '_>, message: Option<Register>, thrown: Thrown) -> Option<()> {
        let word = self.thrown_word(stage, message, thrown)?;
        self.throw_value(stage, word, thrown.kind()?)
    }

    /// The word a throw of kind `thrown` passes: the message register's (a Number's bits, else the word), or with no
    /// message the assertion text (`Thrown::Text`) or nil (`Thrown::Nil`). Kinds no throw edge names, and a Mixed value,
    /// are refused.
    fn thrown_word(&mut self, stage: &mut Emit<'_, '_>, message: Option<Register>, thrown: Thrown) -> Option<ir::Value> {
        match (message, thrown) {
            (None, Thrown::Text) => self.plans.assertion,
            (None, Thrown::Nil) => Some(closed_code::absent(stage.builder, Absent::Undefined)),
            (None, Thrown::Number | Thrown::ErrorRecord | Thrown::Other | Thrown::Mixed) => None,
            (Some(register), Thrown::Number) => {
                let number = self.as_rep(stage, Operand::register(register), Rep::Float64)?;
                Some(stage.number_bits(number))
            }
            (Some(register), Thrown::Text | Thrown::ErrorRecord | Thrown::Other) => {
                self.as_rep(stage, Operand::register(register), Rep::Word)
            }
            (Some(_), Thrown::Nil | Thrown::Mixed) => None,
        }
    }

    /// Throws `word` of thrown kind `kind` through the throw edge, which never returns: the one emission of a throw the
    /// closed frame makes (an assert's, a raise's). The block after it is unreachable.
    fn throw_value(&mut self, stage: &mut Emit<'_, '_>, word: ir::Value, kind: i32) -> Option<()> {
        let kind = closed_code::constant(stage.builder, ir::types::I32, i64::from(kind));
        self.edge_call(stage, HostEdge::Throw, &[word, kind])?;
        closed_code::unreachable(stage.builder);
        Some(())
    }
}
