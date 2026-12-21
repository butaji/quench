; :: int [-inf, +inf] {} | captured, captured
(let ((ev (fn (n) (if (%lt n 1) 1 (od (%sub n 1))))) (od (fn (n) (if (%lt n 1) 0 (ev (%sub n 1)))))) (ev 5))
