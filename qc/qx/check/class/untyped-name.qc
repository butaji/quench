(sig said-at (-> (int) _))
(define (said-at at) (%peek at))
(let ((read (fn (at) (let ((got (said-at at))) (if (%null? got) 1 0))))) (read 4096))
