//! Blocks as QuenchCode values: a `TAG_BLOCK` value is a node of `Vm::blocks`, and `get`, `len`
//! and `put!` on it read and write the store in place. Symbols read as heap strings, interned
//! once per symbol when the store gains them.

use super::Vm;
use crate::block::{Blocks, Kind, Ref};
use super::arith::N;
use crate::value::{FIRST, TAG_BIGINT, TAG_BLOCK, TAG_STR, Value};

impl Vm {
    /// Interns the store's symbols made since the last call as heap strings.
    pub fn adopt_syms(&mut self) {
        for s in self.block_strs.len()..self.blocks.syms.len() {
            let v = self.heap.str_value(self.blocks.syms.bytes(s as u32));
            self.block_strs.push(v);
        }
    }

    /// Truncates the Block store and the VM's symbol cache back to `mark`. Every live
    /// AST that remains must predate `mark`; strings that cached a dropped symbol id
    /// are reset so they re-intern if converted again.
    pub fn truncate_blocks(&mut self, mark: crate::block::Mark) {
        let old = self.blocks.syms.len();
        let syms = self.blocks.truncate_symbols(mark);
        if self.block_strs.len() > syms {
            self.block_strs.truncate(syms);
        }
        if syms < old {
            // SAFETY: the interner holds live strings of this VM.
            unsafe {
                for p in self.heap.strs.iter() {
                    let sym = (*p).sym;
                    if sym != crate::heap::str::NO_SYM && sym as usize >= syms {
                        (*p).sym = crate::heap::str::NO_SYM;
                    }
                }
            }
        }
    }

    /// Runs `f` with the store out of the VM, so `f` reads the store while it uses the VM (a
    /// compiler reading source and making constants); the store's nodes stay the VM's.
    pub fn with_blocks<T>(&mut self, f: impl FnOnce(&mut Vm, &mut Blocks) -> T) -> T {
        let mut b = std::mem::replace(&mut self.blocks, Blocks::lent());
        let r = f(self, &mut b);
        self.blocks = b;
        self.adopt_syms();
        r
    }

    /// The value `r` denotes.
    #[inline]
    pub fn block_value(&mut self, r: Ref) -> Value {
        match r.kind() {
            Kind::Node => Value::block(r.payload()),
            Kind::Int => Value::int(r.int()),
            Kind::Sym | Kind::Str => self.block_strs[r.payload() as usize],
            Kind::Float => Value::float(f64::from_bits(self.blocks.wide(r))),
            Kind::Wide => self.int(self.blocks.wide(r) as i64),
            Kind::Const if r == Ref::TRUE || r == Ref::FALSE => Value::bool(r == Ref::TRUE),
            Kind::Const => Value::NIL,
        }
    }

    /// `b[k]` of the Block `b`: nil past its items.
    #[inline(always)]
    pub(crate) extern "rust-preserve-none" fn block_get(&mut self, b: Value, k: Value) -> Value {
        if let Some(id) = b.record_id() { return self.record_get(id, k); }
        let i = k.as_int().wrapping_sub(FIRST) as usize;
        match self.blocks.items(b.payload() as u32).get(i).filter(|_| k.is_int()).copied() {
            Some(r) => self.block_value(r),
            None => Value::NIL,
        }
    }

    /// Reads an item from a raw QuenchCode Block Value.
    ///
    /// # Safety
    /// `b` must be a live `TAG_BLOCK` node or scratch record stored in this VM. The returned Value
    /// belongs to this VM and must be rooted before a collection if retained.
    pub unsafe extern "rust-preserve-none" fn block_get_unchecked(&mut self, b: Value, k: Value) -> Value {
        // SAFETY: forwarded from this function's caller.
        self.block_get(b, k)
    }

    /// `#b` of the Block `b`.
    #[inline]
    pub(crate) fn block_len(&self, b: Value) -> usize {
        if let Some(id) = b.record_id() { return self.host.records.as_ref().unwrap().len(id); }
        self.blocks.items(b.payload() as u32).len()
    }

    /// Gets the length of a raw QuenchCode Block Value.
    ///
    /// # Safety
    /// `b` must be a live `TAG_BLOCK` node or scratch record stored in this VM.
    pub unsafe fn block_len_unchecked(&self, b: Value) -> usize {
        // SAFETY: forwarded from this function's caller.
        self.block_len(b)
    }

    /// `b[k] = v` of the Block `b`. Past its last item, `v` (nil is nothing) is appended as a residual
    /// item, as `code` makes one (`residual::form`): how residual forms are built. Nil past the
    /// items is already there, as in a list; Err when `b` has no item `k` for another value or `v`
    /// is not source data.
    pub(crate) fn block_put(&mut self, b: Value, k: Value, v: Value) -> Result<(), Value> {
        if let Some(id) = b.record_id() { return self.record_put(id, k, v); }
        let i = k.as_int().wrapping_sub(FIRST) as usize;
        if k.is_int() && i == self.block_len(b) {
            if !v.is_nil() {
                let r = crate::qc::residual::form(&self.host, &mut self.blocks, v, crate::qc::residual::Mode::Code);
                self.adopt_syms();
                self.blocks.grow(b.payload() as u32, r);
            }
            return Ok(());
        }
        if b.payload() as u32 >= self.host.code_from && k.is_int() && i < self.block_len(b) {
            // A residual node's item is code, as `code` makes it.
            let r = crate::qc::residual::form(&self.host, &mut self.blocks, v, crate::qc::residual::Mode::Code);
            self.adopt_syms();
            self.blocks.set_item(b.payload() as u32, i, r);
            return Ok(());
        }
        let r = self.block_ref(v);
        match r {
            Some(r) if k.is_int() && self.blocks.set_item(b.payload() as u32, i, r) => Ok(()),
            Some(Ref::NIL) if k.is_int() && i >= self.block_len(b) => Ok(()),
            _ => Err(self.error_msg("block item out of range or not source data")),
        }
    }

    /// Stores a raw Value as an item of a raw QuenchCode Block Value.
    ///
    /// # Safety
    /// `b` must be a live `TAG_BLOCK` node or scratch record stored in this VM. Any heap pointer in
    /// `k` and `v` must be live and owned by this VM.
    pub unsafe fn block_put_unchecked(&mut self, b: Value, k: Value, v: Value) -> Result<(), Value> {
        // SAFETY: forwarded from this function's caller.
        self.block_put(b, k, v)
    }

    /// The `Ref` of source datum `v`: a number, a string, a boolean, nil or a Block.
    fn block_ref(&mut self, v: Value) -> Option<Ref> {
        Some(match v.tag() {
            _ if v.is_float() => self.blocks.float(v.as_float()),
            _ if v.is_int() => self.blocks.int(v.as_int()),
            TAG_BIGINT => match super::arith::number(v)? {
                N::I(i) => self.blocks.int(i),
                N::F(f) => self.blocks.float(f),
            },
            TAG_BLOCK if v.record_id().is_none() => Ref::node(v.payload() as u32),
            TAG_STR => {
                // SAFETY: a string value references a live string.
                let r = Ref::of(Kind::Str, unsafe { crate::qc::residual::sym(&mut self.blocks, v.as_ptr()) });
                self.adopt_syms();
                r
            }
            _ if v.is_nil() => Ref::NIL,
            _ if v == Value::TRUE || v == Value::FALSE => Ref::bool(v == Value::TRUE),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_lists_match_tables_across_holes_and_iteration() {
        let mut vm = Vm::new();
        let values = [Value::int(5), Value::NIL, Value::int(7)];
        let table = crate::qc::rt::list(&mut vm, &values);
        vm.host.records = Some(Default::default());
        let record = crate::qc::rt::list(&mut vm, &values);
        let label = vm.string(b"label");
        for (key, value) in [
            (label, Value::TRUE),
            (Value::int(2), Value::int(6)),
            (Value::int(2), Value::NIL),
            (Value::int(3), Value::NIL),
        ] {
            vm.block_put(record, key, value).unwrap();
            vm.set(table, key, value).unwrap();
            assert_eq!(Some(vm.block_len(record)), vm.raw_len(table));
            let mut cursor = Value::NIL;
            let mut count = 0;
            while let Some((key, value)) = vm.next(record, cursor).unwrap() {
                assert_eq!(vm.get(table, key), value);
                cursor = key;
                count += 1;
                assert!(count <= values.len() + 1);
            }
            let mut cursor = Value::NIL;
            while let Some((key, value)) = vm.next(table, cursor).unwrap() {
                assert_eq!(vm.block_get(record, key), value);
                cursor = key;
                count -= 1;
            }
            assert_eq!(count, 0);
        }
        assert!(vm.next(Value::NIL, Value::NIL).is_err());
    }
}
