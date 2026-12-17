//! Running printed residual code: frames are windows of one word stack, functions are closures
//! over a frame base, and calls go through one trampoline.

use smallvec::SmallVec;

use crate::domain::Domain;
use crate::heap::Heap;
use crate::kernel::Fault;
use crate::repr::word::{Boxed, Shape};

/// Arguments of one call, inline for the common small arities.
pub type Args = SmallVec<[Boxed; 6]>;

/// Why a node did not produce a value: a fault, an abort to the nearest `reset`, or a call in
/// tail position for the enclosing trampoline to make.
pub enum Flow {
    Fault(Fault<Boxed>),
    Abort(Boxed),
    Tail(Callee, Args),
}

#[derive(Clone, Copy)]
pub enum Callee {
    Func(u32),
    Value(Boxed),
}

pub type Step = Result<Boxed, Flow>;

/// A printed expression: runs on the frame starting at `base` in the state's stack.
pub type Node = Box<dyn Fn(&Program, &mut State, usize) -> Step>;

/// A printed function: `params` arguments, then `captures` captured values, then its locals.
pub struct Func {
    pub params: usize,
    pub captures: usize,
    pub slots: usize,
    pub body: Node,
    /// The function's source, kept only when profiling (`QUENCH_CORE_PROFILE`).
    pub label: String,
}

pub struct Program {
    pub funcs: Vec<Func>,
    pub main: u32,
    pub native: Native,
}

/// The functions a program runs as machine code (`residual::native`): how many, and the code they
/// run from, which lives as long as the program.
#[derive(Default)]
pub struct Native {
    pub count: usize,
    pub code: Option<Box<dyn std::any::Any>>,
}

struct Closure {
    func: u32,
    captured: Box<[Boxed]>,
}

/// The mutable world a residual program runs in.
pub struct State {
    pub heap: Heap,
    pub stack: Vec<Boxed>,
    closures: Vec<Closure>,
    /// Calls per function, when profiling.
    pub profile: Option<Vec<u64>>,
    nil: Boxed,
    false_: Boxed,
}

impl State {
    #[must_use]
    pub fn new(mut heap: Heap) -> Self {
        let (nil, false_) = (heap.nil(), heap.truth(false));
        Self { heap, stack: Vec::new(), closures: Vec::new(), profile: None, nil, false_ }
    }

    #[must_use]
    pub fn truthy(&self, v: Boxed) -> bool {
        v != self.nil && v != self.false_
    }

    #[must_use]
    pub const fn nil(&self) -> Boxed {
        self.nil
    }

    /// A closure of `func` over `captured`.
    pub fn closure(&mut self, func: u32, captured: Box<[Boxed]>) -> Boxed {
        let index = u32::try_from(self.closures.len()).expect("closure table overflow");
        self.closures.push(Closure { func, captured });
        Boxed::func(index)
    }
}

/// Calls `callee` with `args`, then keeps making the tail calls the body returns.
pub fn invoke(prog: &Program, st: &mut State, mut callee: Callee, mut args: Args) -> Step {
    loop {
        let func = enter(prog, st, callee, &mut args)?;
        if let Some(counts) = st.profile.as_mut() {
            counts[func as usize] += 1;
        }
        let base = st.stack.len() - prog.funcs[func as usize].params - prog.funcs[func as usize].captures;
        let slots = prog.funcs[func as usize].slots;
        let nil = st.nil;
        st.stack.resize(base + slots, nil);
        let result = (prog.funcs[func as usize].body)(prog, st, base);
        st.stack.truncate(base);
        match result {
            Err(Flow::Tail(next, next_args)) => (callee, args) = (next, next_args),
            other => return other,
        }
    }
}

/// Pushes the arguments and captures of a call; returns the function to run.
fn enter(prog: &Program, st: &mut State, callee: Callee, args: &mut Args) -> Result<u32, Flow> {
    let (func, closure) = match callee {
        Callee::Func(f) => (f, None),
        Callee::Value(v) => match v.shape() {
            Shape::Func(c) => (st.closures[c as usize].func, Some(c as usize)),
            _ => return Err(Flow::Fault(Fault::NotCallable(v))),
        },
    };
    if args.len() != prog.funcs[func as usize].params {
        return Err(Flow::Fault(Fault::Arity("closure")));
    }
    st.stack.extend(args.drain(..));
    if let Some(c) = closure {
        for i in 0..st.closures[c].captured.len() {
            let v = st.closures[c].captured[i];
            st.stack.push(v);
        }
    }
    Ok(func)
}

/// Runs the program's main function.
pub fn run_main(prog: &Program, st: &mut State) -> Step {
    invoke(prog, st, Callee::Func(prog.main), Args::new())
}
