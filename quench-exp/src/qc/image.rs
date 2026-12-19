//! The proto image: prototypes serialized for embedding, so startup loads compiled QuenchCode with
//! no parsing. Little-endian; instructions are their words; a constant is tagged: a raw value word
//! (nil, booleans, numbers held inline), a heap object in its source form (a string, a wide
//! integer) or quoted data as its text, rebuilt on the loading heap and Block store.

use crate::block::{Blocks, Ref};
use crate::op::Ins;
use crate::proto::{Proto, UpvalDesc, VarKind, VarNote};
use crate::qc::heap::{Heap, Source};
use crate::qc::reader::read_data;
use crate::value::{TAG_BLOCK, Value};

pub const MAGIC: &[u8; 4] = b"QLI2";

/// Constant kinds.
const RAW: u8 = 0;
const STR: u8 = 1;
const INT: u8 = 2;
const BLOCK: u8 = 3;

/// The image of `p`, whose quoted data are nodes of `b`.
pub fn write(heap: &mut dyn Heap, b: &Blocks, p: &Proto) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    proto(&mut Writer { heap, b }, p, &mut out);
    out
}

struct Writer<'h> {
    heap: &'h mut dyn Heap,
    b: &'h Blocks,
}

fn count(n: usize, out: &mut Vec<u8>) {
    out.extend((n as u32).to_le_bytes());
}

fn bytes(b: &[u8], out: &mut Vec<u8>) {
    count(b.len(), out);
    out.extend(b);
}

fn proto(w: &mut Writer, p: &Proto, out: &mut Vec<u8>) {
    bytes(p.name.as_bytes(), out);
    bytes(p.source.as_bytes(), out);
    out.extend([p.params, p.vararg as u8, p.regs]);
    out.extend(p.sites.to_le_bytes());
    count(p.code.len(), out);
    p.code.iter().for_each(|i| out.extend(i.0.to_le_bytes()));
    count(p.lines.len(), out);
    p.lines.iter().for_each(|l| out.extend(l.to_le_bytes()));
    count(p.consts.len(), out);
    p.consts.iter().for_each(|&k| constant(w, k, out));
    count(p.upvals.len(), out);
    p.upvals.iter().for_each(|u| out.extend([u.in_stack as u8, u.index]));
    count(p.notes.len(), out);
    for n in &p.notes {
        out.extend(n.pc.to_le_bytes());
        out.push(n.slot);
        bytes(n.kind.as_str().as_bytes(), out);
        bytes(n.name(&p.names).as_bytes(), out);
    }
    count(p.protos.len(), out);
    p.protos.iter().for_each(|c| proto(w, c, out));
}

fn constant(w: &mut Writer, k: Value, out: &mut Vec<u8>) {
    if k.is(TAG_BLOCK) {
        let mut text = String::new();
        w.b.write(Ref::node(k.payload() as u32), 0, &mut text);
        out.push(BLOCK);
        return bytes(text.as_bytes(), out);
    }
    match w.heap.source(k) {
        Some(Source::Str(s)) => {
            out.push(STR);
            bytes(&s, out);
        }
        Some(Source::Int(i)) => {
            out.push(INT);
            out.extend(i.to_le_bytes());
        }
        None => {
            out.push(RAW);
            out.extend(k.0.to_le_bytes());
        }
    }
}

/// Reads an image back, building its heap constants on `heap` and its quoted data in `b`.
pub fn read(heap: &mut dyn Heap, b: &mut Blocks, image: &[u8]) -> Result<Proto, String> {
    let rest = image.strip_prefix(MAGIC).ok_or("qc image: bad magic")?;
    let mut r = Cursor { bytes: rest, pos: 0, heap, b };
    r.proto()
}

struct Cursor<'b> {
    bytes: &'b [u8],
    pos: usize,
    heap: &'b mut dyn Heap,
    b: &'b mut Blocks,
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

    fn proto(&mut self) -> Result<Proto, String> {
        let name = String::from_utf8(self.bytes()?).map_err(|_| "qc image: name is not UTF-8")?;
        let source = String::from_utf8(self.bytes()?).map_err(|_| "qc image: source is not UTF-8")?;
        let [params, vararg, regs] = self.take()?;
        let sites = u16::from_le_bytes(self.take()?);
        let code = self.words(|w| Ins(u64::from_le_bytes(w)))?;
        let lines = self.words(u32::from_le_bytes)?;
        let consts = (0..self.count()?).map(|_| self.constant()).collect::<Result<_, _>>()?;
        let upvals = (0..self.count()?).map(|_| Ok(UpvalDesc { in_stack: self.u8()? != 0, index: self.u8()? })).collect::<Result<_, String>>()?;
        let mut names = String::new();
        let notes = (0..self.count()?).map(|_| self.note(&mut names)).collect::<Result<_, _>>()?;
        let protos = (0..self.count()?).map(|_| self.proto().map(Box::new)).collect::<Result<_, _>>()?;
        Ok(Proto { code, consts, protos, upvals, params, vararg: vararg != 0, regs, sites, lines, notes, names, name, source })
    }

    fn note(&mut self, names: &mut String) -> Result<VarNote, String> {
        let pc = self.u32()?;
        let slot = self.u8()?;
        let kind = VarKind::from_name(&self.bytes()?).ok_or("qc image: unknown variable kind")?;
        let name = String::from_utf8(self.bytes()?).map_err(|_| "qc image: note name is not UTF-8")?;
        let start = names.len() as u32;
        names.push_str(&name);
        Ok(VarNote { pc, slot, kind, name: (start, names.len() as u32) })
    }

    fn constant(&mut self) -> Result<Value, String> {
        match self.u8()? {
            RAW => Ok(Value(self.u64()?)),
            STR => {
                let s = self.bytes()?;
                Ok(self.heap.string(&s))
            }
            INT => {
                let i = self.u64()? as i64;
                Ok(self.heap.int(i))
            }
            BLOCK => {
                let text = self.bytes()?;
                let forms = read_data(self.b, &text)?;
                Ok(Value::block(self.b.items(forms.payload())[0].payload()))
            }
            k => Err(format!("qc image: constant kind {k}")),
        }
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
        let (mut heap, mut b) = (ImageHeap::default(), Blocks::default());
        let forms = read_all(&mut b, src).unwrap();
        let p = compile_chunk(&mut heap, &mut b, forms, "main").unwrap();
        let image = write(&mut heap, &b, &p);
        let (mut fresh, mut fresh_b) = (ImageHeap::default(), Blocks::default());
        let back = read(&mut fresh, &mut fresh_b, &image).unwrap();
        assert_eq!(disasm(&mut fresh, &fresh_b, &back), disasm(&mut heap, &b, &p));
        assert_eq!(write(&mut fresh, &fresh_b, &back), image);
    }
}
