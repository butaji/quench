(data One (One (a int)))
(data Hold (Hold (one One)))
(define (f h) (match h ((Hold (One a)) a)))
(f (Hold (One 1)))
