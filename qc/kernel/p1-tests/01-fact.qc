; => 10 3628800
(let ((fact (fn (n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1))))))) (fn (x) (fact x)))
