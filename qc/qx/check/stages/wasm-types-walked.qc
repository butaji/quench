(define (try-body ss h outs end) (-> ((seq WStmt) Make (seq Act) Act) Act)
  (fn (env) (begin (env-put (home-in env) 0 (len (drop ss (int-or-0 (get-slot env 0))))) (end env))))
