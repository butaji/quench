; => 6
(let ((b (%alloc 1)) (inc (fn () (%store b 0 (%add (%load b 0) 1))))) (let ((a (inc)) (c (inc)) (d (inc))) (%add a (%add c d))))
