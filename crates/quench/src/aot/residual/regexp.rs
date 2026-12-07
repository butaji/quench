//! Regular expression literals and the methods that run their matchers. A literal's object is a Static value, its
//! site's pattern and flags; `exec` of one with neither `g` nor `y` reads no state, and `replace` of a string by one
//! with a text holding no `$` pattern resets what it reads. Each call goes to the in-process matcher of its site
//! (`regexp_edges`), over the subject's bytes where it is ASCII; anything else restarts the run as the engine's
//! (`fallback`). Only `Host::Engine` runs them (`heap::assume`): an image of its own links no matcher.
use super::emit::{Emitter, Held};
use super::kinds::Val;
use super::lower::Edge;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Constant, RegisterWindow, ResidualProgram};

/// A method that runs a literal's matcher: `exec` of the literal at its site, or `replace` of a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Method {
    Exec(u32),
    Replace,
}

/// What a matcher edge row answers (`regexp_edges`): it ran and found nothing, found a match, or cannot serve the
/// subject (the engine's run serves it).
pub(super) const NOT_FOUND: i64 = 0;
pub(super) const FOUND: i64 = 1;
pub(super) const UNSERVED: i64 = 2;

/// The `$` that opens a replacement pattern (`GetSubstitution`): a replacement holding none is its own text.
const SUBSTITUTION: char = '$';

/// The pattern and flags texts of literal site `site`.
fn texts(program: &ResidualProgram, site: u32) -> Result<(&str, &str), String> {
    let text = |index: u32| match program.constants.get(index as usize) {
        Some(Constant::String(text)) => Ok(text.as_ref()),
        _ => Err(format!("a RegExp literal {site} of no text")),
    };
    let (pattern, flags) = program
        .regexp_literal_constants(site as usize)
        .ok_or_else(|| format!("no RegExp literal site {site}"))?;
    Ok((text(pattern)?, text(flags)?))
}

/// The object of literal site `site`, where the run has an exact fallback and its pattern compiles.
pub(super) fn literal(program: &ResidualProgram, site: u32) -> Result<Val, String> {
    let (pattern, flags) = texts(program, site)?;
    quench_regexp::Regex::with_flags(pattern, quench_regexp::Flags::from(flags))
        .map_err(|error| format!("the RegExp literal /{pattern}/{flags}: {error}"))?;
    match super::heap::assume() {
        true => Ok(Val::RegExp(site)),
        false => Err("a RegExp literal in an image of its own".into()),
    }
}

/// The method `name` of `base` that runs a matcher, if it is one.
pub(super) fn method(base: &Val, name: &str) -> Option<Val> {
    match (base, name) {
        (Val::RegExp(site), "exec") => Some(Val::Matcher(Method::Exec(*site))),
        (base, "replace") if subject(base) => {
            Some(Val::Matcher(Method::Replace))
        }
        _ => None,
    }
}

/// Whether a matcher searches a value of kind `kind`: a string, or one that may be absent, which the call checks is
/// present (`Emitter::ascii_subject`).
fn subject(kind: &Val) -> bool {
    kind.string() || kind.string_value()
}

/// Whether literal site `site` reads or writes its `lastIndex` on a match (`g` or `y`).
fn stateful(program: &ResidualProgram, site: u32) -> Result<bool, String> {
    let (_, flags) = texts(program, site)?;
    Ok(flags.contains(['g', 'y']))
}

/// The value a call of `method` answers, its receiver `receiver` and its arguments `arguments`.
pub(super) fn call(
    program: &ResidualProgram,
    method: Method,
    receiver: &Val,
    arguments: &[Val],
) -> Result<Val, String> {
    if arguments.contains(&Val::Unset) || *receiver == Val::Unset {
        return Ok(Val::Unset);
    }
    match (method, arguments) {
        (Method::Exec(site), [text, ..]) if subject(text) && !stateful(program, site)? => {
            Ok(Val::Found)
        }
        (Method::Replace, [Val::RegExp(_), Val::Text(text), ..])
            if subject(receiver) && !text.get().contains(SUBSTITUTION) =>
        {
            Ok(Val::Str)
        }
        (method, arguments) => Err(format!("{method:?} of {receiver:?} with {arguments:?}")),
    }
}

impl Emitter<'_, '_> {
    /// A call of `method` with the receiver in `receiver` and the arguments in `window` (`call`).
    pub(super) fn regexp_call(
        &mut self,
        state: &[Val],
        method: Method,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        match method {
            Method::Exec(site) => {
                let subject = self.ascii_subject(state, window.base)?;
                let (pattern, flags) = self.pattern_texts(site)?;
                let site = code::constant(self.b, ir::types::I64, i64::from(site));
                let status = self.edge_call(Edge::RegExpFind, &[site, pattern, flags, subject])[0];
                self.restart_where_unserved(status);
                Ok(Held::Known)
            }
            Method::Replace => self.replaced(state, receiver, window),
        }
    }

    /// `replace` of the string in `receiver` by the literal in the window's first register with the text in its
    /// second: the matcher writes the result into the support's text, which then ends as a string value.
    fn replaced(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let Val::RegExp(site) = super::kinds::register(state, window.base)? else {
            return Err("a replace by no RegExp literal".into());
        };
        let subject = self.ascii_subject(state, receiver)?;
        let text = super::kinds::register(state, window.base + 1)?;
        let replacement = super::print::string(self, Held::Known, &text)?;
        let (pattern, flags) = self.pattern_texts(site)?;
        let site = code::constant(self.b, ir::types::I64, i64::from(site));
        let arguments = [site, pattern, flags, subject, replacement];
        let status = self.edge_call(Edge::RegExpReplace, &arguments)[0];
        self.restart_where_unserved(status);
        Ok(Held::Pointer(self.edge_call(Edge::TextString, &[])[0]))
    }

    /// The string value in `register`, checked to be present and ASCII (else the run restarts as the engine's).
    fn ascii_subject(&mut self, state: &[Val], register: u16) -> Result<ir::Value, String> {
        let kind = super::kinds::register(state, register)?;
        let held = self.read(usize::from(register), &kind);
        let subject = super::print::string(self, held, &kind)?;
        if kind == Val::NullishStr {
            let present = code::string_present(self.b, subject);
            self.restart_unless(|b, held, restart| code::branch(b, present, held, restart));
        }
        let word = code::string_word(self.b, subject);
        let ascii = code::string_ascii(self.b, word);
        self.restart_unless(|b, held, restart| code::branch(b, ascii, held, restart));
        Ok(subject)
    }

    /// The string values of literal site `site`'s pattern and flags, as read-only data.
    fn pattern_texts(&mut self, site: u32) -> Result<(ir::Value, ir::Value), String> {
        let (pattern, flags) = texts(self.module.program, site)?;
        let pattern = super::print::string(self, Held::Known, &Val::Text(pattern.into()))?;
        let flags = super::print::string(self, Held::Known, &Val::Text(flags.into()))?;
        Ok((pattern, flags))
    }

    /// Goes on where the matcher served the call (`status` below `UNSERVED`, the last status), else restarts the run.
    fn restart_where_unserved(&mut self, status: ir::Value) {
        let unserved = code::constant(self.b, ir::types::I32, UNSERVED);
        let served = code::in_bounds(self.b, status, unserved);
        self.restart_unless(|b, held, restart| code::branch(b, served, held, restart));
    }
}
