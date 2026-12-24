(after openings/writes-with.qc)
(define SEEN (fill-block 1 0))
(define (note v) (with (fn (b x) (%store b 0 x)) SEEN v))
(note 3)
