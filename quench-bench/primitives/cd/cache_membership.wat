(module
  (memory 1)
  ;; One presence byte per interned key (cd, absent).
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store8 (i32.const 0) (i32.const 1))
    (i32.store8 (i32.const 1) (i32.const 0))
    (select
      (select (i32.const 0) (i32.const 26) (i32.load8_u (i32.const 1)))
      (select (i32.const 24) (i32.const 0) (i32.load8_u (i32.const 0)))
      (local.get $arg))))
