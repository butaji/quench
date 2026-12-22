(data (V bare) (VB (v bool)) (VT (v sym)) (VI (v int)))
(define (what x) (match x ((VT s) (quote text)) ((VB b) (quote bool)) ((VI i) (%add i 1))))
(%cons (what #t) (%cons (what #f) (%cons (what (quote hi)) (what 4))))
