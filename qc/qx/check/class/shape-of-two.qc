(data (Pt state) (Box (at int) (n int)) (Bag (at int) (n int)))
(define (put b v) (-> (Pt int) int) (changes b) (begin (%store b 1 v (quote (%of Bag))) v))
(put (Box 1 2) 7)
