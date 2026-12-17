(module
  (memory 1)
  (func (export "reduce") (param $arg i32) (result i32)
    (local $capacity i32) (local $limit i32) (local $i i32)
    (local.set $limit (select (i32.const 21) (i32.const 11) (local.get $arg)))
    (local.set $capacity (i32.const 10))
    (local.set $i (i32.const 1))
    (block $done
      (loop $next
        (br_if $done (i32.gt_u (local.get $i) (i32.const 21)))
        (if (i32.le_u (local.get $i) (local.get $limit))
          (then
            (if (i32.gt_u (local.get $i) (local.get $capacity))
              (then (local.set $capacity (i32.mul (local.get $capacity) (i32.const 2)))))
            (i32.store (i32.mul (local.get $i) (i32.const 4)) (local.get $i))
          ))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $next)))
    (i32.load (i32.mul (local.get $limit) (i32.const 4)))))
