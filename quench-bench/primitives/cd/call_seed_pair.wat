(module
  (memory 1)
  (func $add (param $owner i32) (param $elem i32)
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
    ;; Storage at 64 has ten slots; records at 128 and 132 hold x values.
    (i32.store (i32.const 64) (i32.const 10))
    (i32.store (i32.const 128) (i32.add (local.get $n) (i32.const 17)))
    (i32.store (i32.const 132) (i32.add (local.get $n) (i32.const 19)))
    ;; Owner fields: storage pointer at 0, next one-based slot at 4.
    (i32.store (i32.const 0) (i32.const 64))
    (i32.store (i32.const 4) (i32.add (local.get $n) (i32.const 1)))
    (call $add (i32.const 0) (i32.const 128))
    (call $add (i32.const 0) (i32.const 132))
    ;; Read first append at initial index n+1.
    (i32.load (i32.load (i32.add (i32.load (i32.const 0))
      (i32.add (i32.const 4) (i32.shl (i32.add (local.get $n) (i32.const 1)) (i32.const 2))))))
  )
)
