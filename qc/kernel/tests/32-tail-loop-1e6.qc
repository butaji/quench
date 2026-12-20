; => 1000000
(let ((loop (fn (n acc) (if (%eq n 0) acc (loop (%sub n 1) (%add acc 1)))))) (loop 1000000 0))
