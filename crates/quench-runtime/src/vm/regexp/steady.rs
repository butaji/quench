//! RegExp calls made in place, in the lane, when they run no guest code and raise nothing.
use super::ascii::ascii_search;
use super::steady_ascii::IndexStore;
use super::*;
use crate::code_dependencies::IntactFuse;

#[path = "steady/records.rs"]
mod records;
pub(super) use records::{
    ExecStart, SteadyMatch, captures_read, exec_finish, exec_start, exec_start_int,
};

impl Vm {
    /// `RegExp.prototype.exec` or `test` when the call runs no guest code and raises
    /// nothing, so it observes no frame (`regexp_call_in_lane`): a RegExp receiver, a string
    /// subject, an own writable data `lastIndex` holding a Number (`regexp_last_index_slot`,
    /// so its conversion and any store run no guest code), and for `test` the builtin `exec`
    /// (`regexp_builtin_exec_matcher`). The call is the native's own; `None` leaves any other
    /// call to the general path. A flat ASCII subject's call decides every proof in one look
    /// at the regexp and its realm's RegExp record (`steady_ascii_direct`) before the general
    /// checks here.
    pub fn steady_regexp_call(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        subject: Value,
        result_used: bool,
    ) -> Option<Result<Value, JsError>> {
        if !matches!(native, Native::RegExpExec | Native::RegExpTest) {
            return None;
        }
        let exec = native == Native::RegExpExec;
        if let Some(outcome) = self.steady_ascii_direct(receiver, subject, exec, result_used) {
            return Some(outcome);
        }
        if self.method_caches_may_name(self.atom_state.runtime_atoms.last_index) {
            return None;
        }
        // Proved once, the fuse answers `regexp_exec_is_builtin` with no read of the slot.
        if !exec
            && (!self.fuse_intact(IntactFuse::RegExpExec) || !self.regexp_exec_proven(receiver))
        {
            return None;
        }
        let read = self.regexp_steady_state(receiver, subject, result_used && exec)?;
        Some(self.steady_regexp_search(p, receiver, subject, exec, read, result_used))
    }

    /// `steady_regexp_call`'s search once its state is read: a search the prefilter excludes
    /// fails as the matcher's would (`null` from exec, `false` from test, a global or sticky
    /// regexp's `lastIndex` reset through its slot); `test` with the builtin exec is that
    /// exec whose result array never escapes.
    fn steady_regexp_search(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        subject: Value,
        exec: bool,
        read: SteadyRead,
        result_used: bool,
    ) -> Result<Value, JsError> {
        match read {
            SteadyRead::Ascii {
                slot,
                stateful,
                matched,
            } => self.steady_ascii_outcome(
                receiver,
                subject,
                (exec, stateful, slot),
                matched,
                result_used,
            ),
            SteadyRead::Prefiltered(slot, last_index, prefilter) => self.steady_prefiltered_search(
                p,
                (receiver, subject),
                (exec, result_used),
                (slot, last_index, prefilter),
            ),
        }
    }

    /// `steady_regexp_search` of a search the prefilter decided (`SteadyRead::Prefiltered`):
    /// an excluded search fails with no match, and the others run the matcher and store the
    /// result's `lastIndex`.
    fn steady_prefiltered_search(
        &mut self,
        p: &ResidualProgram,
        (receiver, subject): (Value, Value),
        (exec, result_used): (bool, bool),
        (slot, last_index, prefilter): (usize, Value, Prefilter),
    ) -> Result<Value, JsError> {
        if let Prefilter::Excludes { stateful } = prefilter {
            if stateful {
                self.core
                    .heap
                    .primitive_cell_property_set(receiver, slot, Value::number(0.0));
            }
            return Ok(if exec { Value::NULL } else { Value::FALSE });
        }
        let steady = SteadyMatch {
            slot,
            prefiltered: prefilter == Prefilter::Admits,
            captures: result_used && exec,
        };
        let result = self.regexp_steady_exec(p, receiver, subject, last_index, steady);
        if exec {
            result
        } else {
            result.map(|result| Value::boolean(!result.is_null()))
        }
    }

    /// `regexp_search`'s search of an input already flat ASCII, in place, with no prepared
    /// subject to make and drop: the matcher reads its bytes (`Regex::find_ascii`). The outer
    /// `None` leaves the search to the prepared subject.
    pub(super) fn regexp_search_ascii(
        regex: &quench_regexp::Regex,
        input: &JsString,
        start: usize,
        sticky: bool,
        steady: Option<SteadyMatch>,
    ) -> Option<Option<quench_regexp::Match>> {
        let Some(crate::vm::wtf16::Units::Ascii(bytes)) =
            input.existing_flat().map(|flat| flat.view())
        else {
            return None;
        };
        ascii_search(regex, bytes, start, sticky, captures_read(steady))
    }

    /// The outcome of a flat ASCII subject's search made in place (`SteadyRead::Ascii`): a failed
    /// match is `null` (`false` for `test`) with a stateful regexp's `lastIndex` reset through
    /// its slot; a match stores the new one and builds the result as `regexp_steady_exec` does.
    fn steady_ascii_outcome(
        &mut self,
        receiver: Value,
        subject: Value,
        (exec, stateful, slot): (bool, bool, usize),
        matched: Option<(Rc<quench_regexp::Regex>, JsString, quench_regexp::Match)>,
        result_used: bool,
    ) -> Result<Value, JsError> {
        // The value read is not known to be an integer here, so every store is made.
        let store = IndexStore {
            slot,
            stateful,
            held: None,
        };
        let Some((regex, input, matched)) = matched else {
            return self.steady_ascii_failed(receiver, (exec, store));
        };
        self.steady_ascii_match(
            receiver,
            subject,
            input,
            regex,
            matched,
            (exec, store),
            result_used && exec,
        )
    }

    /// `regexp_builtin_exec` of `steady_regexp_call`'s case: a string subject, whose
    /// conversion runs no guest code, and `lastIndex` the Number in the own data slot, so
    /// neither its conversion nor the store runs guest code or allocates. A failed match is
    /// `null` with nothing to root; a match builds its result as the builtin does.
    fn regexp_steady_exec(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        subject: Value,
        last_index: Value,
        steady: SteadyMatch,
    ) -> Result<Value, JsError> {
        let input = self.coerce_js_string(p, subject)?;
        let last_index = self.regexp_to_number_value(p, last_index)?;
        let Some(matched) =
            self.regexp_match_from(p, receiver, &input, last_index, Some(steady))?
        else {
            return Ok(Value::NULL);
        };
        // Nothing reads the result: building it allocates and runs no guest code, so only
        // the match's own effect, the legacy statics, remains, and they find its captures
        // again from its start only if read.
        if !steady.captures {
            let Some(Cell::RegExp { meta, .. }) = self.core.heap.get(receiver) else {
                unreachable!("a steady call's receiver is a RegExp");
            };
            let (owner, matcher) = (meta.legacy_constructor, Self::regexp_matcher(meta)?);
            self.record_regexp_legacy_pending(owner, input, matcher, matched.range.start);
            return Ok(Value::UNDEFINED);
        }
        self.with_call_roots([receiver, subject], |vm| {
            vm.regexp_exec_result(receiver, subject, input, matched)
        })
    }

    /// `regexp_exec_is_builtin` where the realm's RegExp record already answers
    /// (`steady_exec_holds`): a RegExp of that prototype whose shape has no own `exec` (the
    /// recorded proof), under the exec fuse, finds the builtin there with no read of the slot.
    #[inline(always)]
    fn regexp_exec_proven(&self, regexp: Value) -> bool {
        let Some(Cell::RegExp { object, .. }) = self.core.heap.get(regexp) else {
            return false;
        };
        let Some(intrinsics) = self
            .realm
            .intrinsics
            .regexp_intrinsics
            .get(&self.core.realm.globals)
        else {
            return false;
        };
        let proven = intrinsics.exec_proof.find(object.shape()).is_some();
        if object.proto() == intrinsics.prototype && proven {
            return true;
        }
        self.regexp_exec_is_builtin(regexp)
    }

    /// The proof of `regexp_builtin_exec_matcher` that `regexp`'s exec is the builtin, without
    /// the matcher: a caller that reads the matcher itself clones nothing for it.
    #[inline(always)]
    pub(in crate::vm) fn regexp_exec_is_builtin(&self, regexp: Value) -> bool {
        let Some(Cell::RegExp { object, .. }) = self.core.heap.get(regexp) else {
            return false;
        };
        let Some(intrinsics) = self
            .realm
            .intrinsics
            .regexp_intrinsics
            .get(&self.core.realm.globals)
        else {
            return false;
        };
        if object.proto() != intrinsics.prototype {
            return false;
        }
        let shape = object.shape();
        let exec_slot = match intrinsics.exec_proof.find(shape) {
            Some(proof) => proof.exec_slot,
            None => match self.prove_regexp_exec(intrinsics, shape) {
                Some(exec_slot) => exec_slot,
                None => return false,
            },
        };
        self.prototype_exec_is_builtin(intrinsics, exec_slot)
    }

    /// Whether the prototype's exec, in its `exec_slot`, is the builtin one; the builtin is
    /// remembered once found.
    fn prototype_exec_is_builtin(&self, intrinsics: &RegExpIntrinsics, exec_slot: usize) -> bool {
        // The prototype's exec proved the intrinsic and unchanged since (`IntactFuse`) needs
        // no read of its slot.
        let fuses = self.core.heap.dependencies().fuses();
        if fuses.intact(
            crate::code_dependencies::IntactFuse::RegExpExec,
            intrinsics.prototype,
        ) == Some(true)
        {
            return true;
        }
        let Some(data) = self.object_data(intrinsics.prototype) else {
            return false;
        };
        let exec = if exec_slot < crate::value_vec::INLINE_PROPERTY_COUNT {
            data.inline_property(exec_slot)
        } else {
            None
        };
        let Some(exec) = exec.or_else(|| self.core.heap.property_get(data, exec_slot)) else {
            return false;
        };
        if intrinsics.builtin_exec.get() == Some(exec) {
            return true;
        }
        let builtin = self.is_native_function(exec, Native::RegExpExec);
        if builtin {
            intrinsics.builtin_exec.set(Some(exec));
        }
        builtin
    }

    /// What a steady call (`steady_regexp_call`) of the RegExp `receiver` over the string
    /// `subject` reads, in one look at the regexp: the slot and Number value of its own
    /// writable data `lastIndex` (`regexp_last_index_slot`), and what its compiled regexp's
    /// prefilter says of `regexp_match_from`'s search (`Prefilter`). A `None` result leaves
    /// the call to the general path.
    #[inline(always)]
    fn regexp_steady_state(
        &mut self,
        receiver: Value,
        subject: Value,
        captures: bool,
    ) -> Option<SteadyRead> {
        let Some(Cell::RegExp { object, .. }) = self.core.heap.get(receiver) else {
            return None;
        };
        let shape = object.shape();
        let slot = match self
            .regexp_last_index_layouts
            .iter()
            .find(|(cached, _)| *cached == shape)
        {
            Some(&(_, slot)) => slot as usize,
            None => self.regexp_last_index_slot_miss(receiver, shape)?,
        };
        let Some(Cell::RegExp { object, meta }) = self.core.heap.get(receiver) else {
            return None;
        };
        // A RegExp's `lastIndex`, made first, usually lies in its inline storage.
        let inline = (slot < crate::value_vec::INLINE_PROPERTY_COUNT)
            .then(|| object.inline_property(slot))
            .flatten();
        let last_index = inline.or_else(|| self.regexp_last_index_out_of_line(object, slot))?;
        // A deleted slot is no Number either.
        let index = last_index.as_number()?;
        let input = self.core.heap.string(subject)?;
        Some(steady_search(
            meta, input, slot, last_index, index, captures,
        ))
    }

    /// The `lastIndex` of RegExp `object` in `slot` past its inline storage, read from the
    /// heap's property storage.
    #[cold]
    #[inline(never)]
    fn regexp_last_index_out_of_line(
        &self,
        object: &crate::heap::Object,
        slot: usize,
    ) -> Option<Value> {
        self.core.heap.property_get(object, slot)
    }
}

/// `steady_search` of an ASCII rope, searched in a reused buffer of its bytes
/// (`JsString::with_ascii_rope_bytes`): the match keeps the rope and positions in it.
#[cold]
#[inline(never)]
fn steady_rope_search(
    meta: &crate::heap::RegExpMeta,
    regex: &Rc<quench_regexp::Regex>,
    input: &JsString,
    slot: usize,
    last_index: Value,
    index: f64,
    captures: bool,
) -> SteadyRead {
    let ExecStart {
        stateful,
        sticky,
        start,
    } = exec_start(meta.flags, index);
    match input.with_ascii_rope_bytes(|bytes| ascii_search(regex, bytes, start, sticky, captures)) {
        Some(Some(found)) => SteadyRead::Ascii {
            slot,
            stateful,
            matched: found.map(|found| (Rc::clone(regex), input.clone(), found)),
        },
        _ => SteadyRead::Prefiltered(slot, last_index, Prefilter::Undecided),
    }
}

/// `regexp_steady_state`'s search of the flat `input` from the regexp's `lastIndex` number `index`.
#[inline(always)]
fn steady_search(
    meta: &crate::heap::RegExpMeta,
    input: &JsString,
    slot: usize,
    last_index: Value,
    index: f64,
    captures: bool,
) -> SteadyRead {
    let Some(regex) = meta.matcher.0.get() else {
        return SteadyRead::Prefiltered(slot, last_index, Prefilter::Undecided);
    };
    let Some(units) = input.existing_flat() else {
        return steady_rope_search(meta, regex, input, slot, last_index, index, captures);
    };
    let exec = exec_start(meta.flags, index);
    if !exec.stateful && !captures && regex.matches_at_every_start() {
        return steady_match_at_start(slot, exec.stateful, regex, input);
    }
    if let crate::vm::wtf16::Units::Ascii(bytes) = units.view() {
        return steady_ascii_search(regex, input, bytes, (slot, last_index), exec, captures);
    }
    steady_flat_search(regex, input, units, (slot, last_index), exec)
}

/// The search outcome of a regexp that matches at every start, for a search with nothing to
/// read but where it starts (test, or an exec whose result is unused, and no lastIndex to
/// store): a search from 0 matches at 0. The legacy statics find the match again from there if
/// read (`record_regexp_legacy_pending`).
#[inline]
fn steady_match_at_start(
    slot: usize,
    stateful: bool,
    regex: &Rc<quench_regexp::Regex>,
    input: &JsString,
) -> SteadyRead {
    SteadyRead::Ascii {
        slot,
        stateful,
        matched: Some((
            Rc::clone(regex),
            input.clone(),
            quench_regexp::Match::native(0..0),
        )),
    }
}

/// The search of a flat ASCII subject in place (`ascii_search`), which makes the prefilter's
/// tests itself: the match outlives the borrows of the regexp and the subject, which a result
/// or the legacy statics keep, so only a match clones them.
#[inline]
fn steady_ascii_search(
    regex: &Rc<quench_regexp::Regex>,
    input: &JsString,
    bytes: &[u8],
    (slot, last_index): (usize, Value),
    exec: ExecStart,
    captures: bool,
) -> SteadyRead {
    let Some(found) = ascii_search(regex, bytes, exec.start, exec.sticky, captures) else {
        return SteadyRead::Prefiltered(slot, last_index, Prefilter::Undecided);
    };
    let matched = found.map(|found| (Rc::clone(regex), input.clone(), found));
    SteadyRead::Ascii {
        slot,
        stateful: exec.stateful,
        matched,
    }
}

/// The prefilter's verdict on a flat subject that is not ASCII: the search is excluded when it
/// cannot match from `exec.start`, a stateful one's `lastIndex` past the end included.
fn steady_flat_search(
    regex: &Rc<quench_regexp::Regex>,
    input: &JsString,
    units: &crate::vm::wtf16::FlatUnits,
    (slot, last_index): (usize, Value),
    exec: ExecStart,
) -> SteadyRead {
    let length = input.len();
    let rejected = (exec.stateful && exec.start > length)
        || regex.excludes_search(length, exec.start, exec.sticky, || units.unit(exec.start));
    SteadyRead::Prefiltered(
        slot,
        last_index,
        if rejected {
            Prefilter::Excludes {
                stateful: exec.stateful,
            }
        } else {
            Prefilter::Admits
        },
    )
}

/// What `regexp_steady_state` read of a steady call.
enum SteadyRead {
    /// A flat ASCII subject searched in place: the regexp's `lastIndex` slot, whether it is
    /// global or sticky, and the match with the regexp and subject it keeps.
    Ascii {
        slot: usize,
        stateful: bool,
        matched: Option<(Rc<quench_regexp::Regex>, JsString, quench_regexp::Match)>,
    },
    /// The slot and value of `lastIndex`, and what the prefilter says of the search.
    Prefiltered(usize, Value, Prefilter),
}

/// What a steady call's prefilter (`Regex::excludes_search`) says of its search, decided
/// where neither conversion has an effect, over a flat subject.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prefilter {
    /// No compiled matcher, no flat subject, or an ASCII one whose search makes the prefilter's
    /// tests itself: the search decides.
    Undecided,
    /// The search may match, and needs no second look.
    Admits,
    /// No match, and whether the regexp is global or sticky, whose `lastIndex` resets.
    Excludes { stateful: bool },
}
