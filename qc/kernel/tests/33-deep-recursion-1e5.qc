; => 100000
(let ((count (fn (n) (if (%eq n 0) 0 (%add 1 (count (%sub n 1))))))) (count 100000))
