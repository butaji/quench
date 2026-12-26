(data (WordRow bare) (WordRowOf (of (pair sym (pair data nil)))))
(define (layered layers i) (-> ((seq (seq WordRow)) int) (seq WordRow))
  (if (%null? layers)
    (quote ())
    (let* ((inner (layered (%cdr layers) (%add i 1))) (said (tab-new 8192)) (ends (%symcat "%u%layer" (%sys-show i))))
      (begin
        (each (fn (b) (mark1! said (%car b))) inner)
        (let ((new (hidden (%car layers) said ends (tab-new 1024)))) (app (map (fn (b) (list (new-in new (%car b)) (renamed-in new (cadr b)))) (%car layers)) inner))))))
(define (hidden rows said ends new) (-> ((seq WordRow) MarkTab sym TermTab) TermTab)
  (fills new)
  (begin (each (fn (b) (if (marked1? said (%car b)) (tab-set new (%car b) (%symcat (%car b) ends)) 0)) rows) new))
(define (new-in new x) (-> (TermTab sym) sym) (let ((e (tab-get new x))) (if (pair? e) (name-or-none (%cdr e)) x)))
(define (renamed-in new t) (-> (TermTab data) data)
  (cond
    ((truth? t) t)
    ((sym? t) (new-in new t))
    ((not (pair? t)) t)
    ((%eq? (%car t) (quote quote)) t)
    (else (%cons (renamed-in new (%car t)) (renamed-in new (%cdr t))))))
(define (packs? b) (-> (WordRow) truth) (head-is? (cadr b) (quote heap-packed)))
(define LINKED (quote linked%u%main))
(define START (quote start%u%main))
(define (row-where is? rows) (-> ((-> (WordRow) truth) (seq WordRow)) WordRow)
  (cond
    ((%null? rows) (fail (quote no-packed-start)))
    ((is? (%car rows)) (%car rows))
    (else (row-where is? (%cdr rows)))))
(define (start-row rows) (-> ((seq WordRow)) WordRow)
  (let ((start (name-or-none (kid (kid (kid (cadr (row-where packs? rows)) 1) 2) 0))))
    (list START (started (cadr (row-where (fn (b) (%eq? (%car b) start)) rows))))))
(define (started t) (-> (data) data)
  (cond
    ((not (pair? t)) t)
    ((%eq? (%car t) (quote quote)) t)
    ((%eq? (%car t) (quote %sys-args)) (quote (quote ("quench" ".aot-cut" "-"))))
    ((%eq? (%car t) (quote %sys-link)) LINKED)
    (else (%cons (started (%car t)) (started (%cdr t))))))
(define NEEDS-ROWS
  (quote
    ((said%u%name (fn (x%k%) x%k%))
      (named%u%need
        (fn (k%k% u%k%)
          (if (%eq? (%kind k%k%) (quote fn))
            #t
            (if (said%u%name k%k%) (if (%null? u%k%) #t (said%u%name u%k%)) #f))))
      (need%u%put
        (fn (r%k% at%k% i%k%)
          (if (%null? (%load r%k% 0))
            (weak%u%word at%k% i%k% 0)
            (if (named%u%need (%load r%k% 0) (%load r%k% 4))
              0
              (let ((_ (%store at%k% i%k% (%load r%k% 3)))) (left%u%out at%k% i%k% (%load r%k% 0)))))))
      (weak%u%word (fn (at%k% i%k% k%k%) 0))
      (left%u%out (fn (at%k% i%k% k%k%) 0))
      (needs%u%met
        (fn (rs%k%)
          (if (%null? rs%k%)
            0
            (let ((r%k% (%car rs%k%)))
              (let ((_ (need%u%put r%k% (%load r%k% 1) (%load r%k% 2)))) (needs%u%met (%cdr rs%k%))))))))))
(define MAIN
  (quote (fn () (let ((all%k% (start%u%main))) (let ((_ (needs%u%met (%cdr (%cdr all%k%))))) ((%car all%k%)))))))
(define MAIN-WHOLE (quote (fn () ((%car (start%u%main))))))
(define (whole-program under runtime program keeps) (-> (data data data sym) data)
  (let ((start (body-in program)) (rows (rows-in runtime)))
    (if (head-is? start (quote fn))
      (list (quote let)
        (layered
          (list (rows-in under) (%cons (start-row rows) (keep (fn (b) (not (packs? b))) rows))
            (app (rows-in program) (%cons (list LINKED (list (quote fn) (quote ()) start)) NEEDS-ROWS))) 0)
        (if (%eq? keeps "named") MAIN MAIN-WHOLE))
      (fail (quote not-a-program)))))
(define (packed-again made alone) (-> (data data) data)
  (list (quote let) (rows-in made)
    (list (quote let) (list (list (quote packed%u%whole) (list (quote heap-packed) (body-in made)))) (if (%null? alone) (quote (heap-held)) (list alone (quote (heap-held)))))))
(define RUN-RULES
  (quote
    ((ahead shape-add) (whole shape-put) (hints key-cache cache-from cache-at) (always cache-full?) (misses slot-cache)
      (inner heap-inner!) (fills cache-miss) (empties gc-fins) (feeds heap-finalize!) (keeps heap-packed heap-held)
      (says said%u%name) (weakens weak%u%word) (leaves left%u%out) (cuts needs%u%met))))
(define (made-whole d) (-> (data) _)
  (let* ((whole (whole-program (kid d 0) (kid d 1) (kid d 2) (name-or-none (kid d 3)))) (kept (run-kept-names RUN-RULES))
         (e (reset (list (quote made) (packed-again (finished-whole (run-whole (run-names kept whole) RUN-RULES whole) kept) (if (pair? (kids-from d 4)) (kid d 4) (quote ())))))))
    (if (head-is? e (quote made)) (list (quote residual) (cadr e) (quote ())) e)))
