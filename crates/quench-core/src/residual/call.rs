//! Calls and argument binding in printed code: a call pushes its callee and arguments, then makes
//! the call (or hands it to the trampoline in tail position); a leaf call binds its arguments to
//! its parameters' slots.

use crate::residual::exec::{Args, Callee, Exit, Flow, Node, Operand, Program, State, Step, invoke, push_args};

/// What a call calls: a residual function, or the value an expression evaluates to.
pub(super) enum Target {
    Func(u32),
    Computed(Node),
}

/// A call: the callee (a computed one is pushed, so it is a root while the arguments are
/// computed) and the arguments, then the call itself. The stack is back at its height on entry.
pub(super) fn call(target: Target, args: Vec<Operand>, tail: bool) -> Node {
    Box::new(move |prog, st, base| {
        let mark = st.stack.len();
        let result = call_once(&target, &args, tail, prog, st, base);
        st.stack.truncate(mark);
        result
    })
}

fn call_once(target: &Target, args: &[Operand], tail: bool, prog: &Program, st: &mut State, base: usize) -> Step {
    let callee = match target {
        Target::Computed(node) => {
            let v = node(prog, st, base)?;
            st.stack.push(v);
            Callee::Value(v)
        }
        Target::Func(f) => Callee::Func(*f),
    };
    let start = push_args(prog, st, base, args)?;
    if tail {
        let values: Args = st.stack.drain(start..).collect();
        Err(Box::new(Exit::Tail(callee, values)))
    } else {
        invoke(prog, st, callee, start)
    }
}

/// Writes each argument to its parameter's slot in the frame at `base`. Staged, every argument is
/// computed first and pushed (a root while the next one runs), then copied into the slots.
pub(super) fn bind_args(prog: &Program, st: &mut State, base: usize, slots: &[usize], args: &[Operand], staged: bool) -> Result<(), Flow> {
    if staged {
        let start = push_args(prog, st, base, args)?;
        for (k, &i) in slots.iter().enumerate() {
            st.stack[base + i] = st.stack[start + k];
        }
        st.stack.truncate(start);
        return Ok(());
    }
    for (&i, arg) in slots.iter().zip(args) {
        let v = arg.get(prog, st, base)?;
        st.stack[base + i] = v;
    }
    Ok(())
}
