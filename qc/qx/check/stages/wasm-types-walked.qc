(define (host-of i types) (-> (Import (seq FnType)) Run)
  (fn (env) (begin (env-put env 0 (len (params-of (type-of types (env-get env 0))))) NORMAL)))
