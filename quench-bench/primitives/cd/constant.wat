(module
  (global $limit i32 (i32.const 1000003))
  (func $test (param $value i32) (result i32)
    (i32.lt_s
      (local.get $value)
      (global.get $limit)))
  (func (export "reduce") (param $n i32) (param $offset i32) (result i32)
    (local $i i32) (local $total i32)
    (block $done
      (loop $next
        (br_if $done (i32.ge_s (local.get $i) (local.get $n)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (if (call $test (i32.add (local.get $i) (local.get $offset)))
          (then
            (local.set $total (i32.xor (local.get $total) (local.get $i)))))
        (br $next)))
    (local.get $total)))
