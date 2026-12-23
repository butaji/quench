(define SEEN (%alloc 1))
(define (with f b v) (f b v))
(define (note v) (with (fn (b x) (%store b 0 x)) SEEN v))
(note 3)
