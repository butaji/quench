(define (size-fail) (trap "out of memory"))
(define (other-version heat cold unit size) (-> (Heat Routine Asked int) Routine) cold)
(define (other-loop heat cold unit size) (-> (Heat Turn Looked int) Turn) cold)
(define (sampled heat w) (changes heat) (fills w) (fn (env) ((ticked heat w 0 0 0) env)))
