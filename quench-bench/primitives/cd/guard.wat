(module
  (func (export "reduce") (param $n i32) (param $limit i32) (result i32)
    (local $i i32) (local $total i32)
    (block $done
      (loop $next
        (br_if $done (i32.ge_s (local.get $i) (local.get $n)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (if (i32.lt_s (local.get $i) (local.get $limit))
          (then
            (local.set $total (i32.xor (local.get $total) (local.get $i)))))
        (br $next)))
    (local.get $total)))
