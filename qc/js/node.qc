;; CommonJS require is available only while compiling a .cjs entry.
(def (js-cjs-name? (s val))
  (let (n (str-len s)) (and (>= n 4) (str-same (str-part s (- n 4) 4) (str-text ".cjs")))))
(room NODE-CJS-ENABLED 8)
(room NODE-CJS-TOP-REQUIRE 8)
(def (js-node-enabled?) (!= (load8 NODE-CJS-ENABLED 0) 0))
(def (js-node-require-name? (s val)) (and (= (str-len s) 7) (str-same s (str-text "require"))))
(def (js-node-enable) (store8 NODE-CJS-ENABLED 0 1))
(def (js-node-needed?) (or (program-says? "require") (program-says? "eval") (!= (load8 NODE-CJS-TOP-REQUIRE 0) 0)))
(def (js-node-activate) (do (name-said (name-of "require")) (name-asked (name-of "require"))))
;; R-BINDINGS integer keys are OWN-TEXTS row numbers, which start at zero and
;; stop below MOST-OWN-TEXT. Name keys are separately tagged. Keep the private
;; CJS closure in a negative integer slot of this already traced table.
(def NODE-CJS-PRIVATE-KEY -4096)
(closed (js-node-install (f val) (self val) (closure val)) val
  (do (raw-set (loadv ROOTS R-BINDINGS) (int-word NODE-CJS-PRIVATE-KEY) closure) closure))
(closed (js-node-require-function) val
  (integer-get (loadv ROOTS R-BINDINGS) (int-word NODE-CJS-PRIVATE-KEY)))
(closed (js-node-cache (f val) (self val)) val (new-table))
(closed (js-node-require (f val) (self val) (cache val) (spec val)) val
  (let (name (if (str? spec) spec
          (let (e (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "The \"id\" argument must be of type string.")))
            (do (raw-set e (name-of "name") (str-text "NodeRequireTypeError")) (thrown e))))
        e (js-error-object (loadv ROOTS R-ERROR-PROTO)
            (str-join (str-text "Cannot find module '") (str-join name (str-text "'")))))
    (do (raw-set e (name-of "name") (str-text "NodeModuleNotFound")) (thrown e))))
(def (js-path-text (l val) i name) val
  (let (x (lua-pick l i))
    (if (str? x) x
      (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO)
        (str-join (str-text "The \"path\"") (str-join (str-text ".") (str-join (str-text name) (str-text " argument must be of type string")))))))))
;; Collapse empty and dot components, and resolve parent components without going above an absolute root.
(closed (js-path-normalized (s val)) val
  (let (n (str-len s) absolute (and (> n 0) (= (str-byte s 0) '/')) trailing (and (> n 0) (= (str-byte s (- n 1)) '/'))
        parts (fresh-list (+ n 1)))
    (rec scan (i 0 used 0)
      (if (>= i n)
        (let (out (text-buffer))
          (if absolute (append-byte out '/'))
          (rec emit (j 0) (if (< j used) (do (if (and absolute (= j 0)) 0 (and (> j 0) (append-byte out '/'))) (append-all out (list-at parts j)) (emit (+ j 1)))))
          (let (r (text-done out) r (if (and (= (str-len r) 0) (not absolute)) (str-text ".") r))
            (if (and trailing (> (str-len r) 0) (!= (str-byte r (- (str-len r) 1)) '/')) (str-join r (str-text "/")) r)))
        (let (end (rec far (j i) (if (and (< j n) (!= (str-byte s j) '/')) (far (+ j 1)) j))
              part (str-part s i (- end i)) used
              (if (= (str-len part) 0) used
                (says? part ".") used
                (says? part "..")
                  (if (and (> used 0) (not (says? (list-at parts (- used 1)) ".."))) (- used 1)
                    absolute used
                    (do (list-put parts used part) (+ used 1)))
                (do (list-put parts used part) (+ used 1))))
          (scan (+ end 1) used))))))
(apart (js-path-normalize (f val) (l val)) val (js-path-normalized (js-path-text l 1 "normalize")))
(apart (js-path-join (f val) (l val)) val
  (let (out (text-buffer) n (list-count l))
    (rec go (i 1 used 0)
      (if (>= i n) (js-path-normalized (text-done out))
        (let (s (js-path-text l i "join"))
          (if (= (str-len s) 0) (go (+ i 1) used)
            (do (if used (append-byte out '/')) (append-all out s) (go (+ i 1) 1))))))))
(apart (js-path-is-absolute (f val) (l val)) val
  (let (s (js-path-text l 1 "isAbsolute")) (lua-bool (and (> (str-len s) 0) (= (str-byte s 0) '/')))))
(apart (js-path-dirname (f val) (l val)) val
  (let (s (js-path-text l 1 "dirname") n (str-len s)
        end (rec trim (k n) (if (and (> k 1) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        slash (rec find (i (- end 1)) (if (< i 0) i (= (str-byte s i) '/') i (find (- i 1)))))
    (if (< slash 0) (str-text ".") (= slash 0) (str-text "/") (str-part s 0 slash))))
(closed (js-path-base (s val) (suffix val)) val
  (let (n (str-len s)
        end (rec trim (k n) (if (and (> k 0) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        start (rec find (i (- end 1)) (if (< i 0) 0 (= (str-byte s i) '/') (+ i 1) (find (- i 1))))
        base (str-part s start (- end start))
        suffix (if (= suffix 0) (val 0) suffix))
    (if (and suffix (> (str-len suffix) 0) (>= (str-len base) (str-len suffix))
             (str-same (str-part base (- (str-len base) (str-len suffix)) (str-len suffix)) suffix))
      (str-part base 0 (- (str-len base) (str-len suffix))) base)))
(apart (js-path-basename (f val) (l val)) val
  (let (s (js-path-text l 1 "basename") x (lua-pick l 2) suffix (if (= x 0) (val 0) (js-path-text (list-2 (val 0) x) 1 "basename")))
    (js-path-base s suffix)))
(closed (js-path-extension (s val)) val
  (let (base (js-path-base s (val 0)) n (str-len base)
        dot (rec find (i (- n 1)) (if (< i 0) i (= (str-byte base i) '.') i (find (- i 1)))))
    (if (or (< dot 0) (= dot 0) (and (= dot (- n 1)) (str-same base (str-text "..")))) (str-text "")
      (= dot (- n 1)) (str-part base dot 1)
      (str-part base dot (- n dot)))))
(apart (js-path-extname (f val) (l val)) val (js-path-extension (js-path-text l 1 "extname")))
(apart (js-path-parse (f val) (l val)) val
  (let (s (js-path-text l 1 "parse") n (str-len s)
        root (if (and (> n 0) (= (str-byte s 0) '/')) (str-text "/") (str-text ""))
        end (rec trim (k n) (if (and (> k 1) (= (str-byte s (- k 1)) '/')) (trim (- k 1)) k))
        clean (str-part s 0 end)
        slash (rec find (i (- end 1)) (if (< i 0) i (= (str-byte clean i) '/') i (find (- i 1))))
        dir (if (< slash 0) (str-text "") (= slash 0) (str-text "/") (str-part clean 0 slash))
        base (js-path-base s (val 0)) ext (js-path-extension s)
        name (str-part base 0 (- (str-len base) (str-len ext))) out (js-instance (loadv ROOTS R-OBJECT-PROTO) (val 0)))
    (do (raw-set out (name-of "root") root) (raw-set out (name-of "dir") dir)
        (raw-set out (name-of "base") base) (raw-set out (name-of "ext") ext)
        (raw-set out (name-of "name") name) out)))
(apart (js-path-format (f val) (l val)) val
  (let (o (lua-pick l 1))
    (if (not (table? o)) (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "The \"pathObject\" argument must be of type object."))))
    (let (dir (js-read o (name-of "dir"))
          dir (if (js-truth-of dir) dir (js-read o (name-of "root")))
          base (js-read o (name-of "base")))
      (let (base (if (js-truth-of base) base
                   (let (name (js-read o (name-of "name")) ext (js-read o (name-of "ext")))
                     (str-join (if (js-truth-of name) (js-text name 0) (str-text ""))
                               (if (js-truth-of ext) (js-text ext 0) (str-text ""))))))
        (let (b (if (js-truth-of base) (js-text base 0) (str-text "")))
          (if (not (js-truth-of dir)) b
            (let (d (js-text dir 0))
              (if (= dir (js-read o (name-of "root"))) (str-join d b)
                (str-join d (str-join (str-text "/") b))))))))))
