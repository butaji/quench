(module
  (memory 1)
  ;; The unused lookup closes over two root slots.
  (func $lookup (param $name i32) (result i32)
    (drop (i32.load (i32.const 0)))
    (drop (i32.load (i32.const 4)))
    (i32.const 0))
  (func (export "reduce") (param $arg i32) (result i32)
    (if (result i32) (i32.eqz (local.get $arg))
      (then (i32.const 24))
      (else (i32.const 26))))
)
