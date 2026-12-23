(define SEEN (%alloc 1))
(define (steps) (%cons (fn (b x) (%store b 0 x)) (quote ())))
(define (note v) ((%car (steps)) SEEN v))
(note 3)
