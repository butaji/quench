//! Running printed residual code: frames are windows of one word stack, functions are closures
//! over a frame base, and calls go through one trampoline.
//!
//! Garbage collection (`Heap::collect`) runs in the trampoline before a closure-printed function's
//! body, after its arguments and captures are on the stack, and in register code at its allocation
//! sites and loop back-edges (`maybe_collect`), where every live value is in a frame slot. The roots
//! are then the stack and the program's constants; closures and cells are reached from the words
//! that name them. So a value a node holds in a Rust local must be on the stack before any call it
//! makes: a call pushes its computed callee and each argument as it is computed (`push_args`), and
//! a row pushes its earlier arguments only when a later one may call (`row_node`). A node that
//! holds a value across no call (a branch's test, a `let` before its store) needs no root. A tail
//! call's arguments leave the stack only between the callee's return and the trampoline's next
//! entry, where no collection can run; `Exit::Tail` carries them. Register code's calls between
//! register functions take their frames on the stack itself (`regs::run`), so they allocate nothing.

use smallvec::SmallVec;

use crate::cost::residual::Entry;
use crate::domain::{Domain, VARIADIC};
use crate::heap::Heap;
use crate::kernel::Fault;
use crate::repr::word::{Boxed, Shape};
use crate::residual::regs::{self, Code, Frame, Mark};

/// Arguments of one call, inline for the common small arities.
pub type Args = SmallVec<[Boxed; 6]>;

/// Why a node did not produce a value: a fault, an abort to the nearest `reset`, or a call in
/// tail position for the enclosing trampoline to make.
pub enum Exit {
    Fault(Fault<Boxed>),
    Abort(Boxed),
    Tail(Callee, Args),
}

/// A node's exit other than a value. Boxed, so a [`Step`] is two words and returns in registers
/// (a node is called once per evaluated expression; an exit is rare, a tail call aside).
pub type Flow = Box<Exit>;

/// The exit of a fault.
pub fn fault(f: Fault<Boxed>) -> Flow {
    Box::new(Exit::Fault(f))
}

#[derive(Clone, Copy)]
pub enum Callee {
    Func(u32),
    Value(Boxed),
}

pub type Step = Result<Boxed, Flow>;

/// A printed expression: runs on the frame starting at `base` in the state's stack.
pub type Node = Box<dyn Fn(&Program, &mut State, usize) -> Step>;

/// A printed argument. A frame slot or a constant is read in place, with no node call; any other
/// expression runs as its node.
pub enum Operand {
    Slot(usize),
    Const(Boxed),
    Node(Node),
}

impl Operand {
    #[inline]
    pub fn get(&self, prog: &Program, st: &mut State, base: usize) -> Step {
        match self {
            Self::Slot(i) => Ok(st.stack[base + *i]),
            Self::Const(v) => Ok(*v),
            Self::Node(n) => n(prog, st, base),
        }
    }
}

/// A printed function: `params` arguments, then `captures` captured values, then its locals.
/// A variadic function (`(fn args body)`) takes any number of arguments, which `enter` packs
/// into one list: then `params` is 1, the list.
pub struct Func {
    pub params: usize,
    pub variadic: bool,
    pub captures: usize,
    pub slots: usize,
    pub body: Node,
    /// The function's source, kept only when profiling (`QUENCH_CORE_PROFILE`).
    pub label: String,
    /// The register code of the body, when it is printed (the default): run in place of `body`.
    pub regs: Option<Code>,
    /// What one entry costs (`cost::residual`), for the counted-execution report.
    pub entry: Entry,
}

impl Func {
    /// The arity `fn-arity` reports: the fixed parameter count, or `VARIADIC`.
    #[must_use]
    pub fn arity(&self) -> i64 {
        if self.variadic { VARIADIC } else { self.params as i64 }
    }
}

pub struct Program {
    pub funcs: Vec<Func>,
    pub main: u32,
    /// Every constant word the printer made: quoted data the printed nodes return.
    pub constants: Vec<Boxed>,
    pub native: Native,
}

/// The functions a program runs as machine code (`residual::native`): how many are compiled so far
/// (a body compiles when it gets hot), and the owner of their code, which lives as long as the program.
#[derive(Default)]
pub struct Native {
    pub count: std::rc::Rc<std::cell::Cell<usize>>,
    pub code: Option<Box<dyn std::any::Any>>,
}

/// The mutable world a residual program runs in.
pub struct State {
    pub heap: Heap,
    pub stack: Vec<Boxed>,
    /// The callers the register loop is inside of (`regs::run`): their frames are on `stack`.
    pub frames: Vec<Frame>,
    /// The open resets of the register loop (`Enter`), innermost last.
    pub marks: Vec<Mark>,
    /// Calls per function, when profiling.
    pub profile: Option<Vec<u64>>,
    /// What the run executed, when counting (`counters`).
    pub counts: super::counters::Counters,
    nil: Boxed,
    false_: Boxed,
}

impl State {
    #[must_use]
    pub fn new(mut heap: Heap) -> Self {
        let (nil, false_) = (heap.nil(), heap.truth(false));
        Self { heap, stack: Vec::new(), frames: Vec::new(), marks: Vec::new(), profile: None, counts: Default::default(), nil, false_ }
    }

    #[must_use]
    pub fn truthy(&self, v: Boxed) -> bool {
        v != self.nil && v != self.false_
    }

    #[must_use]
    pub const fn nil(&self) -> Boxed {
        self.nil
    }

    /// The two words that are false (`truthy`): nil and false.
    #[must_use]
    pub const fn falsy(&self) -> [Boxed; 2] {
        [self.nil, self.false_]
    }

    /// A closure of `func`, of `arity` parameters, over `captured`.
    pub fn closure(&mut self, func: u32, arity: i64, captured: Box<[Boxed]>) -> Boxed {
        self.heap.new_closure(func, arity, captured)
    }
}

/// Pushes the values of `args` (evaluated in the frame at `base`) onto the stack, one by one, so
/// each is a root while the next is computed. Returns where they start; on a flow the pushes are
/// undone.
pub fn push_args(prog: &Program, st: &mut State, base: usize, args: &[Operand]) -> Result<usize, Flow> {
    let start = st.stack.len();
    for a in args {
        match a.get(prog, st, base) {
            Ok(v) => st.stack.push(v),
            Err(flow) => {
                st.stack.truncate(start);
                return Err(flow);
            }
        }
    }
    Ok(start)
}

/// Calls `callee` on the arguments at `start..` of the stack (pushed by `push_args`), then keeps
/// making the tail calls the body returns. The stack is back at `start` when this returns.
pub fn invoke(prog: &Program, st: &mut State, callee: Callee, start: usize) -> Step {
    let result = trampoline(prog, st, callee, start);
    st.stack.truncate(start);
    result
}

fn trampoline(prog: &Program, st: &mut State, mut callee: Callee, start: usize) -> Step {
    loop {
        let func = enter(prog, st, callee, start)?;
        let f = &prog.funcs[func as usize];
        if f.regs.is_none() {
            maybe_collect(prog, st);
        }
        if let Some(counts) = st.profile.as_mut() {
            counts[func as usize] += 1;
        }
        let result = match &f.regs {
            Some(code) => {
                regs::frame_up(st, code, start);
                regs::run(prog, st, func, start)
            }
            None => {
                let nil = st.nil;
                st.stack.resize(start + f.slots, nil);
                (f.body)(prog, st, start)
            }
        };
        st.stack.truncate(start);
        match result {
            Err(flow) => match *flow {
                Exit::Tail(next, next_args) => {
                    st.stack.extend(next_args);
                    callee = next;
                }
                exit => return Err(Box::new(exit)),
            },
            ok => return ok,
        }
    }
}

/// Checks the callee and pushes the captures after the arguments; returns the function to run.
fn enter(prog: &Program, st: &mut State, callee: Callee, start: usize) -> Result<u32, Flow> {
    let (func, closure) = match callee {
        Callee::Func(f) => (f, None),
        Callee::Value(v) => match v.shape() {
            Shape::Func(c) => (st.heap.closure(c).func, Some(c)),
            _ => return Err(fault(Fault::NotCallable(v))),
        },
    };
    let f = &prog.funcs[func as usize];
    if f.variadic {
        let all: Vec<Boxed> = st.stack.drain(start..).collect();
        let list = st.heap.list(&all);
        st.stack.push(list);
    } else if st.stack.len() - start != f.params {
        return Err(fault(Fault::Arity("closure")));
    }
    if let Some(c) = closure {
        st.stack.extend_from_slice(st.heap.closure(c).captured);
    }
    Ok(func)
}

/// Collects the heap when enough has been allocated. Called where every live value is on the
/// stack (a closure-printed function's entry, a register function's allocation sites and loop
/// back-edges), which makes every live value a root.
#[inline]
pub fn maybe_collect(prog: &Program, st: &mut State) {
    if st.heap.collect_due() {
        let State { heap, stack, .. } = st;
        heap.collect([&stack[..], &prog.constants[..]]);
    }
}

/// Runs the program's main function.
pub fn run_main(prog: &Program, st: &mut State) -> Step {
    let start = st.stack.len();
    invoke(prog, st, Callee::Func(prog.main), start)
}
