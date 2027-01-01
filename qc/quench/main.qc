;; One program for all languages. The file that is given says which it is, so a run reads only what is its own.
(either JS 0 1)
(use "js/syntax.qc")
(use "lua/compiler.qc")
(use "js/lib.qc")
;; That file is the first word that is no command and belongs to none.
(def (ends-in-js? p) (rec go (p p) (if (= (load1 p 0) 0) 0 (and (= (load1 p 0) '.') (= (load1 p 1) 'j') (= (load1 p 2) 's') (= (load1 p 3) 0)) 1 (go (+ p 1)))))
(def (main args)
  (let (js (rec go (i 1)
        (if (>= i (load8 args 0)) 0
          (let (w (load8 args (* 8 (+ i 1))))
            (if (or (command? w "--costs") (command? w "--blocks")) (go (+ i 2))
              (or (command? w "aot") (command? w "--no-jit")) (go (+ i 1)) (ends-in-js? w))))))
    (if js (other (quench args)) (quench args))))
