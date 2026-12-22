(define (key t) (case t ((#) 1) ((|) 2) (else 3)))
(list (key (quote #)) (key (quote |)) (key (quote x)) (%byte-len "a\"b"))
