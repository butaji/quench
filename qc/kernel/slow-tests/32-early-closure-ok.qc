(let ((BOX (let ((b (%alloc 1))) (begin (%store b 0 5) b))) (mk (fn (k b) (fn (x) (%add x (%load b 0))))) (F (mk 1 BOX))) (F 1))
