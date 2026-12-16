(module
  (memory 1)
  (func $new (result i32)
    (i32.store (i32.const 4) (i32.const 1))
    (i32.const 4))
  (func (export "reduce") (param $n i32) (result i32)
    (local $total i32) (local $v i32)
    (block $done
      (loop $next
        (br_if $done (i32.eqz (local.get $n)))
        (local.set $v (call $new))
        (i32.store (i32.add (local.get $v) (i32.const 0))
          (i32.add (i32.load (i32.add (local.get $v) (i32.const 0))) (i32.const 1)))
        (local.set $total (i32.add (local.get $total)
          (i32.load (i32.add (local.get $v) (i32.const 0)))))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br $next)))
    (local.get $total)))
