(module
  (memory 1)
  (func $minimum (param $current i32) (result i32)
    (local $visits i32)
    ;; At most two nodes. Once the terminal node is reached it stays current.
    (local.set $visits (i32.const 0))
    (block $done
      (loop $walk
        (br_if $done (i32.ge_u (local.get $visits) (i32.const 2)))
        (if (i32.load (local.get $current))
          (then (local.set $current (i32.load (local.get $current)))))
        (local.set $visits (i32.add (local.get $visits) (i32.const 1)))
        (br $walk)))
    (i32.load offset=4 (local.get $current)))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 8) (i32.const 0))
    (i32.store (i32.const 12) (i32.const 24))
    (i32.store (i32.const 16) (i32.const 0))
    (i32.store (i32.const 20) (i32.const 26))
    (if (local.get $arg)
      (then (i32.store (i32.const 8) (i32.const 16))))
    (call $minimum (i32.const 8))))
