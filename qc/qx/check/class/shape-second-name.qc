(data (Box state) (Box (at int) (n int)))
(data (Bag state) (Bag (at int) (n int)))
(define (put a v) (-> (Box int) int) (changes a) (let ((b a)) (begin (%store b 1 v (quote (%of Bag))) (%load a 1))))
(put (Box 1 2) 7)
