(define (AOT) (-> () sym) "target/quench-dev")
(define (AOT-RUN) (-> () sym)
  "l=$0; q=$PWD/$1; T=$(mktemp -d) && cp tests/aot.$l tests/aot-parts -r $T/ && cd $T && $q aot aot.$l $l.out && \
   ./$l.out x.lua 'two words' > aot && $q aot.$l x.lua 'two words' > jit && $q --no-jit aot.$l x.lua 'two words' > \
   plain && cat aot && cmp aot jit && cmp aot plain && echo alike; r=$?; rm -r $T; exit $r")
(define (three-ways-laws) (-> () (seq Law))
  (match (run-one (list (qx) "build-dev"))
    ((Ran status _ _ err _)
     (if (= status 0)
       (map2
         (fn (l r)
           (Law (%symcat "one-program-three-ways-" l)
             (if (passes? (cat (list "aot " l " ok\nalike\n")) (outcome r)) #t (outcome r))))
         (list "lua" "js" "ts") (run-all (map (fn (l) (list "sh" "-c" (AOT-RUN) l (AOT))) (list "lua" "js" "ts"))))
       (list (Law (quote aot-builds) (last-text err)))))))
