; => 1
(let ((ev (fn (n) (if (%eq n 0) 1 (od (%sub n 1))))) (od (fn (n) (if (%eq n 0) 0 (ev (%sub n 1)))))) (ev 10))
