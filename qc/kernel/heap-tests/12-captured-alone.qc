(define (spin n acc) (if (%eq n 0) acc (spin (%sub n 1) (%cons n 7))))
(define (keeper p) (fn (n) (let ((a (%car p))) (let ((junk (spin n (quote ())))) (list a (%cdr p) (%car junk))))))
(define (run f) ((%car f) 2000000))
(run (%cons (keeper (%cons 41 (%cons 42 43))) 0))
