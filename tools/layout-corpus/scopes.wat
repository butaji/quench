(module
  ;; Records are (parent offset, setting). A negative setting means inherit.
  (memory (export "memory") 1)
  (func $resolve (param $p i32) (result i32) (local $value i32)
    (block $missing
      (loop $search
        (br_if $missing (i32.eqz (local.get $p)))
        (local.set $value (i32.load offset=4 (local.get $p)))
        (if (i32.ge_s (local.get $value) (i32.const 0)) (then (return (local.get $value))))
        (local.set $p (i32.load (local.get $p)))
        (br $search)))
    (i32.const 17))
  (func (export "scan") (param $count i32) (result i32) (local $total i32)
    (block $done
      (loop $each
        (br_if $done (i32.eqz (local.get $count)))
        (local.set $total (i32.add (local.get $total)
          (call $resolve (i32.mul (local.get $count) (i32.const 8)))))
        (local.set $count (i32.sub (local.get $count) (i32.const 1)))
        (br $each)))
    (local.get $total)))
