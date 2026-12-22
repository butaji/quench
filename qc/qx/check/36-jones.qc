(define (shrink-verdict name n)
  (let ((lim (limit-of name)))
    (cond ((< n 0) (quote not-measured))
          ((if lim (< lim n) #f) (cat (list (itos n) (quote " > ") (itos lim))))
          (else (begin (if (if lim (< n lim) #t) (set-limits! (list (list name n))) 0) #t)))))
(define (JONES-DIR) (quote qc/qx/check/jones/))
(define (JONES) (map (fn (f) (%symcat (JONES-DIR) (%slice f 0 (- (%byte-len f) 3)))) (keep (fn (f) (suffix? (quote .qc) f)) (%sys-list (JONES-DIR)))))
(define (JONES-JOBS) (map (fn (n) (list (qx) (quote show) (quote jones) (%symcat n ".lua"))) (%cons (%symcat (JONES-DIR) "00-empty") (JONES))))
(define (jones-pair r) (if (= (nth r 0) 0) (%car (%sys-parse (nth r 2))) (quote ())))
(define (over base ps i) (let ((b (nth base i))) (sum (map (fn (p) (let ((d (- (nth p i) b))) (if (< d 0) 0 d))) ps))))
(define (GROWTH-UNIT)
  (quote ("local t@ = {n = @, name = 'unit @', list = {1, 2, 3}}"
          "function t@:add(a, b)"
          "  if a < b then self.n = self.n + a else self.n = self.n - b end"
          "  return self.n"
          "end"
          "for i = 1, #t@.list do"
          "  t@.n = t@:add(i, t@.list[i]) .. ''"
          "end"
          "print(t@.name, t@.n)")))
(define (unit-text i) (concat-map (fn (l) (list (join-with (itos i) (parts-at l 0 0)) (text (quote (10))))) (GROWTH-UNIT)))
(define (parts-at l from i)
  (let ((c (%symbyte l i)))
    (cond ((< c 0) (list (%slice l from i))) ((= c 64) (%cons (%slice l from i) (parts-at l (+ i 1) (+ i 1)))) (else (parts-at l from (+ i 1))))))
(define (join-with x ps) (cat (%cons (%car ps) (concat-map (fn (p) (list x p)) (%cdr ps)))))
(define (growth-file n) (let ((f (cat (list (quote /tmp/qx-check-growth-) (itos n) (quote .lua))))) (begin (%sys-write f (cat (concat-map unit-text (range 0 n)))) f)))
(define (p1-bytes r) (if (= (nth r 0) 0) (%byte-len (nth r 2)) -1))
(define (P1-LINE-MOST) 1000)
(define (P1-REAL) (quote bench/awfy/json.lua))
(define (growth-laws)
  (let* ((n 12) (files (list (growth-file n) (growth-file (* 2 n)) (growth-file (* 4 n)) (P1-REAL) (%symcat (JONES-DIR) "00-empty.lua")))
         (bs (map p1-bytes (run-all (map (fn (f) (list (qx) (quote show) (quote p1) f)) files)))) (ok (not (any? (fn (b) (< b 0)) bs)))
         (lines-in (fn (f) (lines (bytes (%sys-read f))))) (a (%car bs)) (b (nth bs 1)) (c (nth bs 2)))
    (list (list (quote p1-size-linear) (cond ((not ok) (quote not-measured)) ((< (* 21 (- b a)) (* 10 (- c b))) (cat (list (itos n) (quote " units more: ") (itos (- b a)) (quote " bytes; ") (itos (* 2 n)) (quote " more: ") (itos (- c b))))) (else #t)))
          (list (quote p1-bytes-per-line) (cond ((not ok) (quote not-measured)) ((< (P1-LINE-MOST) (/ (- (nth bs 3) (nth bs 4)) (lines-in (P1-REAL)))) (cat (list (itos (/ (- (nth bs 3) (nth bs 4)) (lines-in (P1-REAL)))) (quote " bytes a line, at most ") (itos (P1-LINE-MOST))))) (else #t))))))
(define (jones-laws)
  (let* ((ps (map jones-pair (run-all (JONES-JOBS)))) (ok (not (any? (fn (p) (%null? p)) ps)))
         (excess (fn (i) (if ok (over (%car ps) (%cdr ps) i) -1))))
    (list (list (quote jones-lua-syntax) (shrink-verdict (quote jones-lua-syntax) (excess 0)))
          (list (quote jones-lua-untyped) (shrink-verdict (quote jones-lua-untyped) (excess 1))))))
