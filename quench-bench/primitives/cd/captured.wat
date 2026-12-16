(module
  (type $predicate (func (param i32 i32) (result i32)))
  (table 1 funcref)
  (memory 1)
  (func $captured_test (type $predicate) (param $environment i32) (param $value i32) (result i32)
    (i32.lt_s
      (local.get $value)
      (i32.load (local.get $environment))))
  (elem (i32.const 0) $captured_test)
  (func $each (param $callback i32) (param $environment i32) (param $value i32) (result i32)
    (call_indirect (type $predicate)
      (local.get $environment)
      (local.get $value)
      (local.get $callback)))
  (func $test (param $receiver i32) (param $i i32) (result i32)
    (call $each (i32.const 0) (local.get $receiver) (local.get $i)))
  (func (export "reduce") (param $n i32) (param $limit i32) (result i32)
    (local $i i32) (local $total i32)
    (i32.store (i32.const 0) (local.get $limit))
    (block $done
      (loop $next
        (br_if $done (i32.ge_s (local.get $i) (local.get $n)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (if (call $test (i32.const 0) (local.get $i))
          (then
            (local.set $total (i32.xor (local.get $total) (local.get $i)))))
        (br $next)))
    (local.get $total)))
