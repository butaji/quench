(module
  (func $get (param $n i32) (result i32) (local.get $n))
  (func (export "reduce") (param $has_arg i32) (result i32)
    (local $n i32) (local $i i32) (local $result i32)
    (local.set $n (select (i32.const 11) (i32.const 10) (local.get $has_arg)))
    (local.set $i (i32.const 0))
    (block $done
      (loop $again
        (br_if $done (i32.ge_u (local.get $i) (i32.const 4)))
        (local.set $result (call $get (local.get $n)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $again)))
    (local.get $result)))
