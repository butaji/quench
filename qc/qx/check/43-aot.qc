(define (AOT-RUN) (-> () sym)
  "l=$0; case \"$1\" in /*) q=$1;; *) q=$PWD/$1;; esac; T=$(mktemp -d) && cp -r \"tests/aot.$l\" tests/aot-parts \
   \"$T/\" && cd \"$T\" && \"$q\" aot \"aot.$l\" \"$l.out\" && \"./$l.out\" x.lua 'two words' > aot && \"$q\" \
   \"aot.$l\" x.lua 'two words' > jit && \"$q\" --no-jit \"aot.$l\" x.lua 'two words' > plain && cat aot && cmp aot \
   jit && cmp aot plain && echo alike; r=$?; rm -rf \"$T\"; exit $r")
(define (with-dev label check) (-> (sym (-> (sym) (seq Law))) (seq Law))
  (with-built (quote ()) "target/quench-dev" label check))
(define (with-built more exe label check) (-> ((seq sym) sym sym (-> (sym) (seq Law))) (seq Law))
  (let ((r (run-one (app (list (qx) "build-dev") more))))
    (if (ran? r) (check exe) (list (Law label (cat (list (outcome r) " " (last-text (err-of r)))))))))
(define (three-ways-laws) (-> () (seq Law))
  (with-built (list "aot") "target/quench-aot" (quote aot-builds)
    (fn (dev)
      (map2
        (fn (l r)
          (Law (%symcat "one-program-three-ways-" l)
            (if (passes? (cat (list "aot " l " ok\nalike\n")) (outcome r)) #t (outcome r))))
        (list "lua" "js" "ts") (run-all (map (fn (l) (list "sh" "-c" (AOT-RUN) l dev)) (list "lua" "js" "ts")))))))
