;; What a Lua program that is made into a file of its own starts with. Its functions are in the program's table. Record 0 says at 24 which one is the
;; main function of its text, and at 40 whether it names `load` or `require`: only then the parser and the interpreter come with it.
(use "lua/ops.qc")      ; first: its functions are ops of rows
(use "lua/load.qc")
(def (run-own (l val)) val (do (lua-call-list (main-closure (load8 (functions) 24)) (list-at l 1)) (val TRUE)))
(def (main sp) (do (lua-start) (if (load8 (functions) 40) (loaders)) (lua-main sp 0 run-own)))
