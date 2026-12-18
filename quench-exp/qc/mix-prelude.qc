; mix-prelude.qc: cells for subject programs running unspecialized. Specialized, mix makes each
; cell a residual variable (see mix-resolve.qc); here it is a one-slot table.

(define (cell v) (list v))
(define (cell-get c) (get c 1))
(define (cell-set! c v) (put! c 1 v))
