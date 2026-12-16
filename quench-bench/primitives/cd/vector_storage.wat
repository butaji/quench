(module
  (memory 1)
  ;; Reuse a temporary Vector record pointing at its storage record.
  (func $new (param $size i32) (result i32)
    (i32.store (i32.const 32) (local.get $size))
    (i32.store (i32.const 4) (i32.const 32))
    (i32.store (i32.const 8) (i32.const 1))
    (i32.store (i32.const 12) (i32.const 1))
    (i32.const 4))
  (func (export "reduce") (param $n i32) (result i32)
    (local $total i32) (local $a i32)
    (block $done
      (loop $next
        (br_if $done (i32.eqz (local.get $n)))
        (local.set $a (call $new (i32.const 1)))
        (local.set $total (i32.add (local.get $total)
          (i32.load (i32.load (local.get $a)))))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br $next)))
    (local.get $total)))
