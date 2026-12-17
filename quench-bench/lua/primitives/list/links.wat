(module
  (memory 1)
  ;; Same ring as links.lua. Each node is (val, next byte offset).
  (func (export "walk") (param $n i32) (param $stride i32) (result i32)
    (local $x i32) (local $y i32)
    (loop $init
      local.get $x local.get $x i32.const 3 i32.shr_u i32.store
      local.get $x local.get $x local.get $stride i32.const 8 i32.mul i32.add
      i32.const 255 i32.and i32.store offset=4
      local.get $x i32.const 8 i32.add local.tee $x i32.const 256 i32.lt_u br_if $init)
    i32.const 0 local.set $x
    i32.const 8 local.set $y
    local.get $stride i32.const 1 i32.eq
    if
      (block $done (loop $serial
        local.get $n i32.eqz br_if $done
        local.get $x i32.load offset=4 local.set $x
        local.get $x i32.load offset=4 local.set $x
        local.get $n i32.const 1 i32.sub local.set $n br $serial))
    else
      (block $done (loop $parallel
        local.get $n i32.eqz br_if $done
        local.get $x i32.load offset=4 local.set $x
        local.get $y i32.load offset=4 local.set $y
        local.get $n i32.const 1 i32.sub local.set $n br $parallel))
    end
    local.get $x i32.load i32.const 32 i32.mul local.get $y i32.load i32.add))
