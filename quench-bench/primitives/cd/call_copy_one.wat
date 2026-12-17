(module
  (memory 1)
  (func $alloc (param $target i32) (param $capacity i32) (result i32)
    (i32.store (local.get $target) (local.get $capacity))
    (local.get $target))
  (func $add (param $owner i32) (param $elem i32)
    (local $ptr i32)
    (local $n i32)
    (local $i i32)
    (local $offset i32)
    (local.set $ptr (i32.load (local.get $owner)))
    (local.set $n (i32.load (local.get $ptr)))
    (if (i32.eqz (local.get $ptr))
      (then
        (local.set $ptr (call $alloc (i32.const 64) (i32.const 10)))
        (i32.store (local.get $owner) (local.get $ptr)))
      (else
        (if (i32.gt_u (i32.load offset=4 (local.get $owner)) (local.get $n))
          (then
            (local.set $ptr (call $alloc (i32.const 64) (i32.mul (local.get $n) (i32.const 2))))
            (local.set $i (i32.const 1))
            ;; Storage has ten usable one-based slots. Only copy through n.
            (block $copy_done
              (loop $copy
                (br_if $copy_done (i32.gt_u (local.get $i) (i32.const 10)))
                (if (i32.le_u (local.get $i) (local.get $n))
                  (then
                    (local.set $offset (i32.shl (local.get $i) (i32.const 2)))
                    (i32.store offset=4 (i32.add (local.get $ptr) (local.get $offset))
                      (i32.load offset=4 (i32.add (i32.load (local.get $owner)) (local.get $offset))))))
                (local.set $i (i32.add (local.get $i) (i32.const 1)))
                (br $copy)))
            (i32.store (local.get $owner) (local.get $ptr))))))
    (i32.store
      (i32.add (i32.load (local.get $owner))
        (i32.add (i32.const 4) (i32.shl (i32.load offset=4 (local.get $owner)) (i32.const 2))))
      (local.get $elem))
    (i32.store offset=4 (local.get $owner)
      (i32.add (i32.load offset=4 (local.get $owner)) (i32.const 1)))
  )
  (func (export "reduce") (param $arg i32) (result i32)
    (local $n i32)
    (local.set $n (select (i32.const 5) (i32.const 3) (local.get $arg)))
    (i32.store (i32.const 128) (i32.add (local.get $n) (i32.const 17)))
    (i32.store (i32.const 0) (call $alloc (i32.const 8) (local.get $n)))
    (i32.store (i32.const 4) (i32.add (local.get $n) (i32.const 1)))
    (call $add (i32.const 0) (i32.const 128))
    (i32.load (i32.load (i32.add (i32.load (i32.const 0))
      (i32.add (i32.const 4) (i32.shl (i32.sub (i32.load offset=4 (i32.const 0)) (i32.const 1)) (i32.const 2))))))))
