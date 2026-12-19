//! The proto image: prototypes serialized for embedding, so startup loads compiled QuenchCode with
//! no parsing. Little-endian; instructions are their words; a constant is tagged: a raw value word
//! (nil, booleans, numbers held inline) or a heap object in its source form (a string, a quoted
//! datum, a wide integer), rebuilt on the loading heap.

use crate::op::Ins;
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::qc::heap::Heap;
use crate::tree::Tree;
use crate::value::Value;

pub const MAGIC: &[u8; 4] = b"QLI1";

/// Constant kinds.
const RAW: u8 = 0;
const OBJECT: u8 = 1;
/// Tree kinds.
const LIST: u8 = 0;
const STR: u8 = 1;
const INT: u8 = 2;
const FLOAT: u8 = 3;
const BOOL: u8 = 4;
const NIL: u8 = 5;

pub fn write(heap: &mut dyn Heap, p: &Proto) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    proto(heap, p, &mut out);
    out
}

fn count(n: usize, out: &mut Vec<u8>) {
    out.extend((n as u32).to_le_bytes());
}

fn bytes(b: &[u8], out: &mut Vec<u8>) {
    count(b.len(), out);
    out.extend(b);
}

fn proto(heap: &mut dyn Heap, p: &Proto, out: &mut Vec<u8>) {
    bytes(p.name.as_bytes(), out);
    bytes(p.source.as_bytes(), out);
    out.extend([p.params, p.vararg as u8, p.regs]);
    out.extend(p.sites.to_le_bytes());
    count(p.code.len(), out);
    p.code.iter().for_each(|i| out.extend(i.0.to_le_bytes()));
    count(p.lines.len(), out);
    p.lines.iter().for_each(|l| out.extend(l.to_le_bytes()));
    count(p.consts.len(), out);
    for &k in &p.consts {
        match heap.tree(k) {
            Some(t) => {
                out.push(OBJECT);
                tree(&t, out);
            }
            None => {
                out.push(RAW);
                out.extend(k.0.to_le_bytes());
            }
        }
    }
    count(p.upvals.len(), out);
    p.upvals.iter().for_each(|u| out.extend([u.in_stack as u8, u.index]));
    count(p.notes.len(), out);
    for n in &p.notes {
        out.extend(n.pc.to_le_bytes());
        out.push(n.slot);
        bytes(n.kind.as_str().as_bytes(), out);
        bytes(n.name.as_bytes(), out);
    }
    count(p.protos.len(), out);
    p.protos.iter().for_each(|c| proto(heap, c, out));
}

fn tree(t: &Tree, out: &mut Vec<u8>) {
    match t {
        Tree::List(items) => {
            out.push(LIST);
            count(items.len(), out);
            items.iter().for_each(|i| tree(i, out));
        }
        Tree::Str(s) => {
            out.push(STR);
            bytes(s, out);
        }
        Tree::Sym(s) => {
            out.push(STR);
            bytes(s.as_bytes(), out);
        }
        Tree::Int(i) => {
            out.push(INT);
            out.extend(i.to_le_bytes());
        }
        Tree::Float(f) => {
            out.push(FLOAT);
            out.extend(f.to_bits().to_le_bytes());
        }
        Tree::Bool(b) => out.extend([BOOL, *b as u8]),
        Tree::Nil | Tree::Node(..) => out.push(NIL),
    }
}

/// Reads an image back, building its heap constants on `heap`.
pub fn read(heap: &mut dyn Heap, image: &[u8]) -> Result<Proto, String> {
    let rest = image.strip_prefix(MAGIC).ok_or("qc image: bad magic")?;
    let mut r = Cursor { bytes: rest, pos: 0 };
    r.proto(heap)
}

struct Cursor<'b> {
    bytes: &'b [u8],
    pos: usize,
}

impl<'b> Cursor<'b> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let s = self.bytes.get(self.pos..self.pos + N).ok_or("qc image: truncated")?;
        self.pos += N;
        Ok(s.try_into().expect("N bytes"))
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.take()?) as usize)
    }
    /// The next `n` bytes.
    fn slice(&mut self, n: usize) -> Result<&'b [u8], String> {
        let s = self.bytes.get(self.pos..self.pos + n).ok_or("qc image: truncated")?;
        self.pos += n;
        Ok(s)
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let n = self.count()?;
        Ok(self.slice(n)?.to_vec())
    }
    /// A counted run of little-endian `N`-byte words, decoded by `word`.
    fn words<const N: usize, T>(&mut self, word: impl Fn([u8; N]) -> T) -> Result<Vec<T>, String> {
        let n = self.count()?;
        Ok(self.slice(n * N)?.chunks_exact(N).map(|c| word(c.try_into().expect("N bytes"))).collect())
    }

    fn proto(&mut self, heap: &mut dyn Heap) -> Result<Proto, String> {
        let name = String::from_utf8(self.bytes()?).map_err(|_| "qc image: name is not UTF-8")?;
        let source = String::from_utf8(self.bytes()?).map_err(|_| "qc image: source is not UTF-8")?;
        let [params, vararg, regs] = self.take()?;
        let sites = u16::from_le_bytes(self.take()?);
        let code = self.words(|w| Ins(u64::from_le_bytes(w)))?;
        let lines = self.words(u32::from_le_bytes)?;
        let consts = (0..self.count()?).map(|_| self.constant(heap)).collect::<Result<_, _>>()?;
        let upvals = (0..self.count()?).map(|_| Ok(UpvalDesc { in_stack: self.u8()? != 0, index: self.u8()? })).collect::<Result<_, String>>()?;
        let notes = (0..self.count()?).map(|_| self.note()).collect::<Result<_, _>>()?;
        let protos = (0..self.count()?).map(|_| self.proto(heap).map(Box::new)).collect::<Result<_, _>>()?;
        Ok(Proto { code, consts, protos, upvals, params, vararg: vararg != 0, regs, sites, lines, notes, name, source })
    }

    fn note(&mut self) -> Result<VarNote, String> {
        let pc = self.u32()?;
        let slot = self.u8()?;
        let kind = VarKind::from_name(&self.bytes()?).ok_or("qc image: unknown variable kind")?;
        let name = String::from_utf8(self.bytes()?).map_err(|_| "qc image: note name is not UTF-8")?;
        Ok(VarNote { pc, slot, kind, name })
    }

    fn constant(&mut self, heap: &mut dyn Heap) -> Result<Value, String> {
        match self.u8()? {
            RAW => Ok(Value(self.u64()?)),
            OBJECT => Ok(heap.datum(&self.tree()?)),
            k => Err(format!("qc image: constant kind {k}")),
        }
    }

    fn tree(&mut self) -> Result<Tree, String> {
        Ok(match self.u8()? {
            LIST => Tree::List((0..self.count()?).map(|_| self.tree()).collect::<Result<_, _>>()?),
            STR => Tree::Str(self.bytes()?),
            INT => Tree::Int(self.u64()? as i64),
            FLOAT => Tree::Float(f64::from_bits(self.u64()?)),
            BOOL => Tree::Bool(self.u8()? != 0),
            NIL => Tree::Nil,
            k => return Err(format!("qc image: tree kind {k}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc::compile::compile_chunk;
    use crate::qc::disasm::disasm;
    use crate::qc::heap::ImageHeap;
    use crate::qc::reader::read_all;

    #[test]
    fn round_trips_through_a_fresh_heap() {
        let src = b"(define (f x) (.. x \"s\")) (define d '(1 (2.5 \"q\") sym #t)) (define big 9007199254740993) (f 1.25)";
        let mut heap = ImageHeap::default();
        let p = compile_chunk(&mut heap, &read_all(src).unwrap(), "main").unwrap();
        let image = write(&mut heap, &p);
        let mut fresh = ImageHeap::default();
        let back = read(&mut fresh, &image).unwrap();
        assert_eq!(disasm(&mut fresh, &back), disasm(&mut heap, &p));
        assert_eq!(write(&mut fresh, &back), image);
    }
}
