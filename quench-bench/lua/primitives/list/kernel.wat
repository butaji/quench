(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 8))
  (type $cmp (func (param i32 i32) (result i32)))
  ;; Nodes are eight bytes: value at +0 and next pointer at +4; null is zero.
  (func $node (param $v i32) (param $next i32) (result i32)
    (local $p i32)
    global.get $heap local.tee $p
    i32.const 8 i32.add global.set $heap
    local.get $p local.get $v i32.store
    local.get $p i32.const 4 i32.add local.get $next i32.store
    local.get $p)
  (func $make (param $n i32) (result i32)
    local.get $n i32.eqz
    if (result i32) i32.const 0
    else local.get $n local.get $n i32.const 1 i32.sub call $make call $node end)
  (func $length (param $p i32) (result i32)
    local.get $p i32.load offset=4 local.tee $p i32.eqz
    if (result i32) i32.const 1
    else i32.const 1 local.get $p call $length i32.add end)
  ;; Return true exactly when x is shorter than y.
  (func $shorter (param $x i32) (param $y i32) (result i32)
    (block $false (loop $again
      local.get $y i32.eqz br_if $false
      local.get $x i32.eqz if i32.const 1 return end
      local.get $x i32.load offset=4 local.set $x
      local.get $y i32.load offset=4 local.set $y
      br $again)) i32.const 0)
  (func $tail (param $x i32) (param $y i32) (param $z i32) (result i32)
    (local $x1 i32) (local $y1 i32) (local $z1 i32)
    local.get $y local.get $x call $shorter i32.eqz
    if (result i32) local.get $z
    else
      local.get $x i32.load offset=4 local.get $y local.get $z call $tail local.set $x1
      local.get $y i32.load offset=4 local.get $z local.get $x call $tail local.set $y1
      local.get $z i32.load offset=4 local.get $x local.get $y call $tail local.set $z1
      local.get $x1 local.get $y1 local.get $z1 call $tail
    end)

  ;; Store a pair of pointers per comparison after the three input lists.
  (func $record (param $x i32) (param $y i32) (param $z i32) (result i32)
    local.get $y local.get $x call $node drop
    local.get $y i32.load local.get $x i32.load i32.lt_u
    if (result i32)
      local.get $x i32.load offset=4 local.get $y local.get $z call $record
      local.get $y i32.load offset=4 local.get $z local.get $x call $record
      local.get $z i32.load offset=4 local.get $x local.get $y call $record
      call $record
    else local.get $z end)
  (func (export "paired_walk") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const 0 call $paired_walk)
  (func (export "paired_walk_extended") (param $rounds i32) (result i32)
    local.get $rounds i32.const 16 i32.const 0 call $paired_walk)
  (func (export "paired_walk_single") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const 1 call $paired_walk)
  (func (export "paired_walk_terminal") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const -1 call $paired_walk)
  (func (export "paired_walk_by_exit") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const 2 call $paired_walk)
  (func (export "paired_walk_by_depth") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const 3 call $paired_walk)
  (func (export "paired_walk_by_both") (param $rounds i32) (result i32)
    local.get $rounds i32.const 0 i32.const 4 call $paired_walk)

  ;; Address of a bucket's byte count, later its write cursor.
  (func $bucket (param $p i32) (param $mode i32) (result i32)
    (local $x i32) (local $y i32) (local $exit i32) (local $depth i32)
    local.get $p i32.load i32.load local.set $x
    local.get $p i32.load offset=4 i32.load local.set $y
    local.get $x local.get $y i32.ge_u
    local.get $x local.get $y i32.gt_u i32.add local.set $exit
    local.get $x local.get $y local.get $x local.get $y i32.lt_u select local.set $depth
    local.get $mode i32.const 2 i32.eq
    if (result i32) local.get $exit
    else
      local.get $mode i32.const 3 i32.eq
      if (result i32) local.get $depth
      else local.get $depth i32.const 3 i32.mul local.get $exit i32.add end
    end
    i32.const 4 i32.mul global.get $heap i32.add)

  ;; Stable counting sort. The unextended lists have depth <= 15, so 48
  ;; counters and a second copy of the 2809 pairs fit after the original.
  (func $group (param $start i32) (param $mode i32)
    (local $p i32) (local $b i32) (local $tmp i32) (local $cursor i32) (local $size i32)
    global.get $heap i32.const 192 i32.add local.set $tmp
    global.get $heap i32.const 0 i32.const 192 memory.fill
    local.get $start local.set $p
    (loop $count
      local.get $p local.get $mode call $bucket local.tee $b
      local.get $b i32.load i32.const 8 i32.add i32.store
      local.get $p i32.const 8 i32.add local.tee $p global.get $heap i32.lt_u br_if $count)
    global.get $heap local.set $b
    local.get $tmp local.set $cursor
    (loop $prefix
      local.get $b i32.load local.set $size
      local.get $b local.get $cursor i32.store
      local.get $cursor local.get $size i32.add local.set $cursor
      local.get $b i32.const 4 i32.add local.tee $b local.get $tmp i32.lt_u br_if $prefix)
    local.get $start local.set $p
    (loop $scatter
      local.get $p local.get $mode call $bucket local.tee $b i32.load local.tee $cursor
      local.get $p i64.load i64.store
      local.get $b local.get $cursor i32.const 8 i32.add i32.store
      local.get $p i32.const 8 i32.add local.tee $p global.get $heap i32.lt_u br_if $scatter)
    local.get $start local.get $tmp global.get $heap local.get $start i32.sub memory.copy)
  ;; Trim to the last step or advance once more to start at the exit.
  (func $trim (param $p i32) (param $terminal i32) (local $x i32) (local $y i32)
    (loop $pair
      local.get $p i32.load local.set $x
      local.get $p i32.load offset=4 local.set $y
      (block $done (loop $walk
        local.get $x i32.load offset=4 i32.eqz br_if $done
        local.get $y i32.load offset=4 i32.eqz br_if $done
        local.get $x i32.load offset=4 local.set $x
        local.get $y i32.load offset=4 local.set $y
        br $walk))
      local.get $terminal if
        local.get $x i32.load offset=4 local.set $x
        local.get $y i32.load offset=4 local.set $y
      end
      local.get $p local.get $x i32.store
      local.get $p local.get $y i32.store offset=4
      local.get $p i32.const 8 i32.add local.tee $p global.get $heap i32.lt_u br_if $pair))
  (func $paired_walk (param $rounds i32) (param $extra i32) (param $mode i32) (result i32)
    (local $start i32) (local $p i32) (local $sum i32)
    i32.const 8 global.set $heap
    i32.const 15 local.get $extra i32.add call $make
    i32.const 10 local.get $extra i32.add call $make
    i32.const 6 local.get $extra i32.add call $make
    global.get $heap local.set $start
    call $record drop
    local.get $mode i32.const 1 i32.gt_s
    if local.get $start local.get $mode call $group
    else local.get $mode if
      local.get $start local.get $mode i32.const 0 i32.lt_s call $trim
    end end
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $start local.set $p
      (loop $pair
        local.get $p i32.load local.get $p i32.load offset=4 call $shorter
        if
          local.get $p local.get $start i32.sub i32.const 3 i32.shr_u i32.const 1 i32.add
          local.get $sum i32.add local.set $sum
        end
        local.get $p i32.const 8 i32.add local.tee $p global.get $heap i32.lt_u br_if $pair)
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)

  (table 1 funcref)
  (elem (i32.const 0) $shorter)
  (func (export "own_walk") (param $rounds i32) (result i32)
    (local $sum i32) (local $c i32) (local $p i32)
    i32.const 8 global.set $heap
    i32.const 6 call $make local.set $c
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $c local.set $p
      (block $done (loop $again
        local.get $p i32.eqz br_if $done
        local.get $sum i32.const 1 i32.add local.set $sum
        local.get $p i32.load offset=4 local.set $p br $again))
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "new_and_link") (param $rounds i32) (result i32)
    (local $sum i32) (local $p i32)
    i32.const 8 global.set $heap
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      i32.const 8 global.set $heap
      i32.const 6 call $make local.set $p
      local.get $p i32.load i32.const 6 i32.eq
      local.get $p i32.load offset=4 i32.load i32.const 5 i32.eq i32.and
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "length") (param $rounds i32) (result i32)
    (local $sum i32) (local $b i32)
    i32.const 8 global.set $heap
    i32.const 10 call $make local.set $b
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $b call $length
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "direct_compare") (param $rounds i32) (result i32)
    (local $sum i32) (local $b i32) (local $c i32)
    i32.const 8 global.set $heap
    i32.const 10 call $make local.set $b
    i32.const 6 call $make local.set $c
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $c local.get $b call $shorter
      local.get $b local.get $c call $shorter i32.eqz i32.and
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "method_compare") (param $rounds i32) (result i32)
    (local $sum i32) (local $b i32) (local $c i32)
    i32.const 8 global.set $heap
    i32.const 10 call $make local.set $b
    i32.const 6 call $make local.set $c
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $c local.get $b i32.const 0 call_indirect (type $cmp)
      local.get $b local.get $c i32.const 0 call_indirect (type $cmp) i32.eqz i32.and
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "tail_base") (param $rounds i32) (result i32)
    (local $sum i32) (local $a i32) (local $b i32) (local $c i32)
    i32.const 8 global.set $heap
    i32.const 15 call $make local.set $a
    i32.const 10 call $make local.set $b
    i32.const 6 call $make local.set $c
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $c local.get $b local.get $a call $tail local.get $a i32.eq
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
  (func (export "tail_recursive") (param $rounds i32) (result i32)
    (local $sum i32) (local $a i32) (local $b i32) (local $c i32)
    i32.const 8 global.set $heap
    i32.const 15 call $make local.set $a
    i32.const 10 call $make local.set $b
    i32.const 6 call $make local.set $c
    (block $exit (loop $round
      local.get $rounds i32.eqz br_if $exit
      local.get $a local.get $b local.get $c call $tail local.get $b i32.eq
      local.get $sum i32.add local.set $sum
      local.get $rounds i32.const 1 i32.sub local.set $rounds br $round))
    local.get $sum)
)
