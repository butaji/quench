;; LUA FROM TEXT while the program runs: `load`, `require` and the file that quench is started with.
(use "lua/lib.qc")
(use "lua/parse.qc")
(use "lua/steps.qc")
(def (parse-file (source val)) val (int-word (parse (load8 source 0) (load8 source 8))))
;; Return the entry number or zero if the file could not be opened. Release the mapping even on a syntax error.
(def (file-parsed (name val))
  (let (fd (sys 2 (+ (int (str-join name (str-text "\0"))) BYTES) 0 0))
    (if (< fd 0) 0
      (let (n (sys 8 fd 0 2) p (if (< n 0) -1 (sys 9 0 (+ n 8) 1 2 fd 0)))
        (sys 3 fd)
        (if (< p 0) 0
          (let (source (fresh 16))
            (store8 ROOTS R-CHUNK name) (store8 source 0 p) (store8 source 8 n)
            (let (r (catch parse-file (val source)))
              (sys 11 p (+ n 8))
              (if (int? r) (int48 r) (throw r)))))))))
(def (chunk-of (s val)) val
  (store8 ROOTS R-CHUNK (string-name s))
  (list-1 (main-closure (parse (+ (int s) BYTES) (str-len s)))))
(def (string-name (s val)) val
  (let (n (str-len s) line (rec go (i 0) (if (or (= i n) (= (str-byte s i) 10)) i (go (+ i 1)))) most (if (< line n) 42 45))
    (str-join (str-join (str-text "[string \"") (if (and (= line n) (<= n most)) s (str-join (str-part s 0 (if (< line most) line most)) (str-text "...")))) (str-text "\"]"))))
(def LOCAL-TEXT 256)
(closed (lib-load (f val) (s val)) val
  ;; Parsing needs a stable address. Copy moving strings into the frame if they fit.
  ;; Release larger copies even when a syntax error unwinds the parser.
  (let (s (need-text 1 "load" s) n (if (lasts? s) 0 (size-of s)) big (> n LOCAL-TEXT)
        text (if n (let (p (if big (map-room n) (fresh LOCAL-TEXT))) (copy8 p (int s) (>> n 3)) (val p)) s)
        r (catch chunk-of text))
    (if big (sys 11 (int text) n))
    (if (= (list-count r) 1) r (do (store8 (address r) 16 0) r))))
(closed (lib-require (f val) (a val)) val
  (let (name (need-text 1 "require" a) loaded (loadv ROOTS R-LOADED) known (field-get loaded name))
    (if (!= known 0) known
      (let (entry (file-parsed (str-join name (str-text ".lua"))))
        (if (not entry)
          (fail (str-join (str-text "module '") (str-join name (str-text "' not found"))))
          (let (v (lua-one-1 (main-closure entry) name) v (if (= v 0) (field-get loaded name) v) v (if (= v 0) (val TRUE) v))
            (do (raw-set loaded name v) v)))))))

(def (loaders) (let (g (loadv ROOTS R-GLOBALS)) (do (lib g "load" lib-load 0) (lib g "require" lib-require 0) 0)))
(closed (run-file (l val)) val
  (let (name (list-at l 0) entry (file-parsed name))
    (if (not entry) (fail (str-join (str-text "cannot open ") name))
      (load8 OUTPUT 0) (do (build-app entry) (val TRUE))
      (do (lua-call-list (main-closure entry) (list-at l 1)) (val TRUE)))))
