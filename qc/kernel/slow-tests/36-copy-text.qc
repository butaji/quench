(define (go n s) (if (%lt n 1) s (go (%sub n 1) (%symcat s (quote x)))))
(go 3 (quote ()))
