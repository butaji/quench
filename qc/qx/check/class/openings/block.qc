(data (Ints bare) (InInts (words (block (rest int)))))
(define (put2 t) (begin (%store t 0 "a") 0))
(sig use (-> (Ints) int))
