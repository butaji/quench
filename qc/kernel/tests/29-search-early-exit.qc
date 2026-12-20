; => -4
(let ((find-neg (fn (xs) (if (%null? xs) 0 (if (%lt (%car xs) 0) (shift k (%car xs)) (find-neg (%cdr xs))))))) (reset (find-neg (quote (3 1 -4 5)))))
