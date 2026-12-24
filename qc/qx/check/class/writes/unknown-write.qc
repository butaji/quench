(define SEEN (fill-block 1 0))
(define (steps) (%cons (fn (b x) (%store b 0 x)) (quote ())))
(define (note v) ((%car (steps)) SEEN v))
(note 3)
