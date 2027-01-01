;; Use minimal's text layout, comparison, allocation headers and decimal parser.
;; Only definitions reachable from the test driver are compiled.
;; Keep the imported ABI apart to control compile time. Small internal
;; checks and layout helpers can inline into these shared operations.
(def JS 1)
(def HEARS 0)
(use "print/linux-live.qc")
(use "js/syntax.qc")
(use "lua/compiler.qc")
(use "js/lib.qc")
(use "js/import/linux.qc")
(use "js/import/runtime.qc")
