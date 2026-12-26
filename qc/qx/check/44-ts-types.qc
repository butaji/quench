(define (ts-laws) (-> () (seq Law))
  (map2
    (fn (name r)
      (Law name
        (case name
          ((ts-refused) (ts-refusals "tests/types/refused.ts" (err-of r)))
          ((ts-tags-refused) (ts-refusals "tests/types/tags-refused.tsx" (err-of r)))
          ((ts-mods-refused) (ts-refusals "tests/types/mods/refused.ts" (err-of r)))
          ((ts-packages-refused) (ts-refusals "tests/types/packages/refused.ts" (err-of r)))
          ((ts-claims-refused) (ts-refusals "tests/types/claims-refused.ts" (err-of r)))
          ((ts-tags-print) (ts-prints r "tests/types/tags"))
          ((ts-claims-print) (ts-prints r "tests/types/claims"))
          (else (if (ran? r) #t (shorten (err-of r)))))))
    (quote (ts-holds ts-tags ts-app ts-refused ts-tags-refused ts-paths ts-mods ts-mods-refused ts-packages
             ts-packages-refused ts-claims ts-claims-refused ts-tags-print ts-claims-print ts-holds-run ts-paths-run
             ts-mods-run ts-packages-run ts-large ts-apps))
    (begin
      (run-one (list (qx) (quote build-dev)))
      (run-all
        (app
          (map (fn (f) (list (qx) (quote types) f))
            (quote ("tests/types/holds.ts" "tests/types/tags.tsx" "bench/next-app/server.ts" "tests/types/refused.ts"
                     "tests/types/tags-refused.tsx" "tests/types/paths/app/main.ts" "tests/types/mods/main.ts"
                     "tests/types/mods/refused.ts" "tests/types/packages/main.ts" "tests/types/packages/refused.ts"
                     "tests/types/claims.ts" "tests/types/claims-refused.ts")))
          (app
            (map (fn (f) (list "target/quench-dev" f))
              (quote ("tests/types/tags.tsx" "tests/types/claims.ts" "tests/types/holds.ts"
                       "tests/types/paths/app/main.ts" "tests/types/mods/main.ts" "tests/types/packages/main.ts")))
            (list (list (qx) (quote types) (ts-large 1000))
              (list "sh" "-c" (%symcat (qx) " types bench/ts/apps/*.ts")))))))))
(define (ts-refusals f said) (-> (sym sym) (or bool sym))
  (let* ((want (ts-marked f (split-lines (bytes (%sys-read f))) 1))
         (got (nm-set-of (map ts-place (said-lines said))))
         (all (nm-set-of want))
         (missed (keep (fn (p) (not (nm-has? got p))) want))
         (extra (keep (fn (l) (not (nm-has? all (ts-place l)))) (said-lines said))))
    (cond
      ((pair? missed) (cat (list "accepted: " (%car missed))))
      ((pair? extra) (cat (list "refused but not marked: " (text (%car extra)))))
      (else #t))))
(define (ts-prints r name) (-> (Ran sym) (or bool sym))
  (if (%eq? (outcome r) (%sys-read (%symcat name ".expected")))
    #t
    (cat (list name " prints something else than " name ".expected"))))
(define (said-lines said) (keep (fn (l) (pair? l)) (split-lines (bytes said))))
(define (ts-marked f ls n) (-> (sym (seq (seq int)) int) (seq sym))
  (if (pair? ls)
    (if (ends? "// refused" (text (%car ls)))
      (%cons (cat (list f ":" (itos n))) (ts-marked f (%cdr ls) (+ n 1)))
      (ts-marked f (%cdr ls) (+ n 1)))
    (quote ())))
(define (ts-place l) (-> ((seq int)) sym) (text (ts-upto l 0)))
(define (ts-upto l colons)
  (if (pair? l)
    (if (= (%car l) 58)
      (if (= colons 1) (quote ()) (%cons 58 (ts-upto (%cdr l) (+ colons 1))))
      (%cons (%car l) (ts-upto (%cdr l) colons)))
    (quote ())))
(define (ts-large n) (-> (int) sym)
  (projection-write (tree-tmp "large.ts")
    (cat
      (map (fn (i) (cat (list "function f" (itos i) "(a: number, b: string): number { return a; }\n"))) (range 0 n)))))
