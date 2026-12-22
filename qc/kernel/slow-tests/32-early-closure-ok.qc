(let ((BOX (let ((b (%alloc 1))) (begin (%store b 0 5) b))) (G (list (fn (x) (%add x (%load BOX 0)))))) ((%car G) 1))
