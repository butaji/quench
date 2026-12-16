(module
  (memory 1)
  ;; Reuse one temporary record. Its fields are storage, first and last.
  (func $new (result i32)
    (i32.store (i32.const 4) (i32.const 0))
    (i32.store (i32.const 8) (i32.const 1))
    (i32.store (i32.const 12) (i32.const 1))
    (i32.const 4))
  (func (export "reduce") (param $n i32) (result i32)
    (local $total i32) (local $first i32)
    (i32.store (i32.const 0) (i32.const 79))
    (block $done
      (loop $next
        (br_if $done (i32.eqz (local.get $n)))
        (local.set $first (i32.load offset=4 (call $new)))
        (local.set $total (i32.add (local.get $total)
          (select (local.get $first) (i32.load (i32.const 0)) (local.get $first))))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br $next)))
    (local.get $total)))
