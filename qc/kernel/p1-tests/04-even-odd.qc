; => 7 0
(let ((even (fn (n) (if (%eq n 0) 1 (odd (%sub n 1))))) (odd (fn (n) (if (%eq n 0) 0 (even (%sub n 1)))))) (fn (x) (even x)))
