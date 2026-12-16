;; Append `true` n times to a growable byte array (doubling capacity), as a table/array push does.
(module
 (type $bytes (array (mut i8)))
 (func (export "run") (param $n i32) (result i32)
  (local $a (ref $bytes)) (local $b (ref $bytes)) (local $len i32) (local $i i32)
  (local.set $a (array.new_default $bytes (i32.const 4)))
  (block $done (loop $l (br_if $done (i32.ge_s (local.get $i) (local.get $n)))
    (if (i32.eq (local.get $len) (array.len (local.get $a)))
     (then
      (local.set $b (array.new_default $bytes (i32.shl (local.get $len) (i32.const 1))))
      (array.copy $bytes $bytes (local.get $b) (i32.const 0) (local.get $a) (i32.const 0) (local.get $len))
      (local.set $a (local.get $b))))
    (array.set $bytes (local.get $a) (local.get $len) (i32.const 1))
    (local.set $len (i32.add (local.get $len) (i32.const 1)))
    (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $l)))
  (local.get $len)))
