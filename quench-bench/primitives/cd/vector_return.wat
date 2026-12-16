(module
  (memory 1)
  (func $new (result i32)
    ;; Straight-line control for the returned record. vector_return_loop
    ;; retains the back edge and tests the interrupt-polling requirement.
    (local $sum i32)
    (local.set $sum (i32.add (local.get $sum) (i32.const 1)))
    (local.set $sum (i32.add (local.get $sum) (i32.const 2)))
    (local.set $sum (i32.add (local.get $sum) (i32.const 3)))
    (i32.store (i32.const 8) (i32.const 1))
    (i32.store (i32.const 12) (local.get $sum))
    (i32.const 4))
  (func (export "reduce") (param $n i32) (result i32)
    (local $v i32)
    (local.set $v (call $new))
    (i32.add (i32.load (i32.add (local.get $v) (i32.const 4))) (local.get $n))))
