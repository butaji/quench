;; One program for all languages. The file that is given says which it is, so a run reads only what is its own.
(either JS 0 1)
(use "js/syntax.qc")
(use "lua/compiler.qc")
(use "js/lib.qc")
(def (js-name? p)
  (rec go (q p dot p)
    (if (load1 q 0) (go (+ q 1) (if (= (load1 q 0) '.') q dot)) (do (s POS dot) (s END q) (and (int (js:file)) (= (g POS) q))))))
;; That file is the first word that is no command and belongs to none.
(def (main args)
  (if (rec go (i 1)
        (if (>= i (load8 args 0)) 0
          (let (w (load8 args (* 8 (+ i 1))))
            (if (or (command? w "--costs") (command? w "--blocks")) (go (+ i 2))
              (or (command? w "aot") (command? w "--no-jit")) (go (+ i 1))
              (js-name? w)))))
    (other (quench args)) (quench args)))
