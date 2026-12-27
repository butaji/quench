;; LUA FROM TEXT while the program runs: `load`, `require` and the file that quench is started with.
(use "lua/lib.qc")
(use "lua/parse.qc")
;; What is done with the number of each function from FIRST on before it runs: 0 nothing.
(room FIRST-OF-ALL 8)
(def (prepared first) (let (end (made) to (load8 FIRST-OF-ALL 0)) (if (= to 0) 0 (rec go (n first) (if (< n end) (do (call to n) (go (+ n 1))) 0)))))
(def (chunk p n (name val)) val (do (store8 ROOTS R-CHUNK name) (let (first (made) f (parse p n)) (do (prepared first) (main-closure f)))))
(def (chunk-of (l val)) val
  (let (s (list-at l 0) n (str-len s) p (map-room (+ n 8)))
    (do (copy-bytes (+ (int s) BYTES) p n) (let (c (chunk p n (lua-pick l 1))) (do (sys 11 p (+ n 8)) (list-1 c))))))
(def (string-name (s val)) val
  (let (n (str-len s) line (rec go (i 0) (if (or (= i n) (= (str-byte s i) 10)) i (go (+ i 1)))) most (if (< line n) 42 45))
    (str-join (str-join (str-text "[string \"") (if (and (= line n) (<= n most)) s (str-join (str-part s 0 (if (< line most) line most)) (str-text "...")))) (str-text "\"]"))))
(def (lib-load (f val) (s val)) val
  (let (r (catch chunk-of (list-2 (need-text 1 "load" s) (string-name s))))
    (if (= (list-count r) 1) r (do (store8 (address r) 16 0) r))))
(def (lib-require (f val) (a val)) val
  (let (name (need-text 1 "require" a) loaded (loadv ROOTS R-LOADED) known (raw-get loaded name))
    (if (!= known 0) known
      (not (file-read (str-join (str-join name (str-text ".lua")) (str-text "\0"))))
        (fail (str-join (str-text "module '") (str-join name (str-text "' not found"))))
      (let (v (lua-one-1 (chunk (load8 FILE 0) (load8 FILE 8) (str-join name (str-text ".lua"))) name) v (if (= v 0) (raw-get loaded name) v) v (if (= v 0) (val TRUE) v))
        (do (raw-set loaded name v) v)))))

(def (loaders) (let (g (loadv ROOTS R-GLOBALS)) (do (reserved-start) (lib g "load" lib-load 0) (lib g "require" lib-require 0) 0)))
(def (run-file (l val)) val
  (let (name (list-at l 0))
    (if (not (file-read (str-join name (str-text "\0")))) (fail (str-join (str-text "cannot open ") name))
      (do (lua-call-list (chunk (load8 FILE 0) (load8 FILE 8) name) (list-at l 1)) (val TRUE)))))
