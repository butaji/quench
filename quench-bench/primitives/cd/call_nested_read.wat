(module
  (memory 1)
  ;; Owner at 0 holds a pointer and counter. Storage at 8 holds n.
  (func $add (param $owner i32) (param $elem i32) (result i32)
    (i32.load (i32.load (local.get $owner))))
  (func (export "reduce") (param $arg i32) (result i32)
    (local $n i32)
    (local.set $n (select (i32.const 5) (i32.const 3) (local.get $arg)))
    (i32.store (i32.const 8) (local.get $n))
    (i32.store (i32.const 0) (i32.const 8))
    (i32.store (i32.const 4) (i32.add (local.get $n) (i32.const 1)))
    (call $add (i32.const 0) (i32.const 17)))
)
