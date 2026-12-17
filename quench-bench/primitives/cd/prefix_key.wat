(module
  (memory 1)
  ;; Packed pairs of ASCII bytes, little endian.
  (func $load (param $key i32) (param $value i32) (result i32)
    (if (i32.eq (i32.load16_u (local.get $key)) (i32.const 0x2f2e))
      (then (local.set $key (i32.add (local.get $key) (i32.const 2)))))
    (i32.store (i32.const 8) (local.get $value))
    (select (i32.load (i32.const 8)) (i32.const 0)
      (i32.eq (i32.load16_u (local.get $key)) (i32.const 0x6463))))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 0) (i32.const 0x64632f2e))
    (call $load (i32.const 0) (select (i32.const 26) (i32.const 24) (local.get $arg)))))
