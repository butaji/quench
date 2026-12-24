(data (Box state) (Box (at int) (n int)))
(define (put b v) (-> (Box int) int) (changes b) (begin (%store b 1 v (quote (%of Box))) (%load b 1 (quote (%of Box)))))
(put (Box 1 2) 7)
