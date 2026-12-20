; => 14
(let ((yield (fn (v) (shift k (%cons v k)))) (gen (fn () (let ((a (yield 1))) (let ((b (yield (%add a 10)))) (let ((c (yield 3))) (%add b c)))))) (drive (fn (r total) (if (%eq? (%kind r) (quote list)) (drive (reset ((%cdr r) 0)) (%add total (%car r))) (%add total r))))) (drive (reset (gen)) 0))
