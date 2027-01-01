;; LUA FROM TEXT while the program runs: `load`, `require` and the file that quench is started with.
(first "lua/steps.qc")
;; All decoded tokens fit in the source suffix starting at the first one.
;; Release that scratch space even when a syntax error unwinds the parser.
(rare (read-chunk reader (source val)) val
  (let (r (catch reader source) p (load8 DECODED 0))
    (if p (do (sys 11 p (load8 DECODED 8)) (store8 DECODED 0 0))) r))
(def (parse-file (source val)) val (int-word (parse (load8 source 0) (load8 source 8))))
;; Return the entry number or zero if the file could not be opened. Release the mapping even on a syntax error.
(closed (file-parsed (name val))
  (let (fd (sys 2 (+ (int (path-of name)) BYTES) 0 0))
    (if (< fd 0) 0
      (let (n (sys 8 fd 0 2))
        (if (< n 0) (do (sys 3 fd) 0)
          (if (<= n 4096)
            (let (buf (fresh 4112) got (if (> n 0) (do (sys 8 fd 0 0) (sys 0 fd buf n)) 0))
              (sys 3 fd)
              (if (< got 0) 0
                (let (source (fresh 16))
                  (store8 (+ buf got) 0 0)
                  (store8 ROOTS R-CHUNK name) (store8 source 0 buf) (store8 source 8 got)
                  (let (r (read-chunk parse-file (val source)))
                    (code-away)
                    (if (int? r) (int48 r) (throw r))))))
            (let (p (sys 9 0 (+ n 8) 1 2 fd 0))
              (sys 3 fd)
              (if (< p 0) 0
                (let (source (fresh 16))
                  (store8 ROOTS R-CHUNK name) (store8 source 0 p) (store8 source 8 n)
                  (let (r (read-chunk parse-file (val source)))
                    (sys 11 p (+ n 8))
                    (code-away)
                    (if (int? r) (int48 r) (throw r))))))))))))
(def (chunk-of (s val)) val (list-1 (main-closure (parse (+ (int s) BYTES) (str-len s)))))
(def (string-name (s val)) val
  (let (n (str-len s) line (rec go (i 0) (if (or (= i n) (= (str-byte s i) 10)) i (go (+ i 1)))) most (if (< line n) 42 45))
    (str-join (str-join (str-text "[string \"") (if (and (= line n) (<= n most)) s (str-join (str-part s 0 (if (< line most) line most)) (str-text "...")))) (str-text "\"]"))))
(def LOCAL-TEXT 256)
;; Programs come as text. What begins as Lua's own binary form does is none that could be read here.
(rare (bad-mode (s val) (mode val)) val
  (let (binary (= (byte-or-0 s 0) 27) mode (if (= mode 0) (str-text "bt") mode))
    (if (rec has (i 0) (and (< i (str-len mode)) (or (= (str-byte mode i) (if binary 'b' 't')) (has (+ i 1))))) (if binary (str-text "bad binary format (truncated chunk)") (val 0))
      (str-join (str-text (if binary "attempt to load a binary chunk (mode is '" "attempt to load a text chunk (mode is '")) (str-join mode (str-text "')"))))))
(apart (lib-load (f val) (l val)) val
  ;; Parsing needs a stable address. Copy moving strings into the frame if they fit.
  ;; Release larger copies even when a syntax error unwinds the parser.
  (let (a (lua-pick l 0) name (lua-pick l 1) mode (lua-pick l 2) s (if (lua-function? a) (catch pieces a) (or (str? a) (number? a)) (text-of a) (bad-argument 1 "load" a "function"))
        bad (if (str? s) (bad-mode s (if (= mode 0) mode (need-text 3 "load" mode))) (list-at s 1)))
    (if (or (not (str? s)) (!= bad 0)) (list-2 (val 0) bad)
      (let (n (if (lasts? s) 0 (size-of s)) big (> n LOCAL-TEXT)
            name (if (!= name 0) (chunk-name (need-text 2 "load" name)) (lua-function? a) (str-text "=(load)") (string-name s))
            text (if n (let (p (if big (map-room n) (fresh LOCAL-TEXT))) (copy8 p (int s) (>> n 3)) (val p)) s)
            r (do (store8 ROOTS R-CHUNK name) (read-chunk chunk-of text)))
        (if big (sys 11 (int text) n))
        (in-env r l 3)))))
(rare (chunk-name (s val)) val (case (byte-or-0 s 0) ('=' '@') (str-part s 1 (- (str-len s) 1)) (string-name s)))
(def (pieces (f val)) val
  (rec go (out (text-buffer)) (let (s (lua-one-0 f)) (if (or (= s 0) (and (str? s) (= (str-len s) 0))) (text-done out) (str? s) (go (append-all out s)) (fails "reader function must return a string")))))
;; Has a text been given something else than a table for its globals?
(room ANY-GLOBALS 8)
;; the function in the list r, with other globals if l gives them at place K, nil too; or the error in it
(rare (in-env (r val) (l val) k) val
  (if (= (list-count r) 1) (let (env (lua-pick l k)) (do (if (> (list-count l) k) (do (if (not (table? env)) (store8 ANY-GLOBALS 0 1)) (store8 (list-at r 0) 16 env))) r)) (do (store8 (address r) 16 0) r)))
(rare (file-main (name val)) val (let (entry (file-parsed name)) (if entry (list-1 (main-closure entry)) (says "cannot open " name ""))))
(apart (lib-loadfile (f val) (l val)) val (let (name (need-text 1 "loadfile" (lua-pick l 0))) (do (only-at-run) (in-env (catch file-main name) l 2))))
(apart (lib-dofile (f val) (a val)) val (do (only-at-run) (lua-call-0 (lua-first (file-main (need-text 1 "dofile" a))))))
;; The program's own function is entered once. Only what may compile a loop in it still asks for its rows; nobody else finds any.
(def (run-once f)
  (if (not (and (keeps-rows) (= (step-word f) 1)))
    (do (steps-made f ONCE 0) (if (keeps-rows) (store4 f 32 (- (load4 f 32) (fn-count f)))))))
(closed (run-file (l val)) val
  (let (name (integer-get (loadv ROOTS R-ARG) (int-word 0)) entry (file-parsed name))
    (if (not entry) (fail (str-join (str-text "cannot open ") name))
      (ahead?) (do (build-app entry) (val TRUE))
      (do (run-once (fn entry)) (lua-call-list (main-closure entry) l) (val TRUE)))))
