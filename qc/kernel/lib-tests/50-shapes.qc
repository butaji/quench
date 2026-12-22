; => (0 1 2 -1 1 (x y z) 3 0 0 1 0)
; shapes: slots in insertion order, shared transitions, keys, counts
(let ((a (shape-add (shape-add (shape-add ROOT "x" 0) "y" 0) "z" 0))
      (b (shape-add (shape-add (shape-add ROOT "x" 0) "y" 0) "z" 0)))
  (list (shape-slot a "x") (shape-slot a "y") (shape-slot a "z") (shape-slot a "w")
        (%eq? a b) (shape-keys a) (shape-count a) (%eq? ROOT DICT) (shape-count ROOT)
        (%eq? (shape-add ROOT "x" 0) (shape-add ROOT "x" 0)) (%eq? (shape-add ROOT "x" 0) (shape-add ROOT "x" 1))))
