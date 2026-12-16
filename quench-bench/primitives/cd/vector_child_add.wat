(module
  (memory 1)
  (func $base (result i32) (i32.const 5))
  (func $create (result i32) (i32.add (call $base) (i32.const 2)))
  ;; Reuse a Vector record and assign its storage pointer after construction.
  (func $init (param $v i32)
    (local $j i32)
    (if (i32.eqz (i32.load (local.get $v)))
      (then
        (i32.store (i32.const 32) (i32.const 10))
        (i32.store (local.get $v) (i32.const 32)))
      (else
        (block $loop_done
          (loop $loop
            (br_if $loop_done (i32.ge_u (local.get $j) (i32.const 1)))
            (local.set $j (i32.add (local.get $j) (i32.const 1)))
            (br $loop)))
        (return)))
    (i32.store (i32.add (i32.load (local.get $v))
      (i32.mul (i32.load (i32.add (local.get $v) (i32.const 8))) (i32.const 4))) (call $create))
    (i32.store (i32.add (local.get $v) (i32.const 8))
      (i32.add (i32.load (i32.add (local.get $v) (i32.const 8))) (i32.const 1))))
  (func $new (result i32)
    (i32.store (i32.const 4) (i32.const 0))
    (i32.store (i32.const 8) (i32.const 1))
    (i32.store (i32.const 12) (i32.const 1))
    (i32.const 4))
  (func (export "reduce") (param $n i32) (result i32)
    (local $total i32) (local $v i32)
    (block $done
      (loop $next
        (br_if $done (i32.eqz (local.get $n)))
        (local.set $v (call $new))
        (call $init (local.get $v))
        (local.set $total (i32.add (local.get $total)
          (i32.add (i32.load (i32.add (local.get $v) (i32.const 8)))
            (i32.load (i32.add (i32.load (local.get $v)) (i32.const 4))))))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br $next)))
    (local.get $total)))
