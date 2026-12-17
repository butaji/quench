(module
  (memory 1)
  (func $alloc (param $n i32) (result i32)
    (i32.store (i32.const 64) (local.get $n))
    (i32.const 64))
  (func (export "reduce") (param $arg i32) (result i32)
    (local $n i32)
    (local $base i32)
    (local $i i32)
    (local.set $n (select (i32.const 5) (i32.const 3) (local.get $arg)))
    (i32.store (i32.const 0) (local.get $n))
    (local.set $base (i32.const 0))
    (i32.store (i32.const 32) (local.get $base))
    (local.set $i (i32.const 1))
    (block $a_done
      (loop $fill_a
        (br_if $a_done (i32.gt_u (local.get $i) (i32.const 5)))
        (if (i32.le_u (local.get $i) (local.get $n))
          (then (i32.store (i32.add (local.get $base) (i32.mul (local.get $i) (i32.const 4))) (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $fill_a)))
    (i32.store (i32.const 36) (i32.add (local.get $n) (i32.const 1)))
    (if (i32.eq (i32.load (i32.const 32)) (i32.const -1))
      (then (local.set $base (call $alloc (i32.const 10))) (i32.store (i32.const 32) (local.get $base)))
      (else
        (if (i32.gt_u (i32.load (i32.const 36)) (i32.load (i32.load (i32.const 32))))
          (then
            (local.set $base (call $alloc (i32.mul (i32.load (i32.load (i32.const 32))) (i32.const 2))))
            (local.set $i (i32.const 1))
            (block $b_done
              (loop $copy_b
                (br_if $b_done (i32.gt_u (local.get $i) (i32.const 5)))
                (if (i32.le_u (local.get $i) (i32.load (i32.load (i32.const 32))))
                  (then (i32.store (i32.add (local.get $base) (i32.mul (local.get $i) (i32.const 4)))
                    (i32.load (i32.add (i32.load (i32.const 32)) (i32.mul (local.get $i) (i32.const 4)))))))
                (local.set $i (i32.add (local.get $i) (i32.const 1)))
                (br $copy_b)))
            (i32.store (i32.const 32) (local.get $base))))))
    ;; Append 17 at the current last index using the published storage pointer.
    (i32.store (i32.add (i32.load (i32.const 32)) (i32.mul (i32.load (i32.const 36)) (i32.const 4))) (i32.const 17))
    (i32.store (i32.const 36) (i32.add (i32.load (i32.const 36)) (i32.const 1)))
    (i32.load (i32.const 36)))
)
