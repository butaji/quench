(module
  (func (export "run") (param $a i32) (param $b i32) (result i32)
    (local $remainder i32)
    (block $done
      (loop $reduce
        (br_if $done (i32.eqz (local.get $b)))
        (local.set $remainder (i32.rem_u (local.get $a) (local.get $b)))
        (local.set $a (local.get $b))
        (local.set $b (local.get $remainder))
        (br $reduce)))
    (local.get $a)))
