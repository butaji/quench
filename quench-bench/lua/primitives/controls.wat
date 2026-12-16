(module
  ;; Linear-memory and explicit-environment controls for the paired guest loops.
  (memory 2)
  (func $identity (param i32) (result i32) local.get 0)
  (func $inc (param $ptr i32) (result i32)
    local.get $ptr local.get $ptr i32.load i32.const 1 i32.add i32.store
    local.get $ptr i32.load)
  (func (export "int_sum") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $s local.get $i i32.add i32.const 65535 i32.and local.set $s
      br 0))
    local.get $s)
  (func (export "call") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $s local.get $i call $identity i32.add i32.const 65535 i32.and local.set $s
      br 0))
    local.get $s)
  (func (export "int64_sum") (param $n i32) (result i64)
    (local $i i32) (local $s i64)
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $s local.get $i i64.extend_i32_u i64.const 65536 i64.mul i64.add local.set $s
      br 0))
    local.get $s)
  (func (export "float_mul") (param $n i32) (result f64)
    (local $i i32) (local $s f64)
    f64.const 1.5 local.set $s
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $s f64.const 1.0000001 f64.mul local.set $s
      br 0))
    local.get $s)
  (func (export "field_rw") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    i32.const 0 i32.const 0 i32.store
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      i32.const 0 i32.const 0 i32.load i32.const 1 i32.add i32.const 65535 i32.and i32.store
      br 0))
    i32.const 0 i32.load)
  (func (export "upvalue") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    i32.const 0 i32.const 0 i32.store
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      i32.const 0 call $inc i32.const 65535 i32.and local.set $s
      br 0))
    local.get $s)
  (func (export "poly_site") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    i32.const 0 i32.const 0 i32.const 40 memory.fill
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $i i32.const 10 i32.rem_u i32.const 4 i32.mul call $inc local.set $s
      br 0))
    local.get $s)
  (func (export "array_rw") (param $n i32) (result i32)
    (local $i i32) (local $s i32)
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $i i32.const 4 i32.mul local.get $i i32.store
      br 0))
    i32.const 0 local.set $i
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $s local.get $i i32.const 4 i32.mul i32.load i32.add i32.const 65535 i32.and local.set $s
      br 0))
    local.get $s)
  (func (export "list_walk") (param $n i32) (result i32)
    (local $i i32) (local $s i32) (local $p i32) (local $head i32)
    (loop
      local.get $i i32.const 1 i32.add local.tee $i i32.const 8 i32.mul local.set $p
      local.get $p local.get $i i32.store
      local.get $p local.get $head i32.store offset=4
      local.get $p local.set $head
      local.get $i i32.const 100 i32.lt_u br_if 0)
    local.get $n i32.const 100 i32.div_u local.set $n
    i32.const 0 local.set $i
    (block (loop
      local.get $i local.get $n i32.ge_u br_if 1
      local.get $i i32.const 1 i32.add local.set $i
      local.get $head local.set $p
      (loop
        local.get $s local.get $p i32.load i32.add i32.const 65535 i32.and local.set $s
        local.get $p i32.load offset=4 local.tee $p br_if 0)
      br 0))
    local.get $s)
)
