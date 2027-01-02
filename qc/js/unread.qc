;; BODIES THAT WAIT. In a long text most functions are never called. There a body is only passed: the look ahead finds which names it takes from around it, its
;; function gets these, and the first call reads it (`first-enter`, lua/rules.qc). What is wrong in such a body is said by then, too. A finished program reads all, and so
;; does a text that is evaluated in a scope (a module): that scope is gone later.
(def LEAST-WAITING (<< 1 14))   ; letters of a text in which bodies may wait
(def LEAST-BODY 160)            ; and of such a body
(room LATER-ON 8)               ; does this text let them wait
;; While the look ahead goes on, USED has each name that was said and is not known to belong to what was passed: the name 8, what it is 4, how deep it stands 4.
(def IS-GIVEN 1) (def MAY-BE-PARAMETER 2)
(def USED-MOST (/ NOTES-SIZE 16))
(def USED (+ NOTES NOTES-SIZE)) (room USED-TOP 8)
(def (use-at i) (+ USED (<< i 4)))
;; DECLARED has the names that are declared: the name 8, how many names were used before 4, whether only a block has it 4.
(def DECLARED-MOST (<< 1 16))
(room DECLARED (* 16 DECLARED-MOST)) (room DECLARED-TOP 8)
(def (owns-at i) (+ DECLARED (<< i 4)))
;; How many names were used when each bracket around opened; one of a class, or behind `++`, is marked. From where on those belong to the head of a function;
;; `(` is marked, too. How deep the head of a class stands; how deep the list of a declaration that goes on, and whether a block has its names.
(room USED-BEFORE (<< 1 18)) (def OF-A-CLASS (<< 1 30)) (def BEHIND-STEP (<< 1 29)) (def OF-ROUND (<< 1 28))
(room HEAD-FROM 8) (room CLASS-HEAD 8) (room LIST-AT 16)
(room NOTING 8)
(room STANDS 8)             ; is the function whose head is passed a statement
(def (noting?) (load8 NOTING 0))
(def (deep-now) (load8 AHEAD-AT 0))
(def (used-before) (+ USED-BEFORE (<< (& (deep-now) 65535) 2)))
(def (waiting-begins n)
  (store8 LATER-ON 0 (and (>= n LEAST-WAITING) (not (ahead?)) (not (load8 KEPT-IN 0)) (= (loadv ROOTS R-EVALUATING) (val 0))))
  (store8 NOTING 0 0) (store8 USED-TOP 0 0) (store8 DECLARED-TOP 0 0) (store8 CLASS-HEAD 0 -1) (store8 LIST-AT 0 -1))
(def (is-used (x val) what)
  (let (n (load8 USED-TOP 0) p (use-at n))
    (if (< n (- USED-MOST 1)) (do (store8 p 0 x) (store4 p 8 what) (store4 p 12 (deep-now)) (store8 USED-TOP 0 (+ n 1))) (none-waits))))
(def (is-owned (x val) from of-block)
  (let (n (load8 DECLARED-TOP 0) p (owns-at n))
    (if (< n (- DECLARED-MOST 1)) (do (store8 p 0 x) (store4 p 8 from) (store4 p 12 of-block) (store8 DECLARED-TOP 0 (+ n 1))) (none-waits))))
(def (none-waits) (do (store8 LATER-ON 0 0) (store8 NOTING 0 0)))
; It is used here, too: so a body that follows begins behind its name.
(def (declared-here (x val) of-block) (do (is-owned x (load8 USED-TOP 0) of-block) (is-used x 0)))
;; The name X was passed, PREV stands in front of it.
(closed (use-noted (x val) prev)
  (let (k (g TOK) deep (deep-now) kind (case prev 'var' 0 ('let' 'const') (if (& (load4 (used-before) -4) OF-ROUND) -1 1) 'function' (if (load8 STANDS 0) 1 -1) ',' (if (= (load8 LIST-AT 0) deep) (load8 LIST-AT 8) -1) -1))
    (if (js-private-name? x)
          (if (and (!= prev '.') (!= prev '?.') (!= k 'in') (> deep 0) (& (load4 (used-before) -4) OF-A-CLASS)) (declared-here x 1) (is-used x 0))
        (or (= prev '.') (= prev '?.') (and (= k ':') (case prev ('{' ',') 1 0)) (name-is? x "this") (name-is? x "arguments")) 0
        (>= kind 0) (do (case prev ('var' 'let' 'const') (do (store8 LIST-AT 0 deep) (store8 LIST-AT 8 kind)) 0) (declared-here x kind))
        (let (arrow (= k '=>'))
          (if arrow (store8 HEAD-FROM 0 (load8 USED-TOP 0)))
          (is-used x (| (if (or (assigns?) (case k ('++' '--') 1 0) (case prev ('++' '--') 1 0) (and (= prev '(') (or (= k 'in') (and (= k '<name>') (name-is? (token) "of"))))) IS-GIVEN 0)
                        (if (or arrow (and (case prev ('(' ',') 1 0) (case k (',' ')' '=') 1 0))) MAY-BE-PARAMETER 0)))
          (if arrow (store4 (use-at (- (load8 USED-TOP 0) 1)) 12 (+ deep 1)))))))
;; A list of declarations ends with its sign, with its block, or with its line.
(def (list-over? k prev) (if (>= (load8 LIST-AT 0) 0) (if (or (= k ';') (and (begins-line?) (& (js-does prev) ENDED))) (store8 LIST-AT 0 -1))))
(def (bracket-noted prev)
  (let (class (and (= (g TOK) '{') (= (load8 CLASS-HEAD 0) (deep-now))))
    (if class (store8 CLASS-HEAD 0 -1))
    (store4 (used-before) 0 (| (load8 USED-TOP 0) (if class OF-A-CLASS 0) (case prev ('++' '--') BEHIND-STEP 0) (if (= (g TOK) '(') OF-ROUND 0)))))
;; The bracket K that is around ended; the next token is there.
(closed (bracket-over k)
  (let (w (load4 (used-before) 0) from (& w (- OF-ROUND 1)))
    (case k
      ')' (store8 HEAD-FROM 0 from)
      '}' (do (if (< (deep-now) (load8 LIST-AT 0)) (store8 LIST-AT 0 -1))
              (if (& w OF-A-CLASS) (is-owned (name-of "super") from 1))
              (let (n (load8 DECLARED-TOP 0)) (if (and n (>= (load4 (owns-at (- n 1)) 8) from)) (scope-over from 0))))
      0)
    (if (or (& w BEHIND-STEP) (= (g TOK) '=') (case k ')' (and (not (load8 AHEAD-AT 16)) (or (assigns?) (case (g TOK) ('++' '--') 1 0))) 0)
            (and (!= k ')') (or (comes? 'in') (and (comes? '<name>') (name-is? (token) "of")))))
      (rec go (i from) (if (< i (load8 USED-TOP 0)) (do (store4 (use-at i) 8 (| (load4 (use-at i) 8) IS-GIVEN)) (go (+ i 1))))))))
;; What was used from FROM on leaves a block or a BODY: without the names that are its own, and each of the others once.
(def SEEN-NAMES 4096)
(room NAME-SEEN (* 16 SEEN-NAMES)) (room SEEN-TIME 8)
(def (name-seen-at (x val)) (+ NAME-SEEN (<< (& (str-hash x) (- SEEN-NAMES 1)) 4)))
(def (sees-name (x val) time i) (let (p (name-seen-at x)) (do (store8 p 0 x) (store4 p 8 time) (store4 p 12 i))))
(closed (scope-over from body)
  (let (time (let (t (+ (load8 SEEN-TIME 0) 1)) (do (store8 SEEN-TIME 0 t) t)) top (load8 DECLARED-TOP 0)
        first (rec go (i top) (if (and i (>= (load4 (owns-at (- i 1)) 8) from)) (go (- i 1)) i))
        stays (rec go (i first to first)
                (if (= i top) to
                  (let (p (owns-at i))
                    (if (or body (load4 p 12)) (do (sees-name (loadv p 0) time 0) (go (+ i 1) to))
                      (let (q (owns-at to)) (do (store8 q 0 (loadv p 0)) (store4 q 8 from) (store4 q 12 0) (go (+ i 1) (+ to 1)))))))))
    (store8 DECLARED-TOP 0 stays)
    (if (or body (< stays top))
      (store8 USED-TOP 0
        (rec go (i from to from)
          (if (= i (load8 USED-TOP 0)) to
            (let (p (use-at i) x (loadv p 0) given (& (load4 p 8) IS-GIVEN) s (name-seen-at x))
              (if (and (= (loadv s 0) x) (= (load4 s 8) time))
                (let (k (load4 s 12)) (do (if k (store4 (use-at (- k 1)) 8 (| (load4 (use-at (- k 1)) 8) given))) (go (+ i 1) to)))
                (let (q (use-at to) deep (load4 p 12)) (do (sees-name x time (+ to 1)) (store8 q 0 x) (store4 q 8 given) (store4 q 12 deep) (go (+ i 1) (+ to 1))))))))))))
;; A body begins, whose head began with the name FROM.
(def (parameters-owned from)
  (rec go (i from)
    (if (< i (load8 USED-TOP 0))
      (let (p (use-at i)) (do (if (and (& (load4 p 8) MAY-BE-PARAMETER) (= (load4 p 12) (+ (deep-now) 1))) (is-owned (loadv p 0) from 0)) (go (+ i 1)))))))
;; It is over: gives the note of what it takes from around it, a count 8 and then each name 8 with what it is in front of it.
(closed (body-uses from)
  (scope-over from 1)
  (let (n (- (load8 USED-TOP 0) from) at (notes-room (+ 8 (* 16 n))) p (+ NOTES at))
    (store8 p 0 n)
    (copy (+ p 8) (use-at from) (* 16 n))
    at))

;; WHO WAITS. The head of a function is passed from its `(` or its only name on, to where its body begins: gives that place, or -1. HEAD-SAYS: how many parameters, one
;; more than how many stand in front of the first that may be missing, whether the last takes the rest,
;; and whether it says `arguments`, `this` or `new.target`: that one doesn't wait.
(room HEAD-SAYS 32)
(closed (head-to-body)
  (let (deep (deep-now) single (comes? '<name>'))
    (store8 HEAD-SAYS 0 single) (store8 HEAD-SAYS 8 0) (store8 HEAD-SAYS 16 0) (store8 HEAD-SAYS 24 0)
    (if single (next)
      (rec go (prev ';' n 0)
        (let (k (g TOK) here (= (deep-now) (+ deep 1)) n (if (and here (case prev ('(' ',') 1 0) (!= k ')')) (+ n 1) n))
          (if (and (= k '<name>') (or (name-is? (token) "arguments") (name-is? (token) "this") (and (= prev '.') (name-is? (token) "target")))) (store8 HEAD-SAYS 24 1))
          (if (and here (= k '...')) (store8 HEAD-SAYS 16 1))
          (if (and here (case k ('...' '=') 1 0) (not (load8 HEAD-SAYS 8))) (store8 HEAD-SAYS 8 n))
          (js-scan-next prev)
          (if (and (> (deep-now) deep) (not (comes? '<eof>'))) (go k n) (store8 HEAD-SAYS 0 n)))))
    (if (comes? '=>') (next))
    (if (and (comes? '{') (not (load8 HEAD-SAYS 24))) (js-here) -1)))
;; May a function that is a value wait? One that stands alone in brackets, or behind `!`, is called where it stands.
(def (runs-there? p kind)
  (let (b (behind-text p) b (if (= kind ARROW) b (let (w (word-begins b)) (if (text-is? w (- b w) "function") (behind-text w) b))) c (letter-before b 1))
    (if (= c '!') 1 (!= c '(') 0
      (let (d (letter-before (behind-text (- b 1)) 1)) (not (or (starts d (| NAME NUMBER)) (case d (')' ']' '#') 1 0)))))))
(def (uses-of head) (let (at (load4 (+ NOTES head 16) 12)) (if at (+ NOTES at) 0)))
(def (forbids-waiting? uses)
  (rec go (i (load8 uses 0) p (+ uses 8))
    (and i (let (x (loadv p 0)) (or (js-private-name? x) (name-is? x "super") (name-is? x "eval") (go (- i 1) (+ p 16)))))))
;; Gives the note of the body if it can wait.
(closed (waits-to-be-read text method self)
  (if (or (not (load8 LATER-ON 0)) (load8 OWN-TEXT 0) (not (or (= text js:function) (= text js:arrow-function))) (& method (| MAKER 2)) (< self -1) (runs-there? (g START) (& method ARROW))) 0
    (let (w (place-pushed) deep (deep-now) at (head-to-body) head (if (>= at 0) (js-body-of at) 0) uses (if head (uses-of head) 0))
      (store8 AHEAD-AT 0 deep) (go-back-to w) (record-over w)
      (if (and uses (>= (- (load4 (+ NOTES head 16) 0) at) LEAST-BODY) (not (and (& method ARROW) (& (load4 (+ NOTES head) 4) READS-ARGUMENTS))) (not (forbids-waiting? uses))) head 0))))
;; What is kept of it: the text 8, its length 8, where the function begins 4, the line 4, which rule reads it 4, how 4, strict 4, which of its names is itself 4, the name
;; of the text 8, how many names 8, and each: the name 8, its state 4, what functions do with it 4.
(def WAITS-NAMES 56)
(def (waiting-name w k) (+ w WAITS-NAMES (<< k 4)))
(closed (set-aside text method line head)
  (let (names (load8 (uses-of head) 0) says (load4 (+ NOTES head) 4) arrow (& method ARROW) w (row-room (+ WAITS-NAMES (* 16 (+ names 3)))) params (+ (load8 HEAD-SAYS 0) 1) rest (load8 HEAD-SAYS 16)
        listed (or rest (> params MOST-ARGS) (and (not arrow) (& says READS-ARGUMENTS))))
    (store8 w 0 (load8 SOURCE-AT 0)) (store8 w 8 (- (g END) (load8 SOURCE-AT 0))) (store4 w 16 (js-here)) (store4 w 20 line) (store4 w 24 text) (store4 w 28 method)
    (store4 w 32 (load8 JS-STRICT 0)) (store4 w 36 0) (store8 w 40 (lasting (loadv ROOTS R-CHUNK)))
    (name-waits w 0 0 0)
    (let (n (rec go (k 0 n 1)
              (if (< k names) (let (p (+ (uses-of head) 8 (<< k 4))) (go (+ k 1) (used-waits w n (loadv p 0) (load4 p 8))))
                (let (n (if (and arrow (& says READS-THIS)) (used-waits w n (name-of "this") 0) n)) (if (and arrow (& says READS-TARGET)) (used-waits w n (name-of "new.target") 0) n)))))
      (store8 w 48 n))
    (if (and (not arrow) (& says READS-TARGET)) (s F-PEAK (| (g F-PEAK) TOLD-NEW)))
    (let (e (+ NOTES head 16)) (do (s POS (+ (load8 SOURCE-AT 0) (load4 e 0))) (s LINE (load4 e 4)) (store8 SPOKEN 0 (g POS)) (next)))
    (store8 WAITING-NOW 0 w) (store8 TEXT-KEPT 0 1)
    (| (if listed TAKES-LIST (+ params 1)) (<< (min 63 (if (load8 HEAD-SAYS 8) (load8 HEAD-SAYS 8) params)) JS-ARITY))))
; A name can be in the list twice (`scope-over` may forget one it saw).
(closed (used-waits w n (x val) given)
  (let (i (find x))
    (js-missed x i)
    (if (< i 0) n (let (known (+ (g F-UPS) (load4 w 36))) (do (name-waits w n i given) (if (= (+ (g F-UPS) (load4 w 36)) known) n (+ n 1)))))))
;; The Nth name is local I of what stands around.
(closed (name-waits w n i given)
  (let (p (waiting-name w n) l (local i))
    (if (and (= i (g F-SELF)) (not (cell? i)) (not given)) (do (remark i BY-FUNCTION) (if (not (load4 w 36)) (store4 w 36 (+ n 1))))
      (do (remark i (if given CELL BY-FUNCTION)) (up-of i)))
    (store8 p 0 (loadv l 0)) (store4 p 8 (load1 l 14)) (store4 p 12 (load1 (capture-flag i) 0))))
(def (is-waiting f w) (do (store8 f 0 0) (store8 f 8 w) (store4 f 32 0) (store8 f 24 (code-of first-enter))))

;; THE FIRST CALL. What stands around the function is now only its names, as they were.
(rare (waiting-read)
  (let (w (load8 READS-NOW 0) n (load8 w 48) self (- (load4 w 36) 1) method (load4 w 28) mine (frame (+ n 1)))
    (function-start -1 (fresh 8) 0 0) (up-of 0) (enter-block)
    (rec go (k 1) (if (< k n) (let (p (waiting-name w k) i (new-local (loadv p 0) (+ k 1))) (do (store1 (local i) 14 (load4 p 8)) (store1 (capture-flag i) 0 (load4 p 12)) (go (+ k 1))))))
    (function-start self mine (load4 w 20) (& method -16))
    (rec go (k 0) (if (< k n) (do (if (!= k self) (up-of k)) (go (+ k 1)))))
    (store8 JS-STRICT 0 (load4 w 32))
    (s POS (+ (load8 w 0) (load4 w 16))) (next) (s LINE (load4 w 20))
    (let (n (call (load4 w 24) method (load4 w 20)) f (function-closes n method))
      (if (and (g LEARNED) (<= (g LEARNED) (load8 w 48))) (syntax "a name that waits was not known"))
      f)))
(def (waiting-parsed (v val)) val (let (w (pointer (int v))) (int-word (do (store8 READS-NOW 0 w) (parse (load8 w 0) (load8 w 8))))))
(rare (read-now n)
  (let (f (fn n) w (load8 f 8) notes (fn-notes f) evaluating (loadv ROOTS R-EVALUATING) name (loadv ROOTS R-CHUNK) first (made))
    (only-at-run)
    (store8 ROOTS R-EVALUATING (val 0)) (store8 ROOTS R-CHUNK (loadv w 40))
    (let (r (read-chunk waiting-parsed (val w)))
      (store8 READS-NOW 0 0) (store8 ROOTS R-EVALUATING evaluating) (store8 ROOTS R-CHUNK name)
      (if (not (int? r)) (int (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) (list-at r 1))))
        (let (g (int48 r))
          (if (!= (& notes LISTED) (& (fn-notes (fn g)) LISTED)) (wrong "a function that waits takes its arguments in another way\n"))
          (copy8 f (fn g) (/ FN 8))
          (if (= (made) (+ g 1)) (store8 (fn 0) 0 g))
          (reads-more-of n first))))))
