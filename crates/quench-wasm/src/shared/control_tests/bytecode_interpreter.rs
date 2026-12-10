//! Wasm control-flow tests: bytecode interpreter.

use super::*;

/// The interpreter source; `PROGRAM` is replaced by the encoded program.
const INTERPRETER: &str = r#"(module
      (memory 1)
      (func $interpret (result i32)
        (local $pc i32) (local $sp i32) (local $next i32) (local $top i32)
        (local.set $sp (i32.const 2048))
        (loop $dispatch
          (block $advance (block $halt (block $jnz (block $subi (block $add
          (block $mul (block $dup (block $store (block $load (block $push
            (local.set $next (i32.add (local.get $pc) (i32.const 4)))
            (br_table $push $load $store $dup $mul $add $subi $jnz $halt $halt
              (i32.load (local.get $pc))))
            (i32.store (local.get $sp) (i32.load offset=4 (local.get $pc)))
            (br $advance))
           (i32.store (local.get $sp) (i32.load offset=1024
             (i32.shl (i32.load offset=4 (local.get $pc)) (i32.const 2))))
           (br $advance))
          (local.set $sp (i32.add (local.get $sp) (i32.const -4)))
          (i32.store offset=1024 (i32.shl (i32.load offset=4 (local.get $pc)) (i32.const 2))
            (i32.load (local.get $sp)))
          (local.set $pc (i32.add (local.get $pc) (i32.const 8)))
          (br $dispatch))
         (i32.store (local.get $sp) (i32.load (i32.add (local.get $sp) (i32.const -4))))
         (local.set $sp (i32.add (local.get $sp) (i32.const 4)))
         (local.set $pc (local.get $next))
         (br $dispatch))
        (local.set $sp (i32.add (local.get $sp) (i32.const -4)))
        (local.set $top (i32.add (local.get $sp) (i32.const -4)))
        (i32.store (local.get $top)
          (i32.mul (i32.load (local.get $top)) (i32.load (local.get $sp))))
        (local.set $pc (local.get $next))
        (br $dispatch))
       (local.set $sp (i32.add (local.get $sp) (i32.const -4)))
       (local.set $top (i32.add (local.get $sp) (i32.const -4)))
       (i32.store (local.get $top)
         (i32.add (i32.load (local.get $top)) (i32.load (local.get $sp))))
       (local.set $pc (local.get $next))
       (br $dispatch))
      (local.set $top (i32.add (local.get $sp) (i32.const -4)))
      (i32.store (local.get $top)
        (i32.sub (i32.load (local.get $top)) (i32.load offset=4 (local.get $pc))))
      (local.set $pc (i32.add (local.get $pc) (i32.const 8)))
      (br $dispatch))
     (local.set $sp (i32.add (local.get $sp) (i32.const -4)))
     (local.set $pc (select (i32.load offset=4 (local.get $pc))
       (i32.add (local.get $pc) (i32.const 8)) (i32.load (local.get $sp))))
     (br $dispatch))
    (return (i32.load (i32.add (local.get $sp) (i32.const -4)))))
          (local.set $sp (i32.add (local.get $sp) (i32.const 4)))
          (local.set $pc (i32.add (local.get $pc) (i32.const 8)))
          (br $dispatch))
        unreachable)
      (func (export "f") (param $n i32) (result i32)
        (local $at i32)
        (loop $copy
          (i32.store (local.get $at) (i32.load offset=512 (local.get $at)))
          (local.set $at (i32.add (local.get $at) (i32.const 4)))
          (br_if $copy (i32.lt_u (local.get $at) (i32.const 512))))
        (i32.store offset=20 (i32.const 0) (local.get $n))
        (call $interpret))
      (data (i32.const 512) "PROGRAM"))"#;

const PUSH: i32 = 0;
const LOAD: i32 = 1;
const STORE: i32 = 2;
const DUP: i32 = 3;
const MUL: i32 = 4;
const ADD: i32 = 5;
const SUBI: i32 = 6;
const JNZ: i32 = 7;
const HALT: i32 = 8;
const LOOP_HEAD: i32 = 32;
// acc = 0; k = n; do { acc += k * k; k -= 1 } while k != 0; acc
const PROGRAM: [i32; 29] = [
    PUSH, 0, STORE, 0, PUSH, 0, STORE, 1, // n replaces the second push
    LOAD, 0, LOAD, 1, DUP, MUL, ADD, STORE, 0, LOAD, 1, SUBI, 1, DUP, STORE, 1, JNZ, LOOP_HEAD,
    LOAD, 0, HALT,
];

/// The model's answer for `n`: the program run one opcode at a time.
fn model(n: i32) -> i32 {
    let mut program = PROGRAM;
    program[5] = n;
    let mut machine = Model {
        program,
        pc: 0,
        stack: Vec::new(),
        locals: [0; 2],
    };
    while let Some(next) = machine.step() {
        machine.pc = next;
    }
    *machine.stack.last().unwrap()
}

/// The model's machine: the program, its program counter, the operand stack and two locals.
struct Model {
    program: [i32; 29],
    pc: usize,
    stack: Vec<i32>,
    locals: [i32; 2],
}

impl Model {
    /// Executes the opcode at `pc`; `None` once the program halts.
    fn step(&mut self) -> Option<usize> {
        let (pc, program) = (self.pc, self.program);
        let operand = || program[pc + 1];
        Some(match program[pc] {
            PUSH => {
                self.stack.push(operand());
                pc + 2
            }
            LOAD => {
                self.stack.push(self.locals[operand() as usize]);
                pc + 2
            }
            STORE => {
                self.locals[operand() as usize] = self.stack.pop().unwrap();
                pc + 2
            }
            DUP => {
                self.stack.push(*self.stack.last().unwrap());
                pc + 1
            }
            MUL | ADD => {
                let right = self.stack.pop().unwrap();
                let left = self.stack.pop().unwrap();
                self.stack.push(apply_binary(program[pc], left, right));
                pc + 1
            }
            SUBI => {
                let top = self.stack.pop().unwrap();
                self.stack.push(top.wrapping_sub(operand()));
                pc + 2
            }
            JNZ => match self.stack.pop().unwrap() {
                0 => pc + 2,
                _ => operand() as usize / 4,
            },
            _ => return None,
        })
    }
}

fn apply_binary(op: i32, left: i32, right: i32) -> i32 {
    if op == MUL {
        left.wrapping_mul(right)
    } else {
        left.wrapping_add(right)
    }
}

/// A bytecode interpreter in the shape C compilers give `switch (*pc++)`:
/// the opcode load feeds the table, handlers copy stack slots through
/// memory, and handlers leave through shared tails that step registers
/// before jumping back. Its result matches a direct model of the same
/// program in both execution modes.
#[test]
fn bytecode_interpreter_matches_model_in_both_modes() {
    let program: String = PROGRAM
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .map(|byte| format!("\\{byte:02x}"))
        .collect();
    for_each_mode(
        &INTERPRETER.replace("PROGRAM", &program),
        |mode, runtime, instance| {
            for n in [1, 2, 3, 10, 1000] {
                assert_eq!(
                    runtime
                        .invoke_wasm(instance, 1, &[quench_runtime::WasmValue::I32(n)])
                        .unwrap(),
                    Some(quench_runtime::WasmValue::I32(model(n))),
                    "{mode:?} n={n}"
                );
            }
        },
    );
}
