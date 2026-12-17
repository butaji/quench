(module
  (global $optional_source_absent i32 (i32.const 1))
  (func (export "reduce") (param $arg i32) (result i32)
    (local $ones i32)
    (local $tens i32)
    (if (global.get $optional_source_absent)
      (then
        (local.set $tens (i32.const 50))
        (if (i32.eqz (local.get $arg))
          (then (local.set $ones (i32.const 52)))
          (else (local.set $ones (i32.const 54)))))
      (else
        (local.set $tens (i32.const 50))
        (local.set $ones (i32.const 52))))
    (i32.add
      (i32.mul (i32.sub (local.get $tens) (i32.const 48)) (i32.const 10))
      (i32.sub (local.get $ones) (i32.const 48))))
)
