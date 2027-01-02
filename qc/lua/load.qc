;; LUA FROM TEXT while the program runs: `load`, `require` and the file that quench is started with.
(first "lua/steps.qc")
(use "lua/numbers.qc")
;; All decoded tokens fit in the source suffix starting at the first one.
;; Release that scratch space even when a syntax error unwinds the parser.
(rare (chunk-once reader (source val)) val
  (let (r (catch reader source) p (load8 DECODED 0))
    (if p (do (sys 11 p (load8 DECODED 8)) (store8 DECODED 0 0))) (if (= r 0) (val (throw 0)) r)))   ; it is for the run only
;; A file may begin with a mark of its letters, and with a line for the system.
(def (parse-file (source val)) val
  (let (p (load8 source 0) n (load8 source 8) k (if JS (js-hashbang p n) (* 3 (and (>= n 3) (= (& (load4 p 0) 0xffffff) 0xbfbbef))))
        k (if (and (not JS) (< k n) (= (load1 (+ p k) 0) '#')) (rec go (k k) (if (or (= k n) (= (load1 (+ p k) 0) 10)) k (go (+ k 1)))) k)
        k (if (and (< (+ k 1) n) (= (load1 (+ p k) 0) 10) (= (load1 (+ p k) 1) BINARY)) (+ k 1) k) bad (bad-mode (if (< k n) (load1 (+ p k) 0) 0) (loadv source 16)))
    (if (!= bad 0) (thrown bad) (int-word (parse-any (+ p k) (- n k))))))
(def BINARY 27)        ; what is no text but was made by `string.dump` begins with it
(def (parse-any p n)
  (let (binary (and n (= (load1 p 0) BINARY)))
    (if (not JS) (do (store8 ASKED-FN 0 0) (store8 STRIPS 0 0)))
    (if (and (not JS) binary) (parse-dumped p n) (let (entry (parse p n)) (do (if (and JS (js-node-enabled?) (js-node-needed?)) (js-node-activate)) (if JS (if (not HEARS) (library-said))) entry)))))
(def WHOLE-SOURCE (<< 1 16))   ; reading so long a text uses up memory as it comes (on/linux.qc)
;; Return the entry number, or what the system says, which is not above zero, if the file could not be read. MODE says what may be in it. Release the mapping even on a syntax error.
;; All that comes out of a pipe, whose length nobody knows before. Writes where it is and how much room it has to AT, gives its length or the error.
(closed (piped fd at)
  (rec go (p (map-room WHOLE-SOURCE) room WHOLE-SOURCE got 0)
    (let (n (sys 0 fd (+ p got) (- room got 8)))
      (if (<= n 0) (do (store8 at 0 (int p)) (store8 at 8 room) (if (< n 0) n got))
        (< (+ got n 8) room) (go p room (+ got n))
        (let (q (map-room (* 2 room))) (do (copy q p (+ got n)) (sys 11 p room) (go q (* 2 room) (+ got n))))))))
(def (stdin-or (name val)) val (if (= name 0) (str-text "/dev/stdin") name))
(room SOURCE-OPEN 8)   ; the file that quench was started with, which has been looked at and is open, or 0
(closed (file-parsed (name val) (mode val))
  (let (open (load8 SOURCE-OPEN 0) fd (if open open (sys 2 (+ (int (path-of (stdin-or name))) BYTES) 0 0)))
    (store8 SOURCE-OPEN 0 0)
    (if (< fd 0) fd
      (let (size (sys 8 fd 0 2) buf (fresh 4112) pipe (if (< size 0) (piped fd buf)) n (if (>= size 0) size (< pipe 0) pipe (- (load8 buf 8) 8)) small (and (>= size 0) (<= n 4096))
            got (if (< size 0) pipe (and small (> n 0)) (do (sys 8 fd 0 0) (sys 0 fd buf n)) n)
            p (if small (int buf) (< size 0) (load8 buf 0) (sys 9 0 (+ n 8) 1 2 fd 0)) source (fresh 24))
        (sys 3 fd)
        (if (< (min got p) 0) (min got p)
          (do
            (if small (store8 (+ buf got) 0 0) (> n WHOLE-SOURCE) (small-pieces 0))
            (store8 ROOTS R-CHUNK (if (= name 0) (str-text "=stdin") (str-join (str-text "@") name))) (store8 source 0 p) (store8 source 8 got) (store8 source 16 mode)
            (let (r (do (if JS (store8 TEXT-KEPT 0 0)) (read-chunk parse-file (val source))))
              ;; The code that read it goes back too. To ask for that costs 9 us, more than a small file takes to read, and up to 180 KB are held without it.
              (if (not small) (do (if (not (and JS (load8 TEXT-KEPT 0))) (sys 11 p (+ n 8))) (code-away)))
              (its-pages-away)
              (if (int? r) (int48 r) (throw r)))))))))
(def (chunk-of (s val)) val (list-1 (main-closure (parse-any (+ (int s) BYTES) (str-len s)))))
(def (string-name (s val)) val
  (let (n (str-len s) line (rec go (i 0) (if (or (= i n) (= (str-byte s i) 10)) i (go (+ i 1)))) most (if (< line n) 42 45))
    (str-join (str-join (str-text "[string \"") (if (and (= line n) (<= n most)) s (str-join (str-part s 0 (if (< line most) line most)) (str-text "...")))) (str-text "\"]"))))
(def LOCAL-TEXT 256)
;; May what begins with byte C be loaded? Nil, or why not.
(rare (bad-mode c (mode val)) val
  (let (binary (= c BINARY) mode (if (= mode 0) (str-text "bt") mode))
    (if (rec has (i 0) (and (< i (str-len mode)) (or (= (str-byte mode i) (if binary 'b' 't')) (has (+ i 1))))) (val 0)
      (str-join (str-text (if binary "attempt to load a binary chunk (mode is '" "attempt to load a text chunk (mode is '")) (str-join mode (str-text "')"))))))
(closed (read-text (s val) (name val)) val
  ;; Parsing needs a stable address. Copy moving strings into the frame if they fit.
  ;; Release larger copies even when a syntax error unwinds the parser.
  (let (s (bytes-written s 1) n (if (lasts? s) 0 (size-of s)) big (> n LOCAL-TEXT)
        text (if n (let (p (if big (map-room n) (fresh LOCAL-TEXT))) (copy8 p (int s) (>> n 3)) (val p)) s)
        r (do (store8 ROOTS R-CHUNK name) (if JS (store8 TEXT-KEPT 0 0)) (read-chunk chunk-of text)))
    (if (and big (not (and JS (load8 TEXT-KEPT 0)))) (sys 11 (int text) n)) r))
(apart (lib-load (f val) (l val)) val
  (let (a (lua-pick l 0) name (lua-pick l 1) mode (lua-pick l 2) s (if (lua-function? a) (catch pieces a) (or (str? a) (number? a)) (text-of a) (bad-argument 1 "load" a "function"))
        bad (if (str? s) (bad-mode (byte-or-0 s 0) (if (= mode 0) mode (need-text 3 "load" mode))) (list-at s 1)))
    (if (or (not (str? s)) (!= bad 0)) (list-2 (val 0) bad)
      (in-env (read-text s (if (!= name 0) (need-text 2 "load" name) (lua-function? a) (str-text "=(load)") s)) l 3))))
(def NAME-SHOWN 59)
(rare (chunk-name (s val)) val
  (let (n (- (str-len s) 1))
    (case (byte-or-0 s 0) '=' (str-part s 1 (min n NAME-SHOWN))
      '@' (if (<= n NAME-SHOWN) (str-part s 1 n) (str-join (str-text "...") (str-part s (- (+ n 4) NAME-SHOWN) (- NAME-SHOWN 3))))
      (string-name s))))
(def (pieces (f val)) val
  (rec go (out (text-buffer)) (let (s (lua-one-0 f)) (if (or (= s 0) (and (str? s) (= (str-len s) 0))) (text-done out) (str? s) (go (append-all out s)) (fails "reader function must return a string")))))
;; Has a text been given something else than a table for its globals?
(room ANY-GLOBALS 8)
;; the function in the list r, with other globals if l gives them at place K, nil too; or the error in it
(rare (in-env (r val) (l val) k) val
  (if (= (list-count r) 1) (let (env (lua-pick l k)) (do (if (> (list-count l) k) (do (if (not (table? env)) (store8 ANY-GLOBALS 0 1)) (if (or (not (telling?)) (held-at (list-at r 0) 1)) (hold! (list-at r 0) 16 env)))) r)) (do (store8 (address r) 16 0) r)))
;; L: its name, and what may be in it
(rare (file-main (l val)) val
  (let (name (list-at l 0) entry (file-parsed name (list-at l 1)))
    (if (> entry 0) (list-1 (main-closure entry)) (thrown (str-join (str-text "cannot open ") (str-join (stdin-or name) (str-join (str-text ": ") (error-text (- 0 entry)))))))))
;; Without a name it is what comes in.
(def (file-name who (a val)) val (if (= a 0) a (need-text 1 who a)))
(apart (lib-loadfile (f val) (l val)) val (let (name (file-name "loadfile" (lua-pick l 0))) (do (only-at-run) (in-env (catch file-main (list-2 name (let (mode (lua-pick l 1)) (if (= mode 0) mode (need-text 2 "loadfile" mode))))) l 2))))
(apart (lib-dofile (f val) (a val)) val (do (only-at-run) (lua-call-0 (lua-first (file-main (list-2 (file-name "dofile" a) (val 0)))))))
;; The program's own function is entered once. Only what may compile a loop in it still asks for its rows; nobody else finds any.
(def (run-once f)
  (let (rows (fn-rows f)) (do (steps-made f ONCE 0) (if (and (keeps-rows) (= (& (step-word f) -2) (int rows))) (store4 f 32 (- (load4 f 32) (count-word f)))))))
;; Nothing can be proven of a text that tells, so nothing of it is done before it runs: the finished program is one that loads it.
(rare (carried-text)
  (let (s (str-join (str-text "return load(") (str-join (in-quotes 1 (loadv (told-of-text 1) D-TEXT)) (str-join (letter ',') (str-join (in-quotes 1 (loadv ROOTS R-CHUNK)) (str-text ")(...)"))))))
    (do (store8 ROOTS R-TOLD (val 0)) (store8 REMARKS 0 0) (store8 REMARKS 8 0) (int48 (read-chunk text-parsed s)))))
(def (text-parsed (s val)) val (int-word (parse-any (+ (int s) BYTES) (str-len s))))
;; What a run of JavaScript is told of its file: a script that comes before it, or 0, and whether it is a module, however it is called.
(room FILE-BEFORE 8) (room FILE-IS-MODULE 8)
(def (file-told before module) (do (store8 FILE-BEFORE 0 before) (store8 FILE-IS-MODULE 0 module)))
(rare (before-file) (let (open (load8 SOURCE-OPEN 0))
  (if open (do (sys 3 open) (store8 SOURCE-OPEN 0 0)))
  (if (load8 FILE-BEFORE 0) (let (name (c-text (load8 FILE-BEFORE 0)) entry (file-parsed name (val 0))) (if (<= entry 0) (complain (str-join (str-text "cannot open ") name)) (do (lua-call-0 (main-closure entry)) 0))))))
;; A module is read and run by `import` (js/library.qc). A finished program has the texts of all that it names: one that is kept has read them before.
(rare (module-text before (name val) (after val)) (text-entry (str-join (str-text before) (str-join name after))))
(rare (text-entry (s val)) (let (r (read-chunk text-parsed s)) (if (int? r) (int48 r) (throw r))))
(rare (module-parsed (name val))
  (store8 ROOTS R-CHUNK (str-join (str-text "@") name))
  (let (ready "import.ready('" goes "import('file://")
    (if (ahead?)
      (let (within (js-own-text-on 1) r (text-entry (js-bundle-module name)))
        (js-own-text-on within) r)
      (load8 KEPT-IN 0) (do (lua-call-0 (main-closure (module-text ready name (str-text "')")))) (module-text goes name (str-text "')")))
      (module-text ready name (str-join (str-text "');") (str-join (str-text goes) (str-join name (str-text "')"))))))))
;; A program that is kept names the modules of WebAssembly that it reads in texts of its own: each file there is that ends so is read, and its functions get their code, before
;; the program begins (`import.ready`, js/library.qc). Who reads something else later, or the same once more, does it as ever.
(rare (modules-ready p end)
  (if (< p end)
    (let (n (if (= (kind-of (val p)) K-STR) (str-len (val p)) 0) last (+ p BYTES n))
      (if (and (> n 5) (< n 4096) (<= last end) (= (load4 last -4) 0x6d736177) (= (load1 last -5) '.'))
        (do (lua-call-0 (main-closure (text-entry (str-join (str-text "import.ready(") (str-join (in-quotes 1 (val p)) (str-text ")")))))) 0))
      (modules-ready (+ p 8) end))
    (collect 0)))
(closed (run-file (l val)) val
  (let (name (integer-get (loadv ROOTS R-ARG) (int-word 0)) module (if JS (load8 FILE-IS-MODULE 0) 0)
        entry (do (if (and JS (js-cjs-name? name)) (js-node-enable)) (if (and JS (or module (load8 FILE-BEFORE 0))) (before-file)) (if module (module-parsed name) (file-parsed name (val 0)))))
    (if (<= entry 0) (complain (str-join (str-text "cannot open ") name))
      (ahead?) (do (build-app (if (telling?) (carried-text) entry)) (val TRUE))
      (do (if (not JS) (raw-set (loadv ROOTS R-ARG) (int-word -1) (c-text (load8 (load8 STACK-TOP 0) 8)))) (run-once (fn entry)) (if (not JS) (listens)) (if (load8 KEPT-IN 0) (do (store8 ROOTS R-MAIN (main-closure entry)) (if JS (modules-ready (load8 FIRST-LUA 8) (take 0)) (collect 0)) (turns-away) (program-kept (load8 KEPT-IN 0))) (lua-call-list (main-closure entry) l)) (val TRUE)))))
