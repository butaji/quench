//! The Block forms: `seq`, `if`, `or`, `rt` and `prim`, one rule each, whatever the op. The
//! resume point is saved on a path just before the first prim whose kind needs it, as the Rust
//! printer does; a guard repeated on one path is an error.

use cranelift_codegen::ir::{Block, InstBuilder, Value};

use crate::vm::wire::SOME;
use crate::clif::cx::{Cx, Edge, Learn, Path, Reg, kinds_of, meet_known};
use crate::clif::model::Kind;
use crate::clif::R;
use crate::block::Ref;

/// What a Block leaves behind on its path.
#[derive(Clone, Copy)]
pub struct Flow {
    /// It ends the handler: the current block is terminated.
    pub ends: bool,
    /// The resume point is saved.
    pub saved: bool,
}

/// A `(rt B...)` Block waiting to become a handler of its own.
pub struct Cold {
    pub name: String,
    pub body: Vec<Ref>,
}

impl Cx<'_, '_> {
    pub fn block(&mut self, b: Ref, saved: bool) -> R<Flow> {
        let p = self.prog;
        let items = p.list(b)?;
        match p.sym(items[0])? {
            "seq" => self.seq(&items[1..], saved),
            "if" => self.guarded(items[1], items.get(2).copied(), items.get(3).copied(), saved),
            "or" => self.guarded(items[1], None, items.get(2).copied(), saved),
            "rt" => self.cold(&items[1..]),
            "prim" => {
                let (ends, saved) = self.prim(&items[1..], saved)?;
                Ok(Flow { ends, saved })
            }
            "let" => self.let_in(items[1], |c| c.block(items[2], saved)),
            "set" => {
                let v = self.expr(items[2])?;
                let w1 = match items.get(3) {
                    Some(&e) => self.expr(e)?,
                    None => self.iconst(0),
                };
                let some = self.iconst(SOME as i64);
                self.store_dst(items[1], some, v, w1)?;
                Ok(Flow { ends: false, saved })
            }
            "do" => {
                self.expr(items[1])?;
                Ok(Flow { ends: false, saved })
            }
            other => Err(format!("{}: unknown Block form {other}", self.op)),
        }
    }

    pub fn seq(&mut self, bs: &[Ref], mut saved: bool) -> R<Flow> {
        let tail = self.tail;
        for (n, &b) in bs.iter().enumerate() {
            self.tail = tail && n + 1 == bs.len();
            let flow = self.block(b, saved);
            self.tail = tail;
            let flow = flow?;
            saved = flow.saved;
            if flow.ends {
                if n + 1 < bs.len() {
                    return Err(format!("{}: a Block after the handler ended", self.op));
                }
                return Ok(flow);
            }
        }
        Ok(Flow { ends: false, saved })
    }

    /// A branch Block in `block`, under the guards proved so far (its own end with it); it
    /// joins `join` unless it ended.
    fn arm(&mut self, b: Option<Ref>, block: Block, join: Block, saved: bool, failed: u32) -> R<(Flow, Option<Edge>)> {
        self.b.switch_to_block(block);
        let depth = self.proved.len();
        let outer = self.path.failed;
        self.path.failed += failed;
        let flow = match b {
            Some(b) => self.block(b, saved)?,
            None => Flow { ends: false, saved },
        };
        self.path.failed = outer;
        self.proved.truncate(depth);
        if flow.ends {
            return Ok((flow, None));
        }
        if self.tail {
            self.dispatch_next();
            return Ok((Flow { ends: true, ..flow }, None));
        }
        let edge = self.join_edge(join, None);
        Ok((flow, Some(edge)))
    }

    /// `(if GUARD THEN ELSE)`: an `opt` guard binds its destination on success, a `test` guard
    /// only branches, a `refine` guard reads an option a temporary holds. In region mode a guard
    /// whose condition is a constant prints the arm it takes alone.
    fn guarded(&mut self, guard: Ref, then: Option<Ref>, other: Option<Ref>, saved: bool) -> R<Flow> {
        let p = self.prog;
        // A guard proved on this path holds: its arm is taken, unchecked.
        if self.proved.iter().any(|&g| p.b.same(g, guard)) {
            return self.taken(guard, then, saved, 0);
        }
        let g = p.list(guard)?;
        if p.sym(g[0])? == "prim" {
            let (then_b, else_b, join) = self.guard_blocks(other);
            self.test(g, then_b, else_b)?;
            return self.branch(guard, None, then, other, (then_b, else_b, join), saved);
        }
        let c = self.expr(guard)?;
        if let (Some(_), Some(k)) = (self.region, self.constant(c)) {
            let (taken, failed) = if k != 0 { (then, 0) } else { (other, 1) };
            return self.taken(guard, taken, saved, failed);
        }
        let (then_b, else_b, join) = self.guard_blocks(other);
        self.branch_nz(c, then_b, else_b);
        let learn = self.known.learn.get(&c).cloned();
        self.branch(guard, learn, then, other, (then_b, else_b, join), saved)
    }

    /// The branch Blocks of a guard: the else block is cold when it is a `rt`.
    fn guard_blocks(&mut self, other: Option<Ref>) -> (Block, Block, Block) {
        let (then_b, else_b, join) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        if other.is_some_and(|b| self.prog.head(b) == Some("rt")) {
            self.b.set_cold_block(else_b);
        }
        (then_b, else_b, join)
    }

    /// The arm a constant guard takes, printed in the current block: a failed guard counts as one.
    fn taken(&mut self, guard: Ref, b: Option<Ref>, saved: bool, failed: u32) -> R<Flow> {
        let depth = self.proved.len();
        self.proved.push(guard);
        let outer = self.path.failed;
        self.path.failed += failed;
        let flow = match b {
            Some(b) => self.block(b, saved),
            None => Ok(Flow { ends: false, saved }),
        };
        self.path.failed = outer;
        self.proved.truncate(depth);
        let flow = flow?;
        if flow.ends {
            return Ok(flow);
        }
        if self.tail {
            self.dispatch_next();
            return Ok(Flow { ends: true, ..flow });
        }
        Ok(flow)
    }

    /// Both arms of a branched guard (its condition emitted, `learn` the facts its taken branch
    /// proves): each arm starts from what the guard's path knew, and the join knows what both do.
    fn branch(&mut self, guard: Ref, learn: Option<Learn>, then: Option<Ref>, other: Option<Ref>, blocks: (Block, Block, Block), saved: bool) -> R<Flow> {
        let (then_b, else_b, join) = blocks;
        let snap = self.known.clone();
        if let Some(l) = learn {
            for w in l.words {
                if let (Some(fact), None) = (l.fact, self.constant(w)) {
                    self.known.facts.insert(w, fact);
                    self.known.tested.insert(w);
                }
            }
            if let Some((t, shape)) = l.table {
                // The table word is the shape: so is every register that holds it.
                self.known.shapes.insert(t, shape);
                let regs: Vec<usize> = self.known.holds.iter().filter(|&(_, &v)| v == t).map(|(&r, _)| r).collect();
                for r in regs {
                    self.known.env.insert(r, Reg::Table(shape));
                }
            }
        }
        self.proved.push(guard);
        let before = self.path.clone();
        let (tf, then_edge) = self.arm(then, then_b, join, saved, 0)?;
        let named = self.path.named;
        let after_then = std::mem::replace(&mut self.path, Path { named, ..before.clone() });
        let then_known = std::mem::replace(&mut self.known, snap.clone());
        self.proved.pop();
        let (ef, else_edge) = self.arm(other, else_b, join, saved, 1)?;
        let else_known = std::mem::replace(&mut self.known, snap.clone());
        // After the join: written if either arm wrote, dead only if both arms are.
        self.path.wrote |= after_then.wrote;
        self.path.reads.extend(after_then.reads);
        self.path.written = self.path.written.union(after_then.written);
        self.path.wrote_from = self.path.wrote_from.min(after_then.wrote_from);
        self.path.dead = before.dead || (after_then.dead || tf.ends) && (self.path.dead || ef.ends);
        let saved = match (tf.ends, ef.ends) {
            (true, _) => ef.saved,
            (_, true) => tf.saved,
            _ => tf.saved && ef.saved,
        };
        let ends = tf.ends && ef.ends;
        self.known = match (tf.ends, ef.ends) {
            (true, false) => else_known,
            (false, true) => then_known,
            _ => meet_known(&then_known, &else_known, snap),
        };
        let edges: Vec<_> = then_edge.into_iter().chain(else_edge).collect();
        self.known.frame = self.join_frames(join, &edges);
        if !ends {
            self.b.switch_to_block(join);
        }
        Ok(Flow { ends, saved })
    }

    /// The branch of a guard prim: to `then` (its destination bound) or `other`.
    fn test(&mut self, g: &[Ref], then: Block, other: Block) -> R<()> {
        let p = self.prog;
        let (kind, name) = self.callee(g[1])?;
        // A guard writes no register (its result is a temporary), so the kinds it leaves stand.
        let env = self.known.env.clone();
        match kind {
            Kind::Test => {
                let r = self.call(&name, &g[2..])?;
                self.known.env = kinds_of(env);
                self.branch_nz(r.word, then, other);
            }
            Kind::Opt => {
                let r = self.call(&name, &g[3..])?;
                self.known.env = kinds_of(env);
                let (w0, w1) = r.coded.ok_or_else(|| format!("{}: guard {name} returns no option", self.op))?;
                self.bind_on_success(g[2], r.word, w0, w1, then, other)?;
            }
            Kind::Refine => {
                let n = p.int(p.list(g[3])?[1])?;
                let (code, w0, w1) = (self.temp_read(n, 0), self.temp_read(n, 1), self.temp_read(n, 2));
                self.bind_on_success(g[2], code, w0, w1, then, other)?;
            }
            _ => return Err(format!("{}: {name} is not a guard", self.op)),
        }
        Ok(())
    }

    /// Branches on the code; the destination is stored at the start of the success block.
    fn bind_on_success(&mut self, dst: Ref, code: Value, w0: Value, w1: Value, then: Block, other: Block) -> R<()> {
        let bind = self.b.create_block();
        self.branch_eq(code, SOME as i64, bind, other);
        self.b.switch_to_block(bind);
        let some = self.iconst(SOME as i64);
        self.store_dst(dst, some, w0, w1)?;
        self.b.ins().jump(then, &[]);
        Ok(())
    }

    /// `(rt B...)`: a handler of its own, tail-called.
    fn cold(&mut self, bs: &[Ref]) -> R<Flow> {
        if self.path.dead {
            self.b.ins().trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
            return Ok(Flow { ends: true, saved: true });
        }
        // A region's cold handler is named by its Blocks, so every cell of the op shares it.
        let name = match self.region {
            Some(_) => format!("{}#{}", self.op, bs.iter().map(|b| b.0.to_string()).collect::<Vec<_>>().join(".")),
            None => format!("{}_slow{}", self.op, self.declared.len()),
        };
        self.jump_to(&name)?;
        self.colds.push(Cold { name, body: bs.to_vec() });
        Ok(Flow { ends: true, saved: true })
    }
}
