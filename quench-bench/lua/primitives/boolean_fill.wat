(module
 (memory 1)
 (func (export "run") (param $n i32) (result i32)
  (local $base i32) (local $size i32) (local $i i32) (local $count i32)
  (local.set $base (i32.const 0)) (local.set $count (i32.const 0))
  (block $done (loop $chunks
   (br_if $done (i32.ge_s (local.get $base) (local.get $n)))
   (local.set $i (i32.const 0))
   (block $filled (loop $fill
    (br_if $filled (i32.ge_s (local.get $i) (i32.const 1024)))
    (i32.store8 (local.get $i) (i32.const 1))
    (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $fill)))
   (local.set $size (i32.sub (local.get $n) (local.get $base)))
   (if (i32.gt_s (local.get $size) (i32.const 1024)) (then (local.set $size (i32.const 1024))))
   (if (i32.and (i32.and (i32.load8_u (i32.const 0)) (i32.load8_u (i32.sub (local.get $size) (i32.const 1)))) (i32.load8_u (i32.const 1023)))
    (then (local.set $count (i32.add (local.get $count) (local.get $size)))))
   (local.set $base (i32.add (local.get $base) (i32.const 1024))) (br $chunks)))
  (local.get $count)))
