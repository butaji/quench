(data (WordRow bare) (WordRowOf (of (pair sym (pair Term nil)))))
(define (layered layers i program) (-> ((seq (seq WordRow)) int (seq WordRow)) (seq WordRow))
  (if (%null? layers)
    program
    (let* ((inner (layered (%cdr layers) (%add i 1) program))
           (said (tab-new 8192))
           (ends (%symcat "%u%layer" (%sys-show i))))
      (begin
        (each (fn (b) (mark1! said (%car b))) inner)
        (let ((new (hidden (%car layers) said ends (tab-new 1024))))
          (begin
            (tab-set new (quote %store) (quote %slot!))
            (app (map (fn (b) (list (new-in new (%car b)) (renamed-in new (cadr b)))) (%car layers)) inner)))))))
(define (hidden rows said ends new) (-> ((seq WordRow) MarkTab sym TermTab) TermTab)
  (fills new)
  (begin (each (fn (b) (if (marked1? said (%car b)) (tab-set new (%car b) (%symcat (%car b) ends)) 0)) rows) new))
(define (new-in new x) (-> (TermTab sym) sym) (let ((e (tab-get new x))) (if (pair? e) (name-or-none (%cdr e)) x)))
(define (renamed-in new t)
  (cond
    ((bool-val? t) t)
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
(define (started t)
  (cond
    ((not (pair? t)) t)
    ((%eq? (%car t) (quote quote)) t)
    ((%eq? (%car t) (quote %sys-args)) (quote (quote ("quench" ".aot-cut" "-"))))
    ((%eq? (%car t) (quote %sys-link)) LINKED)
    (else (%cons (started (%car t)) (started (%cdr t))))))
(define NEEDS-ROWS
  (quote ((need%u%put
            (fn (r%k% at%k% i%k%)
              (if (%null? (%load r%k% 0)) 0
                (if (%eq? (%kind (%load r%k% 0)) (quote fn)) 0
                  (cut%u%slot at%k% i%k% (%load r%k% 0) (%load r%k% 4) (%load r%k% 3))))))
          (cut%u%slot (fn (at%k% i%k% k%k% u%k% g%k%) 0))
          (needs%u%met
            (fn (rs%k%)
              (if (%null? rs%k%) 0
                (let ((r%k% (%car rs%k%)))
                  (let ((_ (need%u%put r%k% (%load r%k% 1) (%load r%k% 2)))) (needs%u%met (%cdr rs%k%))))))))))
(define MAIN
  (quote (fn () (let ((all%k% (start%u%main))) (let ((_ (needs%u%met (%cdr (%cdr all%k%))))) ((%car all%k%)))))))
(define MAIN-WHOLE (quote (fn () ((%car (start%u%main))))))
(define (whole-program under runtime program keeps)
  (let ((start (body-in program)) (rows (rows-in runtime)))
    (if (head-is? start (quote fn))
      (let-made
        (layered (list (rows-in under) (%cons (start-row rows) (keep (fn (b) (not (packs? b))) rows))) 0
          (app (rows-in program) (%cons (list LINKED (lambda-of (quote ()) start)) NEEDS-ROWS)))
        (if (%eq? keeps "named") MAIN MAIN-WHOLE))
      (fail (quote not-a-program)))))
(define (packed-again made)
  (let-made (rows-in made)
    (let-made (list (list (quote packed%u%whole) (list (quote heap-packed) (body-in made)))) (quote (heap-held)))))
(define RUN-RULES
  (quote ((ahead shape-add)
          (whole shape-put)
          (hints key-cache cache-from cache-at moulds-new)
          (always cache-full?)
          (learns class-made! pinned! method-note mould-learn)
          (misses slot-cache)
          (moves move-slots)
          (opens slots-empty new-dict)
          (inner heap-inner!)
          (itself cache-miss)
          (empties gc-fins)
          (feeds heap-finalize!)
          (keeps heap-packed heap-held os-fault os-slice os-symcat os-hash os-symbyte os-byte-len os-byte-set os-get32
            os-get64 os-put32 os-put64 seg-overflow)
          (leaves cut%u%slot))))
(define (made-whole d) (-> (Term) _)
  (let* ((whole (whole-program (kid d 0) (kid d 1) (kid d 2) (name-or-none (kid d 3))))
         (kept (run-kept-names RUN-RULES))
         (rules (%cons (%cons (quote names) (quoted-names (kid d 2) (quote ()))) RUN-RULES))
         (e
           (reset
             (let ((made (finished-whole (only-read (run-whole (run-names kept whole) rules whole) kept) kept)))
               (list (quote made) (list (quote residual) (packed-again (%car made)) (quote ()) (%cdr made)))))))
    (if (head-is? e (quote made)) (cadr e) e)))
