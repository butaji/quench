(module
  (func (export "run") (param $sample i32) (param $length i32) (result i32)
    (local $i i32) (local $energy i32)
    (block $done
      (loop $ramp
        (br_if $done (i32.ge_s (local.get $i) (local.get $length)))
        (local.set $energy (i32.add (local.get $energy)
          (i32.mul (local.get $sample) (local.get $sample))))
        (local.set $sample (i32.add (local.get $sample) (i32.const 3)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $ramp)))
    (local.get $energy)))
