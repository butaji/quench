; Copy propagation after arity raising and inlining. The specializer makes
; fresh locals, tuple components have distinct suffixes and inlining renames
; every binder apart. A definition therefore has one binding per local name,
; even across nested functions. Scan writes in closures before removing any
; lets, since a copy of a mutable variable captures its value at that point.

(define (simplify-raised defs entry)
  (copy-defs (inline-single defs entry) 1 (list)))

(define (copy-defs defs i out)
  (if (> i (len defs)) out
      (let ((d (get defs i)))
        (copy-defs defs (+ i 1)
          (conj out
            (if (and (ar-def? d) (= (len d) 3))
                (let ((b (get d 3)))
                  (code2 "define" (get d 2) (copy-code b (copy-params (get d 2) 2 (table)) (copy-writes b (table)))))
                d))))))

(define (copy-params sig i env)
  (if (> i (len sig)) env
      (copy-params sig (+ i 1) (assoc env (get sig i) (get sig i)))))

(define (copy-writes c out)
  (cond ((or (not (= (kind c) "table")) (= (get c 1) "quote")) out)
        ((= (get c 1) "set!") (copy-write-items c 3 (assoc out (get c 2) #t)))
        ((= (get c 1) "set-values!") (copy-write-items c 3 (copy-assigned (get c 2) 1 out)))
        (else (copy-write-items c 1 out))))

(define (copy-assigned names i out)
  (if (> i (len names)) out (copy-assigned names (+ i 1) (assoc out (get names i) #t))))

(define (copy-write-items c i out)
  (if (> i (len c)) out (copy-write-items c (+ i 1) (copy-writes (get c i) out))))

(define (copy-code c env written)
  (cond ((= (kind c) "string") (let ((v (get env c))) (if (= v nil) c v)))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) c)
        ((= (get c 1) "fn")
         (copy-items c 3 (copy-params (get c 2) 1 env) written (tuple2 "fn" (get c 2))))
        ((and (= (get c 1) "let") (= (len c) 3))
         (copy-let (get c 2) 1 (get c 3) env written (tuple0)))
        (else (copy-items c 1 env written (tuple0)))))

(define (copy-items c i env written out)
  (if (> i (len c)) out
      (copy-items c (+ i 1) env written (conj out (copy-code (get c i) env written)))))

; Only generated locals and scalar literals can stand for a binding. Globals
; may change across calls, and rebuilding quoted compound data loses identity.
(define (copy-let bs i body env written out)
  (if (> i (len bs))
      (let ((b (copy-code body env written)))
        (if (= (len out) 0) b (code2 "let" out b)))
      (let ((pair (get bs i)) (v (get pair 1)) (x (copy-code (get pair 2) env written)))
        (if (and (not (get written v))
                 (or (get SCALARS (kind x)) (= x "nil")
                     (and (= (kind x) "string") (get env x) (not (get written x)))))
            (copy-let bs (+ i 1) body (assoc env v x) written out)
            (copy-let bs (+ i 1) body (assoc env v v) written (conj out (tuple2 v x)))))))
