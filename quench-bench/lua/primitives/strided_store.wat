(module (memory 1)
 (func (export "run") (param $n i32) (result i32)
  (local $i i32) (local $base i32) (local $size i32) (local $step i32) (local $k i32) (local $count i32)
  (local.set $i (i32.const 0))
  (block $initdone (loop $init
   (br_if $initdone (i32.ge_s (local.get $i) (i32.const 1024)))
   (i32.store8 (local.get $i) (i32.const 1)) (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $init)))
  (local.set $base (i32.const 0))
  (block $done (loop $chunks
   (br_if $done (i32.ge_s (local.get $base) (local.get $n)))
   (local.set $size (i32.sub (local.get $n) (local.get $base)))
   (if (i32.gt_s (local.get $size) (i32.const 1024)) (then (local.set $size (i32.const 1024))))
   (local.set $step (i32.const 2))
   (block $steps_done (loop $steps
    (br_if $steps_done (i32.gt_s (local.get $step) (i32.const 5)))
    (local.set $k (i32.add (local.get $step) (local.get $step)))
    (block $store_done (loop $store
     (br_if $store_done (i32.gt_s (local.get $k) (local.get $size)))
     (i32.store8 (i32.sub (local.get $k) (i32.const 1)) (i32.const 0))
     (local.set $k (i32.add (local.get $k) (local.get $step))) (br $store)))
    (local.set $step (i32.add (local.get $step) (i32.const 1))) (br $steps)))
   (local.set $base (i32.add (local.get $base) (i32.const 1024))) (br $chunks)))
  (local.set $i (i32.const 0)) (local.set $count (i32.const 0))
  (block $count_done (loop $count_loop
   (br_if $count_done (i32.ge_s (local.get $i) (i32.const 1024)))
   (if (i32.load8_u (local.get $i)) (then (local.set $count (i32.add (local.get $count) (i32.const 1)))))
   (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $count_loop))) (local.get $count)))
