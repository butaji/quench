;; One program for all languages. The file that is given says which it is, so a run reads only what is its own.
(either JS 0 1)
(def HEARS 0)
(use "js/syntax.qc")
(use "lua/compiler.qc")
(use "js/lib.qc")
;; That file is the first word that is no command and belongs to none.
(def (main args)
  (let (sp (cost-args args) argc (load8 sp 0) cmd (if (> argc 1) (load8 sp 16) (usage))
        aot (command? cmd "aot") no-jit (command? cmd "--no-jit") at (if (or aot no-jit) 2 1))
    (if (or (>= at argc) (and aot (!= argc 4))) (usage))
    (let (js (js-name? (load8 sp (* 8 (+ at 1)))))
      (if js (other (quench sp aot no-jit at)) (quench sp aot no-jit at)))))
