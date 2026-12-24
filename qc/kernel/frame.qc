(define (env-up e n) (if (%lt n 2) (if (%eq n 0) e (%load e F-UP)) (env-up (%load (%load e F-UP) F-UP) (%sub n 2))))
(define (env-out e) (%load e F-UP))
(define (slot-reader h i)
  (case h
    ((0) (fn (env) (env-get env i)))
    ((1) (fn (env) (env-get (env-out env) i)))
    ((2) (fn (env) (env-get (env-out (env-out env)) i)))
    ((3) (fn (env) (env-get (env-out (env-out (env-out env))) i)))
    (else (fn (env) (env-get (env-up env h) i)))))
(define (slot-writer h i)
  (case h
    ((0) (fn (env v) (env-put env i v)))
    ((1) (fn (env v) (env-put (env-out env) i v)))
    (else (fn (env v) (env-put (env-up env h) i v)))))
