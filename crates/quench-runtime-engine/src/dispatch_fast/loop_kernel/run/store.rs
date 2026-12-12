//! A chunk's stores: the elements each stored array receives as `ArrayStorageProofs::replace`
//! makes them, and the proof that every element a chunk replaces is present.
use super::super::shape::{Arg, NodeOp, Store, StoreValue};
use super::state::Span;
use super::*;
use quench_runtime::staged::elements::{concrete_replace_elements, concrete_replace_run};

impl LoopKernel {
    /// Whether every element the chunk's stores replace is present (or safely hole-writable).
    pub(super) fn stores_present(&self, state: &State, done: u64, len: usize) -> bool {
        self.shape
            .stores
            .iter()
            .all(|store| self.store_present(state, store, done, len))
    }

    fn store_present(&self, state: &State, store: &Store, done: u64, len: usize) -> bool {
        let span = state.spans[usize::from(store.base)];
        if span.typed.is_some() {
            return true;
        }
        if span.holes_writable && !self.loads_base(state, span.base) {
            return true;
        }
        let first = self.index(state, store.index, done) - span.origin;
        let step = state.steps[usize::from(store.index)];
        // SAFETY: `limit` keeps every index below the span's writable length.
        if span.double {
            return unsafe {
                quench_runtime::double_stores_present(span.values.cast(), (first, step), len)
            };
        }
        unsafe { quench_runtime::word_stores_present(span.values, (first, step), len) }
    }

    fn loads_base(&self, state: &State, base: Value) -> bool {
        self.shape.loads.iter().any(|&(node, _)| {
            matches!(
                self.shape.nodes[usize::from(node)].op,
                NodeOp::Load { base: load_base, .. } if state.spans[usize::from(load_base)].base == base
            )
        })
    }

    /// The chunk's stores, as `ArrayStorageProofs::replace` makes them.
    pub(super) fn commit(&self, state: &State, scratch: &[f64], done: u64, len: usize) {
        for (idx, store) in self.shape.stores.iter().enumerate() {
            self.commit_store(state, scratch, (idx, store), done, len);
        }
    }

    /// The chunk's stores to one array, as `ArrayStorageProofs::replace` makes them (`commit`).
    fn commit_store(
        &self,
        state: &State,
        scratch: &[f64],
        (idx, store): (usize, &Store),
        done: u64,
        len: usize,
    ) {
        let span = state.spans[usize::from(store.base)];
        let first = (self.index(state, store.index, done) - span.origin) as isize;
        let step = state.steps[usize::from(store.index)] as isize;
        match store.value {
            StoreValue::Immediate(_) | StoreValue::Register(_) if !span.double && span.typed.is_none() => unsafe {
                write_immediate(span.values, (first, step), len, Value::from_bits(state.store_words[idx]));
            },
            StoreValue::Register(_) => commit_constant_number(span, (first, step), len, f64::from_bits(state.store_words[idx])),
            StoreValue::Immediate(_) => unreachable!("non-tagged immediate store validated at entry"),
            StoreValue::Number(arg) => self.commit_number_store((state, scratch, span), (first, step, done, len), arg),
        }
    }

    fn commit_number_store(
        &self,
        (state, scratch, span): (&State, &[f64], Span),
        (first, step, done, len): (isize, isize, u64, usize),
        arg: Arg,
    ) {
        let number = |k: usize| self.value(state, scratch, arg, k, done);
        if let Some((kind, _)) = span.typed {
            // SAFETY: `limit` keeps every index below the span's writable length.
            unsafe { typed::store(kind, span.values.cast(), first, step, (0..len).map(&number)) };
            return;
        }
        if span.double {
            // SAFETY: as above.
            unsafe {
                quench_runtime::double_write_run(
                    span.values.cast(),
                    (first as i64, step as i64),
                    len,
                    number,
                )
            };
            return;
        }
        let column = match arg {
            Arg::Col(node) => Some(&scratch[usize::from(node) * CHUNK..][..len]),
            _ => None,
        };
        // SAFETY: as in `stores_present`; a Number needs no write barrier.
        unsafe { replace_words(span.values, (first, step), len, column, self.shape.exact, number) };
    }
}

/// Writes `len` copies of numeric constant `val` into a typed or double array span.
///
/// # Safety
///
/// `limit` keeps every written index within `span.writable`.
fn commit_constant_number(span: Span, (first, step): (isize, isize), len: usize, val: f64) {
    let number = |_| val;
    if let Some((kind, _)) = span.typed {
        // SAFETY: caller ensures span is valid and in bounds.
        unsafe { typed::store(kind, span.values.cast(), first, step, (0..len).map(number)) };
    } else {
        // SAFETY: caller ensures span is valid, double, and in bounds.
        unsafe {
            quench_runtime::double_write_run(
                span.values.cast(),
                (first as i64, step as i64),
                len,
                number,
            )
        };
    }
}

#[inline(always)]
fn pack_stored_number(exact: bool, x: f64) -> Value {
    if exact {
        Value::from_float_bits64(x.to_bits())
    } else {
        Value::number_unpredictable(x)
    }
}

/// Writes `len` copies of immediate `word` from `first` by `step`.
///
/// # Safety
///
/// As `concrete_replace_elements`.
unsafe fn write_immediate(
    values: *mut Value,
    (first, step): (isize, isize),
    len: usize,
    word: Value,
) {
    if step == 1 {
        // SAFETY: `values + first .. + len` is inside the unique element slice.
        let target = unsafe { std::slice::from_raw_parts_mut(values.offset(first), len) };
        target.fill(word);
        return;
    }
    unsafe { concrete_replace_elements(values, first, step, std::iter::repeat_n(word, len)) };
}

/// Replaces `len` elements of a record array, from `first` by `step`, with the Numbers of `column`
/// when the store reads one, or of `number` otherwise. A column at unit step is one run of bits.
///
/// # Safety
///
/// As `concrete_replace_run` and `concrete_replace_elements`.
unsafe fn replace_words(
    values: *mut Value,
    (first, step): (isize, isize),
    len: usize,
    column: Option<&[f64]>,
    exact: bool,
    number: impl Fn(usize) -> f64,
) {
    match column {
        Some(column) if step == 1 => unsafe { replace_unit_run(values, first, column, exact) },
        Some(column) => unsafe {
            concrete_replace_elements(
                values,
                first,
                step,
                column.iter().copied().map(|x| pack_stored_number(exact, x)),
            )
        },
        None => unsafe {
            concrete_replace_elements(
                values,
                first,
                step,
                (0..len).map(number).map(|x| pack_stored_number(exact, x)),
            )
        },
    }
}

/// `column`'s Numbers written as one run of bits from `first`.
///
/// # Safety
///
/// As `concrete_replace_run`.
unsafe fn replace_unit_run(values: *mut Value, first: isize, column: &[f64], exact: bool) {
    let mut bits = [0u64; CHUNK];
    for (bits, &x) in bits.iter_mut().zip(column) {
        *bits = pack_stored_number(exact, x).to_bits();
    }
    unsafe { concrete_replace_run(values, first as usize, &bits[..column.len()]) }
}
