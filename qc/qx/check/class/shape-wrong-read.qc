(data (Box state) (Box (at int) (n int)))
(data (Bag state) (Bag (at int) (n int)))
(define (get b) (-> (Box) int) (%load b 1 (quote (%of Bag))))
(get (Box 1 2))
