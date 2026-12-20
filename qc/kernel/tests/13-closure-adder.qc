; => 15
(let ((make (fn (n) (fn (m) (%add n m)))) (add5 (make 5))) (add5 10))
