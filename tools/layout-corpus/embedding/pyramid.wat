(module
  ;; Sum triangular layers of a truncated tetrahedron.
  (func (export "run") (param $side i32) (param $base i32) (result i32)
    (local $row i32) (local $layer i32) (local $blocks i32)
    (block $done
      (loop $pyramid
        (br_if $done (i32.gt_s (local.get $side) (local.get $base)))
        (local.set $layer (i32.const 0))
        (local.set $row (i32.const 1))
        (block $next
          (loop $triangle
            (br_if $next (i32.gt_s (local.get $row) (local.get $side)))
            (local.set $layer (i32.add (local.get $layer) (local.get $row)))
            (local.set $row (i32.add (local.get $row) (i32.const 1)))
            (br $triangle)))
        (local.set $blocks (i32.add (local.get $blocks) (local.get $layer)))
        (local.set $side (i32.add (local.get $side) (i32.const 1)))
        (br $pyramid)))
    (local.get $blocks)))
