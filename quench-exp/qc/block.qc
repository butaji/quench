; block.qc: the source-level Block grammar, as a predicate. Code is data: a Block is an atom (a
; constant or a name) or a list whose head names its form, and everything else is a call
; (a primitive's or a function's). The forms are seq (do), if, loop (while; and, or),
; binding (let, set!, fn), exits (return, break) and quote of a datum; a program is
; (define (f x...) B...) forms and Blocks. mix's residuals (all three projections) are Blocks,
; so mix, qc-interp and the compilers take them again.

; Each name from i up to the table's end is a string (block-names?), each a Block (block-all?).
(define (block-names? t i)
  (and (= (kind t) "table") (block-names-from t i)))

(define (block-names-from t i)
  (if (<= i (len t)) (and (= (kind (get t i)) "string") (block-names-from t (+ i 1))) #t))

(define (block-all? t i)
  (if (<= i (len t)) (and (block? (get t i)) (block-all? t (+ i 1))) #t))

(define (block-binding? b) (and (= (kind b) "table") (= (len b) 2) (= (kind (get b 1)) "string") (block? (get b 2))))

(define (block-bindings? bs)
  (and (= (kind bs) "table") (block-bindings-from bs 1)))

(define (block-bindings-from bs i)
  (if (<= i (len bs)) (and (block-binding? (get bs i)) (block-bindings-from bs (+ i 1))) #t))

(define (block-form? b h n)
  (cond ((= h "quote") (= n 2))
        ((= h "if") (and (>= n 3) (<= n 4) (block-all? b 2)))
        ((= h "let") (and (>= n 2) (block-bindings? (get b 2)) (block-all? b 3)))
        ((= h "set!") (and (= n 3) (= (kind (get b 2)) "string") (block? (get b 3))))
        ((= h "fn") (and (>= n 2) (block-names? (get b 2) 1) (block-all? b 3)))
        ((= h "break") (= n 1))
        ((= h "return") (and (<= n 2) (block-all? b 2)))
        (else (block-all? b 1))))

(define (block? b)
  (if (= (kind b) "table")
      (and (> (len b) 0) (block-form? b (get b 1) (len b)))
      (not (= (kind b) "function"))))

; A top-level form: a (define (f x...) B...) with Block parameters' names and body, or a Block.
(define (block-decl? d)
  (if (and (= (kind d) "table") (= (get d 1) "define"))
      (and (block-names? (get d 2) 1) (block-all? d 3))
      (block? d)))

(define (block-program? prog) (block-program-from prog 1))

(define (block-program-from prog i)
  (if (<= i (len prog)) (and (block-decl? (get prog i)) (block-program-from prog (+ i 1))) #t))
