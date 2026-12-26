(define (ts-laws) (-> () (seq Law))
  (map2
    (fn (name r)
      (Law name
        (case name
          ((ts-tags-print) (ts-prints r "tests/types/tags"))
          ((ts-claims-print) (ts-prints r "tests/types/claims"))
          (else (if (ran? r) #t (shorten (err-of r)))))))
    (quote (ts-tags-print ts-claims-print ts-holds-run ts-paths-run ts-mods-run ts-packages-run))
    (begin
      (run-one (list (qx) (quote build-dev)))
      (run-all
        (map (fn (f) (list "target/quench-dev" f))
          (quote ("tests/types/tags.tsx" "tests/types/claims.ts" "tests/types/holds.ts" "tests/types/paths/app/main.ts"
                   "tests/types/mods/main.ts" "tests/types/packages/main.ts")))))))
(define (ts-prints r name) (-> (Ran sym) (or bool sym))
  (if (%eq? (outcome r) (%sys-read (%symcat name ".expected")))
    #t
    (cat (list name " prints something else than " name ".expected"))))
