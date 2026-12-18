//! `table.sort`: Lua 5.4's quicksort (`ltablib.c`, `auxsort` and `partition`), making the same
//! comparisons in the same order, so an inconsistent comparator fails where Lua's does. Lua
//! randomizes the pivot after badly unbalanced partitions (seeded from the clock); this uses the
//! middle element throughout.

use super::args::{check_function, check_table, LibResult};
use super::{arg_error, geti, len_of, lib_error, seti};
use crate::value::Value;
use crate::vm::{Args, Vm};

/// Arrays of this many elements or more are "too big" (Lua's `INT_MAX` bound).
const ARRAY_LIMIT: i64 = i32::MAX as i64;

pub fn sort(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = check_table(vm, a, 0, "table.sort")?;
    let n = len_of(vm, t)?;
    if n > 1 {
        if n >= ARRAY_LIMIT {
            return Err(arg_error(vm, 0, "table.sort", "array too big"));
        }
        let cmp = if vm.arg(a, 1).is_nil() { None } else { Some(check_function(vm, a, 1, "table.sort")?) };
        Sorter { vm, t, cmp }.auxsort(1, n)?;
    }
    Ok(0)
}

/// The array being sorted in `t` and its order: the comparator, or `<` when there is none.
struct Sorter<'a> {
    vm: &'a mut Vm,
    t: Value,
    cmp: Option<Value>,
}

impl Sorter<'_> {
    fn get(&mut self, i: i64) -> LibResult<Value> {
        geti(self.vm, self.t, i)
    }

    fn put(&mut self, i: i64, v: Value) -> LibResult<()> {
        seti(self.vm, self.t, i, v)
    }

    /// Whether `a` sorts before `b`.
    fn less(&mut self, a: Value, b: Value) -> LibResult<bool> {
        match self.cmp {
            Some(f) => Ok(self.vm.call(f, &[a, b])?.first().is_some_and(|r| r.truthy())),
            None => self.vm.less_than(a, b),
        }
    }

    fn swap(&mut self, i: i64, j: i64) -> LibResult<()> {
        let x = self.get(i)?;
        let y = self.get(j)?;
        self.put(i, y)?;
        self.put(j, x)
    }

    fn order_error(&mut self) -> Value {
        lib_error(self.vm, "invalid order function for sorting")
    }

    /// Sorts `lo..=up`: the three ends are ordered, the middle becomes the pivot, the span is
    /// partitioned and the smaller side recursed into (the larger one is the loop's next span).
    fn auxsort(&mut self, mut lo: i64, mut up: i64) -> LibResult<()> {
        while lo < up {
            let (alo, aup) = (self.get(lo)?, self.get(up)?);
            if self.less(aup, alo)? {
                self.swap(lo, up)?;
            }
            if up - lo == 1 {
                break;
            }
            let mut p = (lo + up) / 2;
            let (ap, alo) = (self.get(p)?, self.get(lo)?);
            if self.less(ap, alo)? {
                self.swap(p, lo)?;
            } else {
                let aup = self.get(up)?;
                if self.less(aup, ap)? {
                    self.swap(p, up)?;
                }
            }
            if up - lo == 2 {
                break;
            }
            let pivot = self.get(p)?;
            self.swap(p, up - 1)?;
            p = self.partition(lo, up, pivot)?;
            if p - lo < up - p {
                self.auxsort(lo, p - 1)?;
                lo = p + 1;
            } else {
                self.auxsort(p + 1, up)?;
                up = p - 1;
            }
        }
        Ok(())
    }

    /// Partitions `lo..=up` around `pivot`, which sits at `up - 1`; returns its final index.
    fn partition(&mut self, lo: i64, up: i64, pivot: Value) -> LibResult<i64> {
        let (mut i, mut j) = (lo, up - 1);
        loop {
            loop {
                i += 1;
                let ai = self.get(i)?;
                if !self.less(ai, pivot)? {
                    break;
                }
                if i == up - 1 {
                    return Err(self.order_error());
                }
            }
            loop {
                j -= 1;
                let aj = self.get(j)?;
                if !self.less(pivot, aj)? {
                    break;
                }
                if j < i {
                    return Err(self.order_error());
                }
            }
            if j < i {
                self.swap(up - 1, i)?;
                return Ok(i);
            }
            self.swap(i, j)?;
        }
    }
}
