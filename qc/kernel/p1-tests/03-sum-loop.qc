; => 100 4950
(let ((loop (fn (i acc n) (if (%lt i n) (loop (%add i 1) (%add acc i) n) acc)))) (fn (x) (loop 0 0 x)))
