(define (put-on f xs) (-> ((-> (a) b) (seq a)) (seq b)) (if (%null? xs) (quote ()) (%cons (%car xs) (put-on f (%cdr xs)))))
(define (say n) (-> (int) int) (begin (put-on (fn (x) "s") (%cons 1 (%cons n (quote ())))) n))
(say 3)
