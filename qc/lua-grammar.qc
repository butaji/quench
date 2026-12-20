; lua-grammar.qc: Lua 5.4's grammar over parse.qc's cursor: statements (recursive descent), and
; expressions (precedence climbing over the operator table below). The tree's shapes are those
; the Lua compiler and lua-interp read (see src/lua/mod.rs's table, kept as the spec): a node
; {tag, line, kid...}. The entry is (lua-parse src chunkname): the chunk's tree, or the error
; Lua's message, raised. The chunk node's last kids are its facts: the names assigned, whether
; it has a goto, and the names declared.

; The parser's state: the nesting depth, whether `...` is allowed, and the chunk's facts.
(define PS-DEPTH 0)
(define PS-VARARG #t)
(define PS-ASSIGNED (table))
(define PS-DECLARED (table))
(define PS-GOTOS #f)

; Lua's LUAI_MAXCCALLS: how deep statements and expressions may nest.
(define PS-MAX-DEPTH 200)

(define (ps-enter!)
  (set! PS-DEPTH (+ PS-DEPTH 1))
  (if (> PS-DEPTH PS-MAX-DEPTH) (fail "C stack overflow") #f))
(define (ps-leave!) (set! PS-DEPTH (- PS-DEPTH 1)))

(define (ps-tag? n t) (= (get n 1) t))

; Records `name` as declared: a local, a parameter or a loop variable.
(define (ps-declare! name) (ps-add! PS-DECLARED name))

; Records target t's name when it is a name.
(define (ps-assign! t)
  (if (ps-tag? t "name") (ps-add! PS-ASSIGNED (get t 3)) #f))

(define (ps-target! t)
  (if (or (ps-tag? t "name") (ps-tag? t "index")) t (ps-error "syntax error")))

(define (ps-block-follows?)
  (or (= TK "else") (= TK "elseif") (= TK "end") (= TK "<eof>") (= TK "until")))

; The chunk: its block, then the facts the parse gathered.
(define (lua-chunk!)
  (let ((line TLINE))
    (let ((b (lua-block!)))
      (ps-expect! "<eof>")
      (ps-node "chunk" line
               (list b LX-CHUNK
                     (ps-node "list" line PS-ASSIGNED)
                     PS-GOTOS
                     (ps-node "list" line PS-DECLARED))))))

(define (lua-block!)
  (let ((line TLINE) (xs (table)) (go #t))
    (while (and go (not (ps-block-follows?)))
      (if (= TK "return")
          (do (ps-add! xs (lua-return!)) (set! go #f))
          (let ((s (lua-statement!)))
            (if s (ps-add! xs s) #f))))
    (ps-node "block" line xs)))

(define (lua-statement!)
  (ps-enter!)
  (let ((line TLINE))
    (let ((s (cond ((= TK ";") (lx-scan!) nil)
                   ((= TK "if") (lua-if! line))
                   ((= TK "while") (lua-while! line))
                   ((= TK "do") (lua-do! line))
                   ((= TK "for") (lua-for! line))
                   ((= TK "repeat") (lua-repeat! line))
                   ((= TK "function") (lua-function! line))
                   ((= TK "local") (lua-local! line))
                   ((= TK "::") (lua-label! line))
                   ((= TK "break") (lx-scan!) (ps-node "break" line (table)))
                   ((= TK "goto")
                    (lx-scan!)
                    (let ((label (ps-name!)))
                      (set! PS-GOTOS #t)
                      (ps-node "goto" line (list label))))
                   (else (lua-expr-stat! line)))))
      (ps-leave!)
      s)))

(define (lua-if! line)
  (let ((xs (table)) (go #t))
    (while go
      (lx-scan!)
      (ps-add! xs (lua-expr!))
      (ps-expect! "then")
      (ps-add! xs (lua-block!))
      (if (= TK "elseif") #t (set! go #f)))
    (if (ps-test? "else") (ps-add! xs (lua-block!)) #f)
    (ps-check-match! "end" "if" line)
    (ps-node "if" line xs)))

(define (lua-while! line)
  (lx-scan!)
  (let ((c (lua-expr!)))
    (ps-expect! "do")
    (let ((body (lua-block!)))
      (ps-check-match! "end" "while" line)
      (ps-node "while" line (list c body)))))

(define (lua-do! line)
  (lx-scan!)
  (let ((body (lua-block!)))
    (ps-check-match! "end" "do" line)
    (ps-node "do" line (list body))))

(define (lua-repeat! line)
  (lx-scan!)
  (let ((body (lua-block!)))
    (ps-check-match! "until" "repeat" line)
    (ps-node "repeat" line (list body (lua-expr!)))))

(define (lua-for! line)
  (lx-scan!)
  (let ((first (ps-name!)))
    (ps-declare! first)
    (cond ((= TK "=") (lua-for-num! line first))
          ((or (= TK ",") (= TK "in")) (lua-for-in! line first))
          (else (ps-error "'=' or 'in' expected")))))

(define (lua-for-body! line)
  (ps-expect! "do")
  (let ((body (lua-block!)))
    (ps-check-match! "end" "for" line)
    body))

; The numeric for: its step is the symbol nil when absent (a nil kid cannot be appended).
(define (lua-for-num! line var)
  (lx-scan!)
  (let ((start (lua-expr!)))
    (ps-expect! ",")
    (let ((limit (lua-expr!)))
      (let ((step (if (ps-test? ",") (lua-expr!) "nil")))
        (ps-node "fornum" line (list var start limit step (lua-for-body! line)))))))

(define (lua-for-in! line first)
  (let ((xs (list first)))
    (while (ps-test? ",")
      (let ((name (ps-name!)))
        (ps-declare! name)
        (ps-add! xs name)))
    (let ((names (ps-node "names" line xs)))
      (ps-expect! "in")
      (let ((exprs (lua-expr-list!)))
        (ps-node "forin" line (list names exprs (lua-for-body! line)))))))

; `function a.b.c:m (...) ... end`: the target is the name or index chain, a method adds `self`,
; and the function's name is the path as written.
(define (lua-function! line)
  (lx-scan!)
  (let ((first (ps-name!)))
    (let ((path first) (target (ps-node "name" line (list first))) (method #f) (go #t))
      (while go
        (if (or (= TK ".") (= TK ":"))
            (let ((colon (= TK ":")))
              (set! method colon)
              (set! path (.. path (if colon ":" ".")))
              (lx-scan!)
              (let ((key (ps-name!)))
                (set! path (.. path key))
                (set! target (ps-node "index" line (list target (ps-node "str" line (list key)))))
                (set! go (not method))))
            (set! go #f)))
      (let ((func (lua-body! method line path)))
        (ps-assign! target)
        (ps-node "function" line (list target func))))))

(define (lua-local! line)
  (lx-scan!)
  (if (ps-test? "function")
      (let ((name (ps-name!)))
        (ps-declare! name)
        (ps-node "localfunc" line (list name (lua-body! #f line name))))
      (let ((xs (table)) (closes 0) (go #t))
        (while go
          (let ((name (ps-name!)))
            (ps-declare! name)
            (let ((attrib (lua-attrib!)))
              (cond ((not attrib) (ps-add! xs name))
                    (else
                     (if (= attrib "close") (set! closes (+ closes 1)) #f)
                     (ps-add! xs (ps-node "attrib" line (list name attrib))))))
            (if (> closes 1) (ps-error-line "multiple to-be-closed variables in local list") #f)
            (if (ps-test? ",") #t (set! go #f))))
        (let ((names (ps-node "names" line xs)))
          (let ((exprs (if (ps-test? "=") (lua-expr-list!) (ps-node "list" line (table)))))
            (ps-node "local" line (list names exprs)))))))

; `<const>` or `<close>` after a local's name: the attribute's name, or nil.
(define (lua-attrib!)
  (if (ps-test? "<")
      (let ((a (ps-name!)))
        (ps-expect! ">")
        (if (or (= a "const") (= a "close"))
            a
            (ps-error-line (.. "unknown attribute '" a "'"))))
      nil))

(define (lua-label! line)
  (lx-scan!)
  (let ((name (ps-name!)))
    (ps-expect! "::")
    (ps-node "label" line (list name))))

(define (lua-return!)
  (let ((line TLINE))
    (lx-scan!)
    (let ((exprs (if (or (ps-block-follows?) (= TK ";")) (ps-node "list" line (table)) (lua-expr-list!))))
      (ps-test? ";")
      (ps-node "return" line (list exprs)))))

; A call statement, or an assignment `targets = exprs`.
(define (lua-expr-stat! line)
  (let ((first (lua-suffixed!)))
    (if (not (or (= TK "=") (= TK ",")))
        (if (or (ps-tag? first "call") (ps-tag? first "method"))
            (ps-node "callstat" line (list first))
            (ps-error "syntax error"))
        (let ((targets (list (ps-target! first))))
          (while (ps-test? ",")
            (ps-add! targets (ps-target! (lua-suffixed!))))
          (let ((n (len targets)) (i 1))
            (while (<= i n)
              (ps-assign! (get targets i))
              (set! i (+ i 1))))
          (let ((tlist (ps-node "list" line targets)))
            (ps-expect! "=")
            (ps-node "assign" line (list tlist (lua-expr-list!))))))))

(define (lua-expr!) (lua-subexpr! 0))

(define (lua-expr-list!)
  (let ((line TLINE) (xs (table)))
    (ps-add! xs (lua-expr!))
    (while (ps-test? ",") (ps-add! xs (lua-expr!)))
    (ps-node "list" line xs)))

; Binary operators' priorities: the left one (nil for none), and the right one where it differs
; (below the left, for the right-associative `..` and `^`).
(define (bin-left op)
  (cond ((= op "or") 1) ((= op "and") 2)
        ((or (= op "<") (= op ">") (= op "<=") (= op ">=") (= op "~=") (= op "==")) 3)
        ((= op "|") 4) ((= op "~") 5) ((= op "&") 6) ((or (= op "<<") (= op ">>")) 7)
        ((= op "..") 9) ((or (= op "+") (= op "-")) 10)
        ((or (= op "*") (= op "/") (= op "//") (= op "%")) 11) ((= op "^") 14) (else nil)))
(define (bin-right op) (cond ((= op "..") 8) ((= op "^") 13) (else nil)))
(define (unary-op tk)
  (cond ((= tk "-") "neg") ((= tk "not") "not") ((= tk "#") "len") ((= tk "~") "bnot") (else nil)))

; Operators binding tighter than `limit`, folded left to right.
(define (lua-subexpr! limit)
  (ps-enter!)
  (let ((e (let ((u (unary-op TK)))
             (if u
                 (let ((line TLINE) (op u))
                   (lx-scan!)
                   (ps-node op line (list (lua-subexpr! 12))))
                 (lua-simple!)))))
    (let ((go #t))
      (while go
        (let ((left (bin-left TK)))
          (if (or (not left) (<= left limit))
              (set! go #f)
              (let ((line TLINE) (op TK))
                (lx-scan!)
                (let ((r (lua-subexpr! (or (bin-right op) left))))
                  (set! e (ps-node op line (list e r)))))))))
    (ps-leave!)
    e))

(define (lua-simple!)
  (let ((line TLINE))
    (cond ((= TK "<int>") (let ((v TV)) (lx-scan!) (ps-node "int" line (list v))))
          ((= TK "<float>") (let ((v TV)) (lx-scan!) (ps-node "float" line (list v))))
          ((= TK "<string>") (let ((v TV)) (lx-scan!) (ps-node "str" line (list v))))
          ((= TK "nil") (lx-scan!) (ps-node "nil" line (table)))
          ((= TK "true") (lx-scan!) (ps-node "true" line (table)))
          ((= TK "false") (lx-scan!) (ps-node "false" line (table)))
          ((and (= TK "...") PS-VARARG) (lx-scan!) (ps-node "vararg" line (table)))
          ((= TK "...") (ps-error "cannot use '...' outside a vararg function"))
          ((= TK "{") (lua-table!))
          ((= TK "function") (lx-scan!) (lua-body! #f line ""))
          (else (lua-suffixed!)))))

(define (lua-primary!)
  (let ((line TLINE))
    (cond ((= TK "<name>") (ps-node "name" line (list (ps-name!))))
          ((= TK "(")
           (lx-scan!)
           (let ((e (lua-expr!)))
             (ps-check-match! ")" "(" line)
             (ps-node "paren" line (list e))))
          (else (ps-error "unexpected symbol")))))

; A primary expression and its suffixes; every call in the chain takes the chain's line.
(define (lua-suffixed!)
  (let ((line TLINE) (e (lua-primary!)) (go #t))
    (while go
      (cond ((= TK ".")
             (lx-scan!)
             (let ((key (lua-name-str!)))
               (set! e (ps-node "index" line (list e key)))))
            ((= TK "[")
             (lx-scan!)
             (let ((key (lua-expr!)))
               (ps-expect! "]")
               (set! e (ps-node "index" line (list e key)))))
            ((= TK ":")
             (lx-scan!)
             (let ((name (ps-name!)))
               (set! e (ps-node "method" line (list e name (lua-call-args! line))))))
            ((or (= TK "(") (= TK "<string>") (= TK "{"))
             (set! e (ps-node "call" line (list e (lua-call-args! line)))))
            (else (set! go #f))))
    e))

; A name read as a string constant: a field key.
(define (lua-name-str!)
  (let ((line TLINE))
    (ps-node "str" line (list (ps-name!)))))

(define (lua-call-args! line)
  (cond ((= TK "(")
         (lx-scan!)
         (let ((args (if (= TK ")") (ps-node "list" line (table)) (lua-expr-list!))))
           (ps-check-match! ")" "(" line)
           args))
        ((or (= TK "{") (= TK "<string>"))
         (ps-node "list" line (list (lua-simple!))))
        (else (ps-error "function arguments expected"))))

; `{ items and fields }`: positional items and keyed fields go to separate lists.
(define (lua-table!)
  (let ((line TLINE) (items (table)) (fields (table)) (go #t))
    (lx-scan!)
    (while (and go (not (= TK "}")))
      (let ((f (lua-field!)))
        (if (ps-tag? f "field") (ps-add! fields f) (ps-add! items f)))
      (if (or (ps-test? ",") (ps-test? ";")) #t (set! go #f)))
    (ps-check-match! "}" "{" line)
    (ps-node "table" line (list (ps-node "list" line items) (ps-node "list" line fields)))))

; One constructor entry: a keyed field, or a positional item (its expression).
(define (lua-field!)
  (let ((line TLINE))
    (cond ((and (= TK "<name>") (ps-peek? "="))
           (let ((key (lua-name-str!)))
             (lua-field-rest! line key)))
          ((= TK "[")
           (lx-scan!)
           (let ((k (lua-expr!)))
             (ps-expect! "]")
             (lua-field-rest! line k)))
          (else (lua-expr!)))))

(define (lua-field-rest! line key)
  (ps-expect! "=")
  (ps-node "field" line (list key (lua-expr!))))

; `(params) block end` after `function`; a method takes `self` first. `name` is the function's
; name as written (empty for an anonymous one).
(define (lua-body! method line name)
  (ps-expect! "(")
  (let ((xs (table)))
    (if method
        (do (ps-declare! "self") (ps-add! xs "self"))
        #f)
    (let ((vararg (if (= TK ")") #f (lua-params! xs))))
      (let ((params (ps-node "names" line xs)))
        (ps-expect! ")")
        (let ((outer PS-VARARG))
          (set! PS-VARARG vararg)
          (let ((block (lua-block!)))
            (set! PS-VARARG outer)
            (ps-check-match! "end" "function" line)
            (ps-node "func" line (list params vararg block name))))))))

; A non-empty parameter list onto xs; whether it ends with `...`.
(define (lua-params! xs)
  (cond ((ps-test? "...") #t)
        ((not (= TK "<name>")) (ps-error "<name> or '...' expected"))
        (else
         (let ((name (ps-name!)))
           (ps-declare! name)
           (ps-add! xs name)
           (if (ps-test? ",") (lua-params! xs) #f)))))

; The chunk named `chunkname` in `src`: its tree (see the header), or raises Lua's message.
(define (lua-parse src chunkname)
  (set! LX-SRC src)
  (set! LX-N (str-len src))
  (set! LX-CHUNK chunkname)
  (set! LX-POS 1)
  (set! LX-LINE 1)
  (set! LX-BUF (table))
  (set! PS-DEPTH 0)
  (set! PS-VARARG #t)
  (set! PS-ASSIGNED (table))
  (set! PS-DECLARED (table))
  (set! PS-GOTOS #f)
  (lx-scan!)
  (lua-chunk!))

lua-parse
