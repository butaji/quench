(let ((G (list (fn (x) (%add x (%load BOX 0))))) (BOX (let ((b (%alloc 1))) (begin (%store b 0 5) b)))) ((%car G) 1))
