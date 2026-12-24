(data (Box state) (Box (at int) (n int)))
(define (get b) (-> (Box) int) (%load b 1 (quote (%kept Box))))
(get (Box 1 2))
