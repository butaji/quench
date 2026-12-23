(define (fact n) (if (%lt n 2) 1 (%mul n (fact (%sub n 1)))))
(fact 15)
