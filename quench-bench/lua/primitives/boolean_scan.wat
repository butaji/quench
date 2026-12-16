(module (memory 1)
 (func (export "run") (param $n i32) (result i32)
  (local $i i32) (local $base i32) (local $size i32) (local $j i32) (local $count i32)
  (local.set $i (i32.const 1))
  (block $initdone (loop $init
   (br_if $initdone (i32.gt_s (local.get $i) (i32.const 1024)))
   (i32.store8 (i32.sub (local.get $i) (i32.const 1)) (i32.ne (i32.rem_s (local.get $i) (i32.const 3)) (i32.const 0)))
   (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $init)))
  (local.set $base (i32.const 0)) (local.set $count (i32.const 0))
  (block $done (loop $chunks
   (br_if $done (i32.ge_s (local.get $base) (local.get $n)))
   (local.set $size (i32.sub (local.get $n) (local.get $base)))
   (if (i32.gt_s (local.get $size) (i32.const 1024)) (then (local.set $size (i32.const 1024))))
   (local.set $j (i32.const 0))
   (block $scan_done (loop $scan
    (br_if $scan_done (i32.ge_s (local.get $j) (local.get $size)))
    (if (i32.load8_u (local.get $j)) (then (local.set $count (i32.add (local.get $count) (i32.const 1)))))
    (local.set $j (i32.add (local.get $j) (i32.const 1))) (br $scan)))
   (local.set $base (i32.add (local.get $base) (i32.const 1024))) (br $chunks))) (local.get $count)))
