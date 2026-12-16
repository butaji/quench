(module
  ;; Match counted_step.js: one unit of work for each integer i in [2, size],
  ;; repeated rounds times. Params are dynamic i32 inputs; result is total work.
  (func (export "run") (param $size i32) (param $rounds i32) (result i32)
    (local $r i32)
    (local $i i32)
    (local $count i32)
    (local $total i32)
    (local.set $r (i32.const 0))
    (local.set $total (i32.const 0))
    (block $done_rounds
      (loop $round_loop
        (br_if $done_rounds (i32.ge_s (local.get $r) (local.get $rounds)))
        (local.set $count (i32.const 0))
        (local.set $i (i32.const 2))
        (block $done_steps
          (loop $step_loop
            (br_if $done_steps (i32.gt_s (local.get $i) (local.get $size)))
            (local.set $count (i32.add (local.get $count) (i32.const 1)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $step_loop)))
        (local.set $total (i32.add (local.get $total) (local.get $count)))
        (local.set $r (i32.add (local.get $r) (i32.const 1)))
        (br $round_loop)))
    (local.get $total)))
