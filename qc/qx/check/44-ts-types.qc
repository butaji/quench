(define (ts-laws) (-> () (seq Law)) (with-dev (quote ts-builds) ts-program-laws))
(define (ts-program-laws dev) (-> (sym) (seq Law))
  (map2
    (fn (name r)
      (Law name
        (if (ran? r)
          (case name
            ((ts-tags-print) (ts-prints r "tests/types/tags"))
            ((ts-claims-print) (ts-prints r "tests/types/claims"))
            (else #t))
          (outcome r))))
    (quote (ts-tags-print ts-claims-print ts-holds-run ts-paths-run ts-mods-run ts-packages-run))
    (run-all
      (map (fn (f) (list dev f))
        (quote ("tests/types/tags.tsx" "tests/types/claims.ts" "tests/types/holds.ts" "tests/types/paths/app/main.ts"
                 "tests/types/mods/main.ts" "tests/types/packages/main.ts"))))))
(define (ts-prints r name) (-> (Ran sym) (or bool sym))
  (if (%eq? (outcome r) (%sys-read (%symcat name ".expected")))
    #t
    (cat (list name " prints something else than " name ".expected"))))
