//! The heap of a run: the mutable objects (blocks, closures, continuations) in one arena, addressed by
//! `Ptr` handles. The bytecode VM collects it by mark-sweep at its safe points, from the values it
//! holds, so a cycle of objects is reclaimed like any other garbage. Pairs stay `Rc`: they are
//! immutable, so they close no cycle, and marking walks through them to the handles they hold.

use std::collections::HashSet;
use std::rc::Rc;

use super::Value;
use super::bcvm::Kont;

/// An arena handle: an index into the heap's objects.
pub type Ptr = u32;

pub enum Obj {
    Free,
    Block(Box<[Value]>),
    /// A closure: its code (an index into the program's code arena) and its captured values.
    Clo(u32, Box<[Value]>),
    Kont(Box<Kont>),
}

/// The objects, the free handles, and the arena size from which a collection may run.
#[derive(Default)]
pub struct Heap { objs: Vec<Obj>, free: Vec<Ptr>, live: usize, limit: usize }

impl Heap {
    pub fn alloc(&mut self, o: Obj) -> Ptr {
        self.live += 1;
        match self.free.pop() {
            Some(p) => { self.objs[p as usize] = o; p }
            None => { self.objs.push(o); (self.objs.len() - 1) as Ptr }
        }
    }

    #[inline]
    pub fn get(&self, p: Ptr) -> &Obj { &self.objs[p as usize] }

    #[inline]
    pub fn get_mut(&mut self, p: Ptr) -> &mut Obj { &mut self.objs[p as usize] }

    /// Whether the objects allocated since the last collection, with the survivors, reach the limit.
    #[inline]
    pub fn due(&self) -> bool { self.live >= self.limit }

    /// The cells of the block `v` refers to.
    #[inline]
    pub fn block(&self, v: &Value) -> Result<&[Value], String> {
        match v { Value::Ptr(p) => match self.get(*p) { Obj::Block(c) => Ok(c), _ => Err(not_block(v)) }, _ => Err(not_block(v)) }
    }

    #[inline]
    pub fn block_mut(&mut self, v: &Value) -> Result<&mut [Value], String> {
        match v { Value::Ptr(p) => match self.get_mut(*p) { Obj::Block(c) => Ok(c), _ => Err(not_block(v)) }, _ => Err(not_block(v)) }
    }

    /// Frees every object that `roots` do not reach. The next collection waits for twice the live
    /// objects plus the pairs this one visited, so its cost (which walks the pairs) stays amortized.
    pub fn collect<'a>(&mut self, roots: impl IntoIterator<Item = &'a Value>) {
        let mut marked = vec![false; self.objs.len()];
        let (mut todo, mut ptrs): (Vec<&Value>, Vec<Ptr>) = (roots.into_iter().collect(), Vec::new());
        let mut pairs = HashSet::new();
        loop {
            while let Some(v) = todo.pop() {
                match v {
                    Value::Ptr(p) => if !std::mem::replace(&mut marked[*p as usize], true) { ptrs.push(*p) },
                    Value::Pair(q) => if pairs.insert(Rc::as_ptr(q)) { todo.extend([&q.0, &q.1]) },
                    _ => {}
                }
            }
            let Some(p) = ptrs.pop() else { break };
            match &self.objs[p as usize] {
                Obj::Block(cells) | Obj::Clo(_, cells) => todo.extend(cells.iter()),
                Obj::Kont(k) => {
                    todo.extend(&k.regs);
                    for e in k.frames.iter().chain([&k.live]) { if !std::mem::replace(&mut marked[e.clo as usize], true) { ptrs.push(e.clo) } }
                }
                Obj::Free => {}
            }
        }
        self.free.clear();
        for (i, (o, m)) in self.objs.iter_mut().zip(&marked).enumerate() {
            if !m { *o = Obj::Free }
            if matches!(o, Obj::Free) { self.free.push(i as Ptr) }
        }
        self.live = self.objs.len() - self.free.len();
        self.limit = (2 * self.live + pairs.len()).max(1 << 14);
    }
}

fn not_block(v: &Value) -> String { format!("expected a heap block, got {}", super::show(v)) }
