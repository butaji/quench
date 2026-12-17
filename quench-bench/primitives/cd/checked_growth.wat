(module
  (func (export "reduce") (param $has_arg i32) (result i32)
    (local $storage i32)
    (local $i i32)
    (if (result i32) (i32.eqz (local.get $has_arg))
      (then (i32.const 10))
      (else (i32.const 6)))
    (local.set $storage)
    (local.set $i (i32.const 0))
    (block $done
      (loop $again
        (br_if $done (i32.ge_u (local.get $i) (i32.const 13)))
        (if (i32.lt_u (local.get $storage) (i32.const 1000))
          (then (local.set $storage (i32.mul (local.get $storage) (i32.const 2)))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $again)))
    (local.get $storage)))
