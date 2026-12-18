; block.qc: the source-level Block grammar, as a predicate. Code is data: a Block is an atom (a
; constant or a name) or a list whose head names its form, and everything else is a call
; (a primitive's or a function's). The forms are seq (do), if, loop (while; and, or),
; binding (let, set!, fn), exits (return, break) and quote of an atom; a program is
; (define (f x...) B...) forms and Blocks. mix's residuals (all three projections) are Blocks,
; so mix, qc-interp and the compilers take them again.

(define (block-names? t i)
  (let ((ok (= (kind t) "table")))
    (while (and ok (<= i (len t)))
      (set! ok (= (kind (get t i)) "string"))
      (set! i (+ i 1)))
    ok))

(define (block-all? t i)
  (let ((ok #t))
    (while (and ok (<= i (len t)))
      (set! ok (block? (get t i)))
      (set! i (+ i 1)))
    ok))

(define (block-binding? b) (and (= (kind b) "table") (= (len b) 2) (= (kind (get b 1)) "string") (block? (get b 2))))

(define (block-bindings? bs)
  (let ((ok (= (kind bs) "table")) (i 1))
    (while (and ok (<= i (len bs)))
      (set! ok (block-binding? (get bs i)))
      (set! i (+ i 1)))
    ok))

(define (block-form? b h n)
  (cond ((= h "quote") (and (= n 2) (not (= (kind (get b 2)) "table"))))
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

(define (block-program? prog)
  (let ((ok #t) (i 1))
    (while (and ok (<= i (len prog)))
      (let ((d (get prog i)))
        (set! ok (if (and (= (kind d) "table") (= (get d 1) "define"))
                     (and (block-names? (get d 2) 1) (block-all? d 3))
                     (block? d))))
      (set! i (+ i 1)))
    ok))
