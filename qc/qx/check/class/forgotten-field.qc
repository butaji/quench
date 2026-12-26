(data (Rec2 (made mk2)) (Rec2 (a int) (b sym) (c int)))
(define (mk2 a) (let ((r (%alloc 3))) (begin (%store r 0 a) (%store r 2 a) r)))
(define (main n) (match (mk2 5) ((Rec2 a b c) (%symcat b "x"))))
(main 1)
