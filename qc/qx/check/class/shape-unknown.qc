(data (Box state) (Box (at int) (n int)))
(define (get b) (-> (data) data) (%load b 1 (quote (%of Box))))
(get (Box 1 2))
