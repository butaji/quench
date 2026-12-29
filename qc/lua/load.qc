;; LUA FROM TEXT while the program runs: `load`, `require` and the file that quench is started with.
(use "lua/system.qc")
(use "lua/parse.qc")
(use "lua/steps.qc")
;; All decoded tokens fit in the source suffix starting at the first one.
;; Release that scratch space even when a syntax error unwinds the parser.
(def (read-chunk reader (source val)) val
  (let (r (catch reader source) p (load8 DECODED 0))
    (if p (do (sys 11 p (load8 DECODED 8)) (store8 DECODED 0 0))) r))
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
            (let (r (read-chunk parse-file (val source)))
              (sys 11 p (+ n 8))
              (if (int? r) (int48 r) (throw r)))))))))
(def (chunk-of (s val)) val (list-1 (main-closure (parse (+ (int s) BYTES) (str-len s)))))
(def (string-name (s val)) val
  (let (n (str-len s) line (rec go (i 0) (if (or (= i n) (= (str-byte s i) 10)) i (go (+ i 1)))) most (if (< line n) 42 45))
    (str-join (str-join (str-text "[string \"") (if (and (= line n) (<= n most)) s (str-join (str-part s 0 (if (< line most) line most)) (str-text "...")))) (str-text "\"]"))))
(def LOCAL-TEXT 256)
(closed (lib-load (f val) (a val) (name val) (mode val) (env val)) val
  ;; Parsing needs a stable address. Copy moving strings into the frame if they fit.
  ;; Release larger copies even when a syntax error unwinds the parser.
  (let (s (if (lua-function? a) (pieces a) (need-text 1 "load" a)) n (if (lasts? s) 0 (size-of s)) big (> n LOCAL-TEXT)
        name (if (!= name 0) (chunk-name (need-text 2 "load" name)) (lua-function? a) (str-text "=(load)") (string-name s))
        text (if n (let (p (if big (map-room n) (fresh LOCAL-TEXT))) (copy8 p (int s) (>> n 3)) (val p)) s)
        r (do (store8 ROOTS R-CHUNK name) (read-chunk chunk-of text)))
    (if big (sys 11 (int text) n))
    (in-env r env)))
(def (chunk-name (s val)) val (case (byte-or-0 s 0) ('=' '@') (str-part s 1 (- (str-len s) 1)) (string-name s)))
(def (pieces (f val)) val
  (rec go (out (text-buffer)) (let (s (lua-one-0 f)) (if (or (= s 0) (and (str? s) (= (str-len s) 0))) (text-done out) (str? s) (go (append-all out s)) (fails "reader function must return a string")))))
;; the function in the list r, with other globals if env isn't nil; or the error in it
(def (in-env (r val) (env val)) val
  (if (= (list-count r) 1) (do (if (!= env 0) (store8 (list-at r 0) 16 env)) r) (do (store8 (address r) 16 0) r)))
(def (file-main (name val)) val (let (entry (file-parsed name)) (if entry (list-1 (main-closure entry)) (says "cannot open " name ""))))
(closed (lib-loadfile (f val) (a val) (mode val) (env val)) val (let (name (need-text 1 "loadfile" a)) (do (only-at-run) (in-env (catch file-main name) env))))
(closed (lib-dofile (f val) (a val)) val (do (only-at-run) (lua-call-0 (lua-first (file-main (need-text 1 "dofile" a))))))
;; f has the table `package` behind its number.
(closed (lib-require (f val) (a val)) val
  (let (name (need-text 1 "require" a) loaded (loadv ROOTS R-LOADED) known (field-get loaded name))
    (if (!= known 0) known
      (let (package (loadv f 16) before (field-get package (str-text "preload")) ready (if (table? before) (field-get before name) (val 0)) path (field-get package (str-text "path")))
        (if (!= ready 0) (required name (lua-one-2 ready name (str-text ":preload:")))
          (rec go (i 0)
            (if (or (not (str? path)) (>= i (str-len path))) (fail (str-join (str-text "module '") (str-join name (str-text "' not found"))))
              (let (end (rec far (e i) (if (and (< e (str-len path)) (!= (str-byte path e) ';')) (far (+ e 1)) e)) file (place-named path i end name) entry (file-parsed file))
                (if entry (required name (lua-one-2 (main-closure entry) name file)) (go (+ end 1)))))))))))
(def (required (name val) (v val)) val
  (let (loaded (loadv ROOTS R-LOADED) v (if (= v 0) (field-get loaded name) v) v (if (= v 0) (val TRUE) v)) (do (raw-set loaded name v) v)))
;; path from i to end, with the name for each ?; a dot in it is a border between folders
(def (place-named (path val) i end (name val)) val
  (let (i (if (and (= (byte-or-0 path i) '.') (= (byte-or-0 path (+ i 1)) '/')) (+ i 2) i))
    (rec go (i i out (text-buffer))
      (if (>= i end) (text-done out)
        (!= (str-byte path i) '?') (go (+ i 1) (append-text out path i 1))
        (go (+ i 1) (rec put (k 0 out out) (if (= k (str-len name)) out (put (+ k 1) (if (= (str-byte name k) '.') (append-all out (letter '/')) (append-text out name k 1))))))))))

(def (loaders)
  (let (g (loadv ROOTS R-GLOBALS)) (do (lib g "load" lib-load 0) (lib g "loadfile" lib-loadfile 0) (lib g "dofile" lib-dofile 0) (lib-with g "require" lib-require 0 (field-get (loadv ROOTS R-LOADED) (str-text "package"))) 0)))
(closed (run-file (l val)) val
  (let (name (list-at l 0) entry (file-parsed name))
    (if (not entry) (fail (str-join (str-text "cannot open ") name))
      (load8 OUTPUT 0) (do (build-app entry) (val TRUE))
      (do (lua-call-list (main-closure entry) (list-at l 1)) (val TRUE)))))
