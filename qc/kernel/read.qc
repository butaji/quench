(define (part d i) (at-place d i (fn () (fail (quote no-such-part)))))
(define (name-in-term d) (if (sym? d) d (fail (list (quote not-a-name) d))))
(define (names-in d) (if (pair? d) (let ((x (name-in-term (%car d)))) (%cons x (names-in (%cdr d)))) (quote ())))
(define (let-binds d) (if (pair? d) (let ((b (%car d))) (%cons (list (name-in-term (part b 0)) (part b 1)) (let-binds (%cdr d)))) (quote ())))
