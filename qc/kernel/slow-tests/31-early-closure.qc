(let ((mk (fn (k) (fn (x) (%add x (%load BOX 0))))) (F (mk 1)) (BOX (let ((b (%alloc 1))) (begin (%store b 0 5) b)))) (F 1))
