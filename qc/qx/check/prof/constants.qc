(define (kept) (quote (("_VERSION" . "Lua 5.4") (pi . 3.141592653589793) (zero . -0.0) (most . 1e300) ("." . "7") (7 . "7") ("." ".") (a "x y" . "") "a\nb\"c\\" "#t" #t "()" () 281474976710656 -9007199254740993 (quote . "x y") (quote "x y") ((1 "b c") 2.0 2))))
(define (each-kept xs n acc) (if (%lt n 1) (if (%null? xs) acc (each-kept (%cdr xs) 2 (%cons (%car xs) acc))) (each-kept xs (%sub n 1) (%cons (kept) (%cons (%car (kept)) acc)))))
(define (turned n) (if (%lt n 1) (kept) (%cons (%cdr (%car (kept))) (turned (%sub n 1)))))
(fn (x) (%cons (turned x) (each-kept (kept) x (kept))))
