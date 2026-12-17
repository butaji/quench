(module
  (func $identity (param $value i32) (result i32)
    (local.get $value))
  (func (export "reduce") (param $arg i32) (result i32)
    (local $capacity i32) (local $counter i32) (local $limit i32) (local $i i32)
    (local.set $limit (select (i32.const 21) (i32.const 11) (local.get $arg)))
    (local.set $capacity (i32.const 10))
    (local.set $counter (i32.const 1))
    (local.set $i (i32.const 0))
    (block $done
      (loop $next
        (br_if $done (i32.ge_u (local.get $i) (i32.const 21)))
        (if (i32.lt_u (local.get $i) (local.get $limit))
          (then
            (if (i32.gt_u (local.get $counter) (local.get $capacity))
              (then (local.set $capacity (call $identity (i32.mul (local.get $capacity) (i32.const 2))))))
            (local.set $counter (i32.add (local.get $counter) (i32.const 1)))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $next)))
    (local.get $capacity)))
