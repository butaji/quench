(module
  (memory 1)
  ;; The child storage has a fixed private slot.
  (func $new (result i32)
    (i32.store (i32.const 4) (i32.const 0))
    (i32.const 4))
  (func $initialize (param $v i32)
    (if (i32.eqz (i32.load (local.get $v)))
      (then
        (i32.store (i32.const 32) (i32.const 7))
        (i32.store (local.get $v) (i32.const 32)))))
  (func (export "reduce") (param $n i32) (result i32)
    (local $v i32)
    (local.set $v (call $new))
    (block $done
      (loop $again
        (br_if $done (i32.eqz (local.get $n)))
        (call $initialize (local.get $v))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br $again)))
    (i32.load (i32.load (local.get $v)))))
