;; REGULAR EXPRESSIONS IN JAVASCRIPT. A pattern is read once, when its object is made, into a small program: nodes of 16 bytes with what they do, a number and
;; how far it is to another node. Matching walks that program and never looks at the pattern again. Nothing is allocated while it runs, so texts don't move.
(use "js/pattern.qc")
(use "js/letters.qc")
(def RE-GROUPS 1024)
(room RE-CAPS (* 16 RE-GROUPS))    ; where each group begins and ends, or -1
(room RE-MARKS (* 8 RE-GROUPS))    ; where the round of each loop began
(def RE-ROOM (<< 1 20)) (def RE-MOST (- RE-ROOM 256)) (room RE-MADE (* 2 RE-ROOM)) (room RE-MADE-AT 8) (room RE-LOOPS 8)
(room RE-STATE 32)
(def RE-O-FLAGS 0) (def RE-O-NG 8) (def RE-O-S 16) (def RE-O-SL 24)
(room RE-BACK 8)   ; 1 while the pattern of a lookbehind is read: its reading nodes go from right to left
(room RE-NAME-COUNT 8) (room RE-NAME-LIST (* 24 RE-GROUPS))   ; per named group: number, where its name begins, its length
(room RE-P 8) (room RE-PL 8)
(room RE-REAL 8) (room RE-STANDS 8)   ; the wide text that is looked at in S, and where its letters stand, if that isn't their number (js/letters.qc)
(def RE-G 1) (def RE-I 2) (def RE-M 4) (def RE-DOTALL 8) (def RE-UNICODE 16) (def RE-STICKY 32) (def RE-INDICES 64)
(def R-DONE 0) (def R-CHAR 1) (def R-SET 2) (def R-REP 3) (def R-TRY 4) (def R-LAZY 5) (def R-JUMP 6) (def R-SAVE 7) (def R-MARK 8) (def R-MOVED 9)
(def R-LOOK 10) (def R-BACK 11) (def R-BEGIN 12) (def R-LINE 13) (def R-END 14) (def R-LINE-END 15) (def R-EDGE 16) (def R-NO-EDGE 17)
(def R-CHAR-BACK 18) (def R-SET-BACK 19) (def R-REP-BACK 20) (def R-BACK-BACK 21) (def R-UNSET 22)   ; the reading kinds of a lookbehind, read from right to left
(def RE-NODE 16) (def RE-SET-NODE 48)   ; a set has a bit for each byte behind it
(def RE-NAMES-BIT 1024)   ; in the program's raw word: some group has a name
(def RE-FIXED-BIT 2048)   ; in the program's raw word: single required byte (off in bits 12..15, byte in bits 16..23)
(def RE-CI-BIT (<< 1 24)) ; with RE-FIXED-BIT: match byte case-insensitively (| b 32) == c
(def RE-TWO-BIT (<< 1 25)) ; with RE-FIXED-BIT: match either byte c1 (bits 16..23) or c2 (bits 0..7)

(def (re-cs g) (load8 (+ RE-CAPS (<< g 4)) 0))
(def (re-ce g) (load8 (+ RE-CAPS (<< g 4)) 8))
(def (re-fold c) (if (and (& (load8 RE-STATE RE-O-FLAGS) RE-I) (u< (- c 'A') 26)) (+ c 32) c))
(def (re-eq a b) (= (re-fold a) (re-fold b)))
(def (re-real i) (let (at (load8 RE-STANDS 0) c (if at (code-at (val (load8 RE-REAL 0)) (load4 at (<< i 2))) (wide-at (val (load8 RE-REAL 0)) i))) (if (& (load8 RE-STATE RE-O-FLAGS) RE-I) (lower-of (upper-of c)) c)))
(def (re-alike s i j) (let (a (load1 s i) b (load1 s j)) (if (and (< a 128) (< b 128)) (re-eq a b) (= (re-real i) (re-real j)))))
(def (re-digit c) (u< (- c '0') 10))
(def (re-word c) (or (re-digit c) (u< (- (| c 32) 'a') 26) (= c '_')))
(def (re-space c) (or (= c ' ') (= c 9) (= c 10) (= c 11) (= c 12) (= c 13) (u< (- c KIND-BLANK) 3)))
(def (re-nl c) (or (= c 10) (= c 13) (= c KIND-LINE) (= c KIND-PARAGRAPH)))

(def (re-esc-class esc c)
  (case esc
    'd' (re-digit c) 'D' (not (re-digit c))
    'w' (re-word c) 'W' (not (re-word c))
    's' (re-space c) 'S' (not (re-space c))
    -1))

;; MAKING THE PROGRAM.
(def (re-wrong (what val))   ; Node's message: the pattern and its flags, then what is wrong
  (int (let (what (str-join (str-join (str-text "Invalid regular expression: /") (str-join (utf8-text (load8 RE-P 0) (load8 RE-PL 0)) (str-join (str-text "/") (re-flags-text (load8 RE-STATE RE-O-FLAGS)))))
                       (str-join (str-text ": ") what))) (if (load8 RE-LATE 0) (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) what)) (fail what)))))
(room RE-LATE 8)   ; the pattern comes from the running program, not from its text
(def (re-kind op) (if (load8 RE-BACK 0) (case op R-CHAR R-CHAR-BACK R-SET R-SET-BACK R-REP R-REP-BACK R-BACK R-BACK-BACK op) op))
(rare (re-put op number to)
  (let (at (load8 RE-MADE-AT 0) n (+ RE-MADE at))
    (if (> at RE-MOST) (re-wrong (str-text "too large")))
    (store8 RE-MADE-AT 0 (+ at RE-NODE)) (re-node n op number to)))
(def (re-node n op number to) (do (store8 n 0 (| (re-kind op) (<< number 32))) (store8 n 8 to) n))
;; The same in front of what was made from place FROM on. Nodes only know distances, so they may move.
(def (re-in-front from op number to)
  (let (at (+ RE-MADE from) last (re-put R-DONE 0 0))
    (rec go (n last) (if (> n at) (let (before (- n RE-NODE) a (load8 before 0) b (load8 before 8)) (do (store8 n 0 a) (store8 n 8 b) (go before))) (re-node at op number to)))))
(def (re-here) (+ RE-MADE (load8 RE-MADE-AT 0)))
(def (re-aim n) (store8 n 8 (- (re-here) n)))
(def (re-number n) (load4 n 4))
(def (re-to n) (+ n (load8 n 8)))
(def (re-behind n) (+ n (if (or (= (load1 n 0) R-SET) (= (load1 n 0) R-SET-BACK)) RE-SET-NODE RE-NODE)))
(def (re-bits n c) (+ n RE-NODE (<< (>> c 6) 3)))
(def (re-add! n c) (let (w (re-bits n c)) (store8 w 0 (| (load8 w 0) (<< 1 (& c 63))))))
(rare (re-exc-one z0 z1 z2 z3)
  (let (n0 (if z0 (if (= (& z0 (- z0 1)) 0) 1 2) 0)
        n1 (if z1 (if (= (& z1 (- z1 1)) 0) 1 2) 0)
        n2 (if z2 (if (= (& z2 (- z2 1)) 0) 1 2) 0)
        n3 (if z3 (if (= (& z3 (- z3 1)) 0) 1 2) 0))
    (if (= (+ n0 n1 n2 n3) 1)
      (if z0 (ctz z0) z1 (+ 64 (ctz z1)) z2 (+ 128 (ctz z2)) (+ 192 (ctz z3)))
      -1)))
(rare (re-exc-two z0 z1 z2 z3)
  (let (c1 (if z0 (ctz z0) z1 (+ 64 (ctz z1)) z2 (+ 128 (ctz z2)) z3 (+ 192 (ctz z3)) -1))
    (if (< c1 0) -1
      (let (q (>> c1 6) m (^ (<< 1 (& c1 63)) -1)
            c2 (re-exc-one (if (= q 0) (& z0 m) z0) (if (= q 1) (& z1 m) z1) (if (= q 2) (& z2 m) z2) (if (= q 3) (& z3 m) z3)))
        (if (< c2 0) -1 (| c1 (<< c2 8)))))))
(def (re-in? n c) (& (>> (load8 (re-bits n c) 0) (& c 63)) 1))
;; What stands where others have their number says how far a set can be run over at once: 1 it has every byte, 2 all but one, 3 all but two (the bytes behind that), else 0.
(rare (re-shape n)
  (let (z0 (^ (load8 n 16) -1) z1 (^ (load8 n 24) -1) z2 (^ (load8 n 32) -1) z3 (^ (load8 n 40) -1) one (re-exc-one z0 z1 z2 z3) two (re-exc-two z0 z1 z2 z3))
    (store4 n 4 (if (= (| (| z0 z1) (| z2 z3)) 0) 1 (>= one 0) (| 2 (<< one 8)) (>= two 0) (| 3 (<< two 8)) 0))))
(def (re-shapes n end) (rec go (n n) (if (< n end) (do (if (case (load1 n 0) (R-SET R-SET-BACK) 1 0) (re-shape n)) (go (re-behind n))))))
(rare (re-set) (let (n (re-put R-SET 0 0)) (do (clear-bytes (+ n RE-NODE) 32) (store8 RE-MADE-AT 0 (+ (load8 RE-MADE-AT 0) 32)) n)))
;; What \d \D \w \W \s \S stand for: qx fills these sets.
(def (re-class-kind e) (case e 'd' 0 'D' 1 'w' 2 'W' 3 's' 4 5))
(room RE-CLASS-SETS (* 6 RE-SET-NODE) re-classes-start)
(closed (re-classes-start at)
  (rec each (k 0)
    (if (< k 6)
      (do (rec go (c 0) (if (< c 256) (do (if (> (re-esc-class (load1 (+ "dDwWsS" 8) k) c) 0) (re-add! (+ at (* k RE-SET-NODE)) c)) (go (+ c 1)))))
          (each (+ k 1))))))
(def (re-class-in n e)
  (let (k (re-class-kind e) set (+ RE-CLASS-SETS (* k RE-SET-NODE)))
    (if (or (< k 4) (= (load8 CUT-COUNT 0) 0)) (re-join! n set)
      (do (store8 n RE-NODE (| (load8 n RE-NODE) (load8 set RE-NODE))) (store8 n (+ RE-NODE 8) (| (load8 n (+ RE-NODE 8)) (load8 set (+ RE-NODE 8)))) (blanks-in n (= k 5)) 0))))
;; WHAT THE PARTS OF A PATTERN MEAN (js/pattern.qc). Places are kept as distances from RE-MADE. What is needed in another order or more than once is set
;; aside: it is copied behind all else, and made again from there.
(def IT-TAKES 1) (def IT-REPEATS 2) (def IT-SINGLE 4) (def IT-LOOKS 8) (def ONE-LETTER 7)
(def RE-SIDE (+ RE-MADE RE-ROOM))
(def (re-place) (load8 RE-MADE-AT 0))
(def (re-aside from) (let (many (- (re-place) from)) (do (copy RE-SIDE (+ RE-MADE from) many) (store8 RE-MADE-AT 0 from) many)))
(def (re-again from many)
  (if (> (+ (re-place) many) RE-MOST) (re-wrong (str-text "too large")))
  (copy (re-here) (+ RE-SIDE from) many) (store8 RE-MADE-AT 0 (+ (re-place) many)))
(def (re-refused fault)
  (re-wrong (case fault
    UNMATCHED (str-text "Unmatched ')'") NO-PART (str-text "Nothing to repeat") LONE-SIGN (str-text "Lone quantifier brackets") NO-COUNT (str-text "Incomplete quantifier")
    NO-QUANTIFIER (str-text "Invalid quantifier") NO-ORDER (str-text "numbers out of order in {} quantifier") NO-GROUP (str-text "Invalid group")
    UNCLOSED (str-text "Unterminated group") NO-NAME (str-text "Invalid capture group name") TWICE (str-text "Duplicate capture group name")
    NO-REFERENCE (str-text "Invalid named reference") NO-SUCH-NAME (str-text "Invalid named capture referenced") BAD-ESCAPE (str-text "Invalid escape")
    BAD-CODE (str-text "Invalid Unicode escape") BAD-DECIMAL (str-text "Invalid decimal escape") BAD-IN-CLASS (str-text "Invalid class escape")
    BAD-PROPERTY (str-text "Invalid property name") BAD-MEMBER (str-text "Invalid property name in character class") NO-ESCAPE (str-text "\\ at end of pattern") OPEN-CLASS (str-text "Unterminated character class")
    BAD-CLASS (str-text "Invalid character class") (str-text "Range out of order in character class"))))
(def UNMATCHED 0) (def NO-PART 1) (def LONE-SIGN 2) (def NO-COUNT 3) (def NO-QUANTIFIER 4) (def NO-ORDER 5) (def NO-GROUP 6) (def UNCLOSED 7) (def NO-NAME 8)
(def TWICE 9) (def NO-REFERENCE 10) (def NO-SUCH-NAME 11) (def BAD-ESCAPE 12) (def BAD-CODE 13) (def BAD-DECIMAL 14) (def BAD-IN-CLASS 15) (def BAD-PROPERTY 16)
(def BAD-MEMBER 21) (def NO-ESCAPE 17) (def OPEN-CLASS 18) (def BAD-CLASS 19) (def NO-RANGE 20)
(def (re-flag? f) (& (load8 RE-STATE RE-O-FLAGS) f))
(def (re-unicode?) (re-flag? RE-UNICODE))
(def (re-more?) (< (g POS) (g END)))
(def (re-digit?) (re-digit (peek 0)))
;; A letter that means itself wherever it stands.
(def (re-plain c) (and c (< c 128) (not (starts c PART-SIGN))))
(def (re-plain?) (re-plain (peek 0)))
;; A letter that another one follows is what most patterns are made of: it isn't repeated.
(def (re-once?) (and (re-plain?) (re-plain (peek 1)) (not (load8 RE-BACK 0))))
(def (re-letters) (let (end (g END)) (rec go (p (g POS)) (let (q (+ p 1)) (if (and (< q end) (re-plain (load1 q 0))) (do (re-one (load1 p 0)) (go q)) (s POS p))))))
(def (re-letter? c) (u< (- (| c 32) 'a') 26))

;; Choices, and parts that follow each other. What a lookbehind looks for is read backwards: each part is set in front of those before it.
(def (re-both k l) (& k l))
(def (re-either k l) (| k (& l IT-TAKES)))
(closed (re-way-over from) (let (try (re-in-front from R-TRY 0 0) jump (re-put R-JUMP 0 0)) (do (re-aim try) jump)))
(def (re-ways-over jump) (re-aim (pointer jump)))
(def (re-begins) (| (re-place) (<< (load8 RE-SEEN 0) 32)))
(def (re-over from a) (if (load8 RE-BACK 0) (let (first (- (& a 0xffffffff) from) many (re-aside from)) (do (re-again first (- many first)) (re-again 0 first)))))

;; One letter.
(def (re-one c)
  (if (and (re-flag? RE-I) (re-letter? c)) (let (n (re-set)) (do (re-add! n (| c 32)) (re-add! n (& c 223)))) (re-put R-CHAR c 0))
  ONE-LETTER)
(def (re-any)
  (let (n (re-set)) (do (re-turned n) (if (not (re-flag? RE-DOTALL)) (do (store8 n RE-NODE -9217) (store8 n (+ RE-NODE 16) (^ -1 (<< 3 (- KIND-LINE 128)))))) ONE-LETTER)))
(def (re-turned n) (rec go (k 0) (if (< k 4) (let (w (+ n RE-NODE (<< k 3))) (do (store8 w 0 (^ (load8 w 0) -1)) (go (+ k 1)))))))
;; The letter that stands next, all its bytes.
(def (re-next) (if (< (peek 0) 128) (let (c (peek 0)) (do (skip 1) c)) (let (w (utf8-step (g POS) (- (g END) (g POS)))) (do (skip (& w 7)) (>> w 3)))))
;; Without flag u a letter of two units is two.
(closed (re-letter c)
  (if (< c 128) (re-one c)
    (and (two-units? c) (not (re-unicode?))) (let (back (load8 RE-BACK 0)) (do (re-letter (unit-of c back)) (re-letter (unit-of c (not back))) (| IT-TAKES IT-REPEATS)))
    (let (n (re-set)) (do (letters-named n c c) (re-set-over n 0)))))
;; \ud83d\ude00 with flag u is one letter.
(def (re-half c)
  (if (and (= (& c 0xfc00) 0xd800) (re-unicode?) (= (peek 0) 92) (= (peek 1) 'u'))
    (let (pos (g POS) low (do (skip 2) (if (re-hexes? 4) (hexes 4) 0))) (if (= (& low 0xfc00) 0xdc00) (+ 0x10000 (<< (& c 1023) 10) (& low 1023)) (do (s POS pos) c))) c))
(def (re-stands op) (do (re-put (if (re-flag? RE-M) (case op R-BEGIN R-LINE R-END R-LINE-END op) op) 0 0) 0))

;; Classes.
(def (re-class?) (and (re-more?) (>= (re-esc-class (peek 0) 0) 0)))
;; \p{Lu}, \p{gc=Lu}, and \P for all others.
(def (re-property?) (and (re-unicode?) (= (| (peek 0) 32) 'p')))
(rare (re-property-in n c fault)
  (let (from (+ (g POS) 1) end (g END) stop (if (= (peek 0) '{') (rec go (p from) (if (or (>= p end) (= (load1 p 0) '}')) p (go (+ p 1)))) end)
        sign (rec go (p from) (if (or (>= p stop) (= (load1 p 0) '=')) p (go (+ p 1)))) name (if (< sign stop) (+ sign 1) from)
        what (if (or (>= stop end) (and (< sign stop) (not (text-is? from (- sign from) "gc")) (not (text-is? from (- sign from) "General_Category")))) 0 (property-of name (- stop name) (= sign stop))))
    (do (if (not what) (re-refused fault)) (s POS (+ stop 1)) (property-in n what (= c 'P')) 0)))
(def (re-range?) (and (= (peek 0) '-') (< (+ (g POS) 1) (g END)) (!= (peek 1) ']')))
(def (re-member-in n a) (if (>= a 0) (re-between n a a)))
(def (re-between n a b)
  (rec go (c a last (min b 127))
    (if (<= c last) (let (end (min last (| c 63)) w (re-bits n c)) (do (store8 w 0 (| (load8 w 0) (<< (- (<< 2 (- end c)) 1) (& c 63)))) (go (+ end 1) last)))))
  (if (> b 127)
    (if (and (<= a 128) (>= b (if (re-unicode?) 0x10ffff 0xffff))) (do (store8 n (+ RE-NODE 16) -1) (store8 n (+ RE-NODE 24) -1))
      (and (two-units? b) (not (re-unicode?))) (rec go (k 0) (if (< k 2) (do (if (or (two-units? a) k) (re-between n (unit-of a k) (unit-of a k))) (re-between n (unit-of b k) (unit-of b k)) (go (+ k 1)))))
      (letters-named n (max a 128) b))))
(def (re-range-in n a b)
  (if (and (>= a 0) (>= b 0)) (do (if (> a b) (re-refused NO-RANGE)) (re-between n a b))
    (re-unicode?) (re-refused BAD-CLASS)
    (do (re-add! n '-') (re-member-in n a) (re-member-in n b))))
(closed (re-set-over n not)
  (if (re-flag? RE-I) (rec go (c 'a') (if (<= c 'z') (do (if (or (re-in? n c) (re-in? n (- c 32))) (do (re-add! n c) (re-add! n (- c 32)))) (go (+ c 1))))))
  (if (load8 CUTS-NAMED 0) (do (if (re-flag? RE-I) (cases-in n)) (kinds-parted)))
  (if not (re-turned n)) ONE-LETTER)

;; Behind a backslash: with flag u only what has a meaning, else any letter means itself.
(def (re-hexes? n) (rec go (k 0) (or (= k n) (and (>= (hex-digit (peek k)) 0) (go (+ k 1))))))
(def (re-odd c fault) (do (if (re-unicode?) (re-refused fault)) (if (= c 92) (skip -1)) c))
(def (re-control c) (& c 31))
(def (re-code-read)
  (rec go (v 0 some 0)
    (let (d (hex-digit (peek 0)))
      (if (>= d 0) (do (skip 1) (go (min (+ (* v 16) d) 0x110000) 1))
        (do (if (or (not some) (> v 0x10ffff)) (re-refused BAD-CODE)) v)))))
(def (re-digits-mean within)
  (let (c (peek 0))
    (if (re-unicode?) (do (skip 1) (if (or (!= c '0') (re-digit?)) (re-refused (if within BAD-IN-CLASS (= c '0') BAD-DECIMAL BAD-ESCAPE))) 0)
      (> c '7') (do (skip 1) c)
      (rec go (v 0) (let (d (- (peek 0) '0')) (if (and (u< d 8) (< v 32)) (do (skip 1) (go (+ (* v 8) d))) v))))))
(def (re-means c within)
  (case c
    'n' 10 'r' 13 't' 9 'f' 12 'v' 11
    ('^' '$' 92 '.' '*' '+' '?' '(' ')' '[' ']' '{' '}' '|' '/') c
    (if (and within (= c 'b')) 8 (and within (= c '-')) c
      (re-unicode?) (re-refused (case c ('p' 'P') BAD-PROPERTY BAD-ESCAPE))
      (and within (= c 'k') (re-names?)) (re-refused BAD-ESCAPE)
      c)))

;; Groups and their names. \2 and \k<name> may stand in front of what they mean, and how many groups there are and if one has a name decides what they are.
;; Where that is asked too early the pattern is read once more, with its groups and names KNOWN.
(room RE-SEEN 8) (room RE-KNOWN 8) (room RE-UNSURE 8)
(def (re-unsure) (do (store8 RE-UNSURE 0 1) 1))
(def (re-refers?)
  (let (pos (g POS) n (if (u< (- (peek 0) '1') 9) (re-number-read) 0))
    (do (s POS pos) (if (<= n (load8 RE-SEEN 0)) (> n 0) (load8 RE-KNOWN 0) (<= n (load8 RE-STATE RE-O-NG)) (re-unsure)))))
(def (re-names?) (or (re-unicode?) (load8 RE-NAME-COUNT 0) (if (load8 RE-KNOWN 0) 0 (do (re-unsure) 0))))
(def (re-name-passed) (let (end (g END)) (s POS (rec go (p (g POS)) (if (and (< p end) (or (starts (load1 p 0) (| NAME NUMBER)) (>= (load1 p 0) 128))) (go (+ p 1)) p)))))
;; A name is where it begins in the pattern and its length.
(def (re-name-from p)
  (let (n (- (g POS) p 1)) (do (if (or (= n 0) (re-digit (load1 p 0))) (re-refused NO-NAME)) (| (- p (load8 RE-P 0)) (<< n 32)))))
(def (re-note-name name)
  (if (not (load8 RE-KNOWN 0))
    (let (k (load8 RE-NAME-COUNT 0) at (+ RE-NAME-LIST (* 24 k)) a (& name 0xffffffff) n (>>> name 32))
      (if (>= (re-name-group (load8 RE-P 0) a n) 0) (re-refused TWICE))
      (if (< k RE-GROUPS) (do (store8 at 0 (+ (load8 RE-SEEN 0) 1)) (store8 at 8 a) (store8 at 16 n) (store8 RE-NAME-COUNT 0 (+ k 1)))))))
(def (re-named name)
  (let (g (re-name-group (load8 RE-P 0) (& name 0xffffffff) (>>> name 32)))
    (if (>= g 0) g (load8 RE-KNOWN 0) (re-refused NO-SUCH-NAME) (do (re-unsure) 0))))
(def (re-same? x i y j n) (rec go (k 0) (or (= k n) (and (= (load1 x (+ i k)) (load1 y (+ j k))) (go (+ k 1))))))
;; The group whose name is the n bytes at j of y, or -1.
(def (re-name-group y j n)
  (rec go (k 0)
    (if (>= k (load8 RE-NAME-COUNT 0)) -1
      (let (at (+ RE-NAME-LIST (* 24 k)))
        (if (and (= n (load8 at 16)) (re-same? (load8 RE-P 0) (load8 at 8) y j n)) (load8 at 0) (go (+ k 1)))))))
(def (re-back g) (do (re-put R-BACK g 0) IT-REPEATS))
(def (re-group k) (| (& k IT-TAKES) IT-REPEATS))
;; Read backwards, a group's end comes first.
(def (re-group-begins)
  (let (n (+ (load8 RE-SEEN 0) 1))
    (do (if (>= n RE-GROUPS) (re-wrong (str-text "too many groups"))) (store8 RE-SEEN 0 n) (re-put R-SAVE (+ (* 2 n) (load8 RE-BACK 0)) 0) n)))
(def (re-group-over n k) (do (re-put R-SAVE (- (+ (* 2 n) 1) (load8 RE-BACK 0)) 0) (re-group k)))
;; The groups behind number FROM begin anew.
(closed (re-anew from) (rec go (c (* 2 (+ from 1)) end (* 2 (+ (load8 RE-SEEN 0) 1))) (if (< c end) (do (re-put R-UNSET c 0) (go (+ c 1) end)))))
;; A look-around: what its groups hold is given back if the match doesn't go on. Till it is over its node keeps how it was read before, and how many groups there were.
(def (re-look-begins behind not) (let (w (re-put R-LOOK not (| (load8 RE-BACK 0) (<< (load8 RE-SEEN 0) 1)))) (do (store8 RE-BACK 0 behind) (int w))))
(closed (re-look-over w behind)
  (let (w (pointer w) before (load8 w 8) from (- (int w) (int RE-MADE)))
    (re-put R-DONE 0 0) (store8 RE-BACK 0 (& before 1)) (re-aim w)
    (if (!= (>> before 1) (load8 RE-SEEN 0)) (let (many (re-aside from)) (do (re-anew (>> before 1)) (re-again 0 many))))
    (if (or behind (re-unicode?)) IT-LOOKS IT-REPEATS)))

;; REPETITION. In the second word of one letter's: how often at most, taken as few as can be, and that what follows can't begin with what is repeated: then
;; nothing is given back.
(def RE-ANY 0x7fffffff) (def RE-FEW (<< 1 32)) (def RE-KEEPS (<< 1 33)) (def RE-PART 40)
(def (re-number-read) (rec go (v 0) (if (re-digit?) (let (d (- (peek 0) '0')) (do (skip 1) (go (min (+ (* v 10) d) RE-ANY)))) v)))
(def (re-uncounted k) (do (if (re-unicode?) (re-refused (if k NO-COUNT LONE-SIGN))) k))
;; One round of a loop: its groups begin anew if there was one before, and it may not stay where it is.
(closed (re-round many stays groups before)
  (let (k (load8 RE-LOOPS 0))
    (if before (re-anew groups))
    (if stays (do (if (>= k RE-GROUPS) (re-wrong (str-text "too many loops"))) (store8 RE-LOOPS 0 (+ k 1)) (re-put R-MARK k 0)))
    (re-again 0 many)
    (if stays (re-put R-MOVED k 0))))
(closed (re-repeated a k least most few)
  (if (not (& k IT-REPEATS)) (re-refused (if (& k IT-LOOKS) NO-QUANTIFIER NO-PART)))
  (if (> least most) (re-refused NO-ORDER))
  (if (and (= least 1) (= most 1)) 0
    (& k IT-SINGLE) (re-in-front (& a 0xffffffff) R-REP least (| most (if few RE-FEW 0)))
    (let (many (re-aside (& a 0xffffffff)) groups (>>> a 32) stays (not (& k IT-TAKES)))
      (do
        (rec go (n 0) (if (< n least) (do (if n (re-anew groups)) (re-again 0 many) (go (+ n 1)))))
        (if (= most RE-ANY) (let (try (re-put (if few R-LAZY R-TRY) 0 0)) (do (re-round many stays groups 1) (re-put R-JUMP 0 (- try (re-here))) (re-aim try)))
          ;; until the end is known each choice leads to the one before it
          (rec go (n least last 0)
            (if (< n most) (let (try (re-put (if few R-LAZY R-TRY) 0 last)) (do (re-round many stays groups n) (go (+ n 1) (int try))))
              (rec aim (n last) (if n (let (try (pointer n) more (load8 try 8)) (do (re-aim try) (aim more)))))))))))
  (if least k 0))

;; WHAT CAN STAND WHERE. For each of the next places of a match, from node N on, the set of bytes that can stand there. RE-LEAST: so many places are known;
;; behind them a match can end, or it isn't known. Each node is asked once for each place.
(def RE-PLACES 8)
(room RE-AHEAD (* RE-PLACES RE-SET-NODE)) (room RE-LEAST 8) (room RE-ANCHOR 8) (room RE-ASKED (>> RE-ROOM 4))
(def (re-ahead-at k) (+ RE-AHEAD (* k RE-SET-NODE)))
(def (re-join! set n) (if (= (load1 n 0) R-CHAR) (re-add! set (re-number n)) (rec go (k 0) (if (< k 4) (let (w (+ set RE-NODE (<< k 3))) (do (store8 w 0 (| (load8 w 0) (load8 (+ n RE-NODE (<< k 3)) 0))) (go (+ k 1))))))))
(closed (re-ways n k)
  (rec go (n n k k)
    (let (asked (+ RE-ASKED (>> (- n RE-MADE) 4)) before (load1 asked 0))
      (if (>= k (load8 RE-LEAST 0)) 0
        (& before (<< 1 k)) 0
        (do (store1 asked 0 (| before (<< 1 k)))
            (case (load1 n 0)
              (R-CHAR R-SET) (do (re-join! (re-ahead-at k) n) (go (re-behind n) (+ k 1)))
              R-REP (let (atom (+ n RE-NODE) least (re-number n) most (& (load8 n 8) RE-ANY))
                      (rec times (i 0 k k)
                        (if (>= k (load8 RE-LEAST 0)) 0
                          (do (if (>= i least) (re-ways (re-behind atom) k)) (if (< i most) (do (if (< k (load8 RE-LEAST 0)) (re-join! (re-ahead-at k) atom)) (times (+ i 1) (+ k 1))))))))
              (R-TRY R-LAZY) (do (re-ways (+ n RE-NODE) k) (go (re-to n) k))
              (R-JUMP R-LOOK) (go (re-to n) k)
              (R-DONE R-BACK) (do (store8 RE-LEAST 0 k) 0)
              (R-BEGIN R-END) (if (and (load8 RE-ANCHOR 0) (= k 0))
                                (do (store8 RE-ANCHOR 0 (| (load8 RE-ANCHOR 0) (if (= (load1 n 0) R-BEGIN) 2 4))) 0)
                                (go (+ n RE-NODE) k))
              (go (+ n RE-NODE) k)))))))
(closed (re-ahead n places end)
  (do (clear-bytes RE-AHEAD (* places RE-SET-NODE)) (clear-bytes RE-ASKED (>> (- end RE-MADE) 4)) (store8 RE-LEAST 0 places) (re-ways n 0) (load8 RE-LEAST 0)))
(def (re-apart? a b) (rec go (k 0) (or (= k 4) (and (not (& (load8 (+ a RE-NODE (<< k 3)) 0) (load8 (+ b RE-NODE (<< k 3)) 0))) (go (+ k 1))))))
;; THE WAY TO THE NEXT TRY. For each byte how far a match can't begin, if that byte stands at the last of the first PLACES places (Horspool with sets).
(def (re-jump-word t set c far)
  (rec bits (w (load8 (re-bits set c) 0))
    (if w (do (store1 t (+ c (ctz w)) far) (bits (& w (- w 1)))))))
(closed (re-jumps t places)
  (let (fill (* places 0x0101010101010101))
    (rec go (k 0) (if (< k 256) (let (p (+ t k)) (store8 p 0 fill) (store8 p 8 fill) (store8 p 16 fill) (store8 p 24 fill) (go (+ k 32)))))
    (rec go (set RE-AHEAD far (- places 1))
      (if (>= far 0)
        (do (rec word (c 0) (if (< c 256) (do (re-jump-word t set c far) (word (+ c 64)))))
            (go (+ set RE-SET-NODE) (- far 1)))))))
;; How many places say most: one more place lets go one farther, unless the byte is in its set. In 256ths, as if each byte came equally often.
(def (re-width set) (rec go (k 0 n 0) (if (= k 4) n (go (+ k 1) (+ n (popcount (load8 (+ set RE-NODE (<< k 3)) 0)))))))
(def (re-only-byte set)
  (let (w0 (load8 (+ set RE-NODE) 0) w1 (load8 (+ set RE-NODE) 8)
        w2 (load8 (+ set RE-NODE) 16) w3 (load8 (+ set RE-NODE) 24))
    (if w0 (ctz w0) w1 (+ 64 (ctz w1)) w2 (+ 128 (ctz w2)) (+ 192 (ctz w3)))))
(def (re-second-byte set c1)
  (let (w0 (& (load8 (+ set RE-NODE) 0) (if (< c1 64) (^ (<< 1 c1) -1) -1))
        w1 (& (load8 (+ set RE-NODE) 8) (if (and (>= c1 64) (< c1 128)) (^ (<< 1 (- c1 64)) -1) -1))
        w2 (& (load8 (+ set RE-NODE) 16) (if (and (>= c1 128) (< c1 192)) (^ (<< 1 (- c1 128)) -1) -1))
        w3 (& (load8 (+ set RE-NODE) 24) (if (>= c1 192) (^ (<< 1 (- c1 192)) -1) -1)))
    (if w0 (ctz w0) w1 (+ 64 (ctz w1)) w2 (+ 128 (ctz w2)) (+ 192 (ctz w3)))))
(def (re-byte-cost c) (if (or (and (>= c 'a') (<= c 'z')) (and (>= c '0') (<= c '9')) (= c ' ') (= c '"') (= c ',') (= c ':')) 2 0))
(closed (re-fixed-byte least)
  (let (exact (rec go (k 0 best 0 score 3)
                (if (>= k least) best
                  (= (re-width (re-ahead-at k)) 1)
                    (let (c (re-only-byte (re-ahead-at k)) sc (re-byte-cost c))
                      (if (= sc 0) (| RE-FIXED-BIT (<< k 12) (<< c 16))
                        (< sc score) (go (+ k 1) (| RE-FIXED-BIT (<< k 12) (<< c 16)) sc)
                        (go (+ k 1) best score)))
                  (go (+ k 1) best score))))
    (if exact exact
      (let (ci (rec go (k 0)
                 (if (>= k least) 0
                   (= (re-width (re-ahead-at k)) 2)
                     (let (set (re-ahead-at k) c1 (re-only-byte set) c2 (re-second-byte set c1))
                       (if (= (^ c1 c2) 32) (| RE-FIXED-BIT RE-CI-BIT (<< k 12) (<< (| c1 32) 16)) (go (+ k 1))))
                   (go (+ k 1)))))
        (if ci ci
          (rec go (k 0 best 0 score 3)
            (if (>= k least) best
              (and (< k 16) (= (re-width (re-ahead-at k)) 2))
                (let (set (re-ahead-at k) c1 (re-only-byte set) c2 (re-second-byte set c1)
                      sc (+ (re-byte-cost c1) (re-byte-cost c2)))
                  (if (< sc score) (go (+ k 1) (| RE-FIXED-BIT RE-TWO-BIT (<< k 12) (<< c1 16) c2) sc)
                    (go (+ k 1) best score)))
              (go (+ k 1) best score))))))))
(def (re-best-places least)
  (rec go (k 0 far 0 best 0 most 512)
    (if (= k least) best
      (let (far (>> (* (+ far 256) (- 256 (re-width (re-ahead-at k)))) 8) k (+ k 1)) (if (> far most) (go k far k far) (go k far best most))))))
;; The program: a node with the number of groups and how many places say where a match can begin (1: the set behind it, more: the table at the end); then the nodes.
(closed (re-read (pat val) flags)
  (let (pat (bytes-written pat 1) pos (g POS) end (g END) p (+ (int pat) BYTES))
    (store8 RE-P 0 p) (store8 RE-PL 0 (str-len pat)) (store8 RE-STATE RE-O-FLAGS flags) (store8 CUT-COUNT 0 0) (store8 CUTS-NAMED 0 0) (store8 RE-NAME-COUNT 0 0) (store8 RE-KNOWN 0 0) (s END (+ p (str-len pat)))
    (rec go ()
      (store8 RE-MADE-AT 0 0) (store8 RE-LOOPS 0 0) (store8 RE-BACK 0 0) (store8 RE-SEEN 0 0) (store8 RE-UNSURE 0 0) (store8 CUTS-NEW 0 0) (s POS p)
      (re-set) (re:pattern) (re-put R-DONE 0 0) (store8 RE-STATE RE-O-NG (load8 RE-SEEN 0))
      (if (or (load8 RE-UNSURE 0) (load8 CUTS-NEW 0)) (do (store8 RE-KNOWN 0 1) (go))))
    (s POS pos) (s END end)))
;; A pattern written in the program is checked where it is read. Its program is made when it is first asked for, and what stands there till then are its flags;
;; a finished program begins with it.
(apart (re-literal-program (pat val) flags) val (do (store8 RE-LATE 0 0) (if (ahead?) (re-program pat flags 0) (do (re-read pat flags) (int-word flags)))))
(apart (re-program (pat val) flags own) val
  (re-read pat flags)
  (let (head RE-MADE code (+ head RE-SET-NODE))
    (let (end (re-here) atom (re-set))
      (re-shapes code end)
      (rec go (n code)
        (if (< n end)
          (do (if (and (= (load1 n 0) R-REP) (> (re-ahead (re-behind (+ n RE-NODE)) 1 end) 0))
                (do (clear-bytes (+ atom RE-NODE) 32) (re-join! atom (+ n RE-NODE))
                    (if (re-apart? RE-AHEAD atom) (store8 n 8 (| (load8 n 8) RE-KEEPS)))))
              (go (if (= (load1 n 0) R-LOOK) (re-to n) (re-behind n))))))
      ;; where only one place is tried, none is looked for
      (let (here (or (= (load1 code 0) R-BEGIN) (& flags RE-STICKY)) least (if here 0 (re-ahead code RE-PLACES end))
            least (if (or least here) least
                    (do (store8 RE-ANCHOR 0 1) (let (l (re-ahead code 1 end)) (if (not l) (store8 RE-ANCHOR 0 0)) l)))
            anc (load8 RE-ANCHOR 0) _ (store8 RE-ANCHOR 0 0) table end
            fixed (if (> anc 1) 0 (re-fixed-byte least))
            best (if (or (> anc 1) fixed) 0 (re-best-places least))
            tail (if best 256 0) cuts (load8 CUT-COUNT 0) many (- end head)
            places (if best best (> least 0)))
        (store8 head 0 (| (load8 RE-STATE RE-O-NG) (<< cuts 16) (<< (| fixed (if (and (not fixed) places) (| places (<< (>> anc 1) 8)) 0) (if (load8 RE-NAME-COUNT 0) RE-NAMES-BIT 0)) 32))) (store8 head 8 flags)
        (copy (+ head RE-NODE) (+ RE-AHEAD RE-NODE) 32)
        (if best (re-jumps table best))
        (let (t (string-room (+ many (* 4 cuts) tail) own)) (do (copy (+ (int t) BYTES) head many) (copy (+ (int t) BYTES many) LETTER-CUTS (* 4 cuts)) (copy (+ (int t) BYTES many (* 4 cuts)) table tail) (if (not own) (re-literal t)) t))))))

;; PARTS. A pattern of the program itself lies where it never moves, and a finished program has machine code for it: mix binds its nodes to the matcher.
;; The whole pattern is a function, whose number stands where a text has its hash (that has its highest bit set). A node to which a jump goes back
;; is one too, and one that several ways lead to, if much stands behind it: so each node is made once for each function. LITERALS: the last pattern of the program;
;; each knows the one before it.
(room RE-LITERALS 8) (room RE-PARTS 16)
(def RE-CODE 12)
(def (re-literal (t val)) (do (store4 (+ (int t) BYTES) 12 (load8 RE-LITERALS 0)) (store8 RE-LITERALS 0 (- (int t) (table)))))
(def (re-part-new at whole) (let (n (function) f (fn n)) (do (store2 f FN-ARITY 1) (store2 f 36 whole) (store8 f 8 at) n)))
(def (re-part-at from at) (rec go (n from) (if (= n (made)) (re-part-new at 0) (= (load8 (fn n) 8) at) n (go (+ n 1)))))
(def (re-long? n)
  (rec go (n n k 0) (case (load1 n 0) R-DONE 0 (R-REP R-TRY R-LAZY R-JUMP R-LOOK R-REP-BACK) 1 (or (= k 4) (go (re-behind n) (+ k 1))))))
;; Does the node in front of TO go on there?
(def (re-falls? n to) (rec go (n n) (let (next (re-behind n)) (if (= next to) (!= (load1 n 0) R-JUMP) (go next)))))
(def (re-groups head) (& (load4 head 0) 0xffff))
;; The cuts of a pattern that names letters above 127 stand behind its nodes, and behind them the table of the next try.
(def (re-cuts (prog val)) (>> (load4 prog BYTES) 16))
(def (re-cuts-at (prog val)) (let (raw (load4 prog (+ BYTES 4))) (- (+ (int prog) BYTES (str-len prog)) (* 4 (re-cuts prog)) (if (or (& raw RE-FIXED-BIT) (<= (& raw 255) 1)) 0 256))))
(closed (re-parted prog)
  (let (head (+ prog BYTES) code (+ head RE-SET-NODE) end (re-cuts-at (val prog)) whole (re-part-new head 1))
    (store4 prog RE-CODE whole)
    (rec go (n code)
      (if (< n end)
        (let (how (load8 n 8) after (re-behind (+ n RE-NODE)))
          (case (load1 n 0)
            (R-JUMP R-TRY R-LAZY) (if (or (< how 0) (and (or (= (load1 n 0) R-JUMP) (re-falls? n (re-to n))) (re-long? (re-to n)))) (store4 n 4 (re-part-at (+ whole 1) (re-to n))))
            (R-REP R-REP-BACK) (if (and (not (& how RE-KEEPS)) (re-long? after)) (store8 n 8 (| how (<< (re-part-at (+ whole 1) after) RE-PART))))
            0)
          (go (re-behind n)))))))
(closed (patterns-parted)
  (store8 RE-PARTS 0 (made))
  (rec each (p (load8 RE-LITERALS 0)) (if p (let (t (+ (table) p)) (do (re-parted t) (each (load4 (+ t BYTES) 12))))))
  (store8 RE-PARTS 8 (made)))
(def (pattern-part? n) (u< (- n (load8 RE-PARTS 0)) (- (load8 RE-PARTS 8) (load8 RE-PARTS 0))))

;; The program of a pattern that was read before is taken again. A text of the program itself never moves, and so doesn't the program made of it. Of the others
;; so many are kept at most, then keeping begins anew.
(def PATTERNS-KEPT 1024)
(closed (re-program-of (pat val) flags) val
  (store8 RE-LATE 0 1)
  (let (moves (not (lasts? pat)) root (if moves R-PATTERNS R-OWN-PATTERNS) all (loadv ROOTS root) old (if (table? all) (raw-get all pat) (val 0)))
    (if (and (str? old) (= (load4 (+ (int old) BYTES) 8) flags)) old
      (let (made (re-program pat flags (or moves (!= old 0))) many (if (table? all) (js-integer (raw-get all (int-word 0))) PATTERNS-KEPT)
            anew (or (not (table? all)) (and moves (= many PATTERNS-KEPT))) all (if anew (new-table) all))
        (raw-set all pat made) (raw-set all (int-word 0) (int-word (if anew 1 (+ many 1))))
        (store8 ROOTS root all) made))))

;; MATCHING. Gives where a match of the program from node N on, that begins at SP, ends, or -1. Each choice that is still open is a call that waits;
;; OPEN: there is one, so what groups hold must be given back if this doesn't match. Without one the whole try has failed, and the next begins anew.
;; S, SL: the text and its length. This is the one meaning of patterns: mix makes each pattern's own function of it (PARTS, below), as it does with a program's rows.
;; So a node is the first argument everywhere, and it only goes back over a part.
(def (re-edge? s sp sl) (!= (and (> sp 0) (re-word (load1 s (- sp 1)))) (and (< sp sl) (re-word (load1 s sp)))))
(def (re-run-back atom s sp end)   ; how far a reading-backwards atom goes on, not past END
  (rec go (p sp) (if (and (> p end) (if (= (load1 atom 0) R-CHAR-BACK) (= (load1 s (- p 1)) (re-number atom)) (re-in? atom (load1 s (- p 1))))) (go (- p 1)) p)))
(closed (scan-two-bytes-long p end c1 c2)
  (if SCAN-WIDE
    (rec go (p p) (if (< p end) (let (b (load1 p 0)) (if (= b c1) p (= b c2) p (go (+ p 1)))) p))
    (let (d1 (* c1 SWAR-ONES) d2 (* c2 SWAR-ONES))
      (rec go4 (p p)
        (if (<= (+ p 32) end)
          (let (w0 (load8 p 0) w1 (load8 p 8) w2 (load8 p 16) w3 (load8 p 24)
                z0 (| (zero-bytes (^ w0 d1)) (zero-bytes (^ w0 d2)))
                z1 (| (zero-bytes (^ w1 d1)) (zero-bytes (^ w1 d2)))
                z2 (| (zero-bytes (^ w2 d1)) (zero-bytes (^ w2 d2)))
                z3 (| (zero-bytes (^ w3 d1)) (zero-bytes (^ w3 d2)))
                all (& (| z0 z1 z2 z3) SWAR-HIGH))
            (if (not all) (go4 (+ p 32))
              (& z0 SWAR-HIGH) (+ p (>> (ctz (& z0 SWAR-HIGH)) 3))
              (& z1 SWAR-HIGH) (+ p 8 (>> (ctz (& z1 SWAR-HIGH)) 3))
              (& z2 SWAR-HIGH) (+ p 16 (>> (ctz (& z2 SWAR-HIGH)) 3))
              (+ p 24 (>> (ctz (& z3 SWAR-HIGH)) 3))))
          (rec go1 (p p)
            (if (<= (+ p 8) end)
              (let (w (load8 p 0) hits (& (| (zero-bytes (^ w d1)) (zero-bytes (^ w d2))) SWAR-HIGH))
                (if (not hits) (go1 (+ p 8)) (+ p (>> (ctz hits) 3))))
              (= p end) end
              (let (b (load1 p 0)) (if (or (= b c1) (= b c2)) p (go1 (+ p 1)))))))))))
(def (re-first-two s from sl c1 c2) (- (scan-two-bytes-long (+ s from) (+ s sl) c1 c2) s))
(def (re-first s from sl c) (if (>= (- sl from) 16) (- (scan-byte-long (+ s from) (+ s sl) c) s) (byte-at-or-end s from sl c)))
(def (re-run atom s sp end)   ; how far the atom goes on
  (if (= (load1 atom 0) R-CHAR) (let (c (re-number atom)) (rec go (p sp) (if (and (< p end) (= (load1 s p) c)) (go (+ p 1)) p)))
    (let (shape (re-number atom) a (& (>> shape 8) 255) b (>> shape 16))
      (case (& shape 255)
        1 end
        2 (re-first s sp end a)
        3 (if (>= (- end sp) 16) (re-first-two s sp end a b)
            (rec go (p sp) (if (and (< p end) (let (ch (load1 s p)) (and (!= ch a) (!= ch b)))) (go (+ p 1)) p)))
        (rec go (p sp) (if (and (< p end) (re-in? atom (load1 s p))) (go (+ p 1)) p))))))
(def (re-starts? n s sp sl) (if (= (load1 n 0) R-CHAR) (and (< sp sl) (= (load1 s sp) (re-number n))) 1))
(def (re-called g sp) (let (r (call g sp)) (if (< r 0) -1 r)))   ; so that all ways that failed are one
;; What is behind a repetition or a jump: part G of the pattern if that has machine code, else its nodes from N on.
(def (re-rest n g sp s sl) (if g (re-called g sp) (re-m n sp 1 s sl)))
(def (re-try n g sp s sl) (if (re-starts? n s sp sl) (re-rest n g sp s sl) -1))
(def (re-on n sp open s sl) (let (part (re-number n)) (if part (re-called part sp) (re-m (re-to n) sp open s sl))))
;; Word AT holds V from here on, as long as this way isn't given up.
(def (re-holds n at v sp open s sl)
  (if (not open) (do (store8 at 0 v) (re-m n sp 0 s sl))
    (let (old (load8 at 0) r (do (store8 at 0 v) (re-m n sp 1 s sl))) (if (< r 0) (do (store8 at 0 old) -1) r))))
(def (re-m n sp open s sl)
  (case (load1 n 0)
    R-CHAR (if (and (< sp sl) (= (load1 s sp) (re-number n))) (re-m (+ n RE-NODE) (+ sp 1) open s sl) -1)
    R-SAVE (re-holds (+ n RE-NODE) (nth RE-CAPS (re-number n)) sp sp open s sl)
    R-DONE sp
    R-SET (if (and (< sp sl) (re-in? n (load1 s sp))) (re-m (+ n RE-SET-NODE) (+ sp 1) open s sl) -1)
    R-REP
      (let (atom (+ n RE-NODE) after (re-behind atom) how (load8 n 8) part (>> how RE-PART) least (+ sp (re-number n)) most (& how RE-ANY) end (if (< most (- sl sp)) (+ sp most) sl))
        (if (& how RE-FEW)
          (if (< (re-run atom s sp (min end least)) least) -1
            (rec more (p least) (let (r (re-try after part p s sl)) (if (or (>= r 0) (>= p end) (= (re-run atom s p (+ p 1)) p)) r (more (+ p 1))))))
          (let (far (re-run atom s sp end))
            (if (< far least) -1
              (& how RE-KEEPS) (re-m after far open s sl)
              (rec back (p far) (if (= p least) (if part (re-called part p) (re-m after p open s sl)) (let (r (re-try after part p s sl)) (if (>= r 0) r (back (- p 1))))))))))
    R-TRY (let (r (re-try (+ n RE-NODE) 0 sp s sl)) (if (>= r 0) r (re-on n sp open s sl)))
    R-LAZY (let (r (re-on n sp 1 s sl)) (if (>= r 0) r (re-m (+ n RE-NODE) sp open s sl)))
    R-JUMP (re-on n sp open s sl)
    R-MARK (re-holds (+ n RE-NODE) (nth RE-MARKS (re-number n)) sp sp open s sl)
    R-UNSET (re-holds (+ n RE-NODE) (nth RE-CAPS (re-number n)) -1 sp open s sl)
    R-MOVED (if (= sp (load8 (nth RE-MARKS (re-number n)) 0)) -1 (re-m (+ n RE-NODE) sp open s sl))
    R-LOOK (if (= (>= (re-m (+ n RE-NODE) sp 1 s sl) 0) (re-number n)) -1 (re-m (re-to n) sp open s sl))
    R-BACK (let (g (re-number n) from (re-cs g) many (- (re-ce g) from))
             (if (or (< from 0) (< many 0)) (re-m (+ n RE-NODE) sp open s sl)
               (and (<= (+ sp many) sl) (rec same (k 0) (or (= k many) (and (re-alike s (+ from k) (+ sp k)) (same (+ k 1)))))) (re-m (+ n RE-NODE) (+ sp many) open s sl) -1))
    R-CHAR-BACK (if (and (u< (- sp 1) sl) (= (load1 s (- sp 1)) (re-number n))) (re-m (+ n RE-NODE) (- sp 1) open s sl) -1)
    R-SET-BACK (if (and (u< (- sp 1) sl) (re-in? n (load1 s (- sp 1)))) (re-m (+ n RE-SET-NODE) (- sp 1) open s sl) -1)
    R-REP-BACK (re-rep-back n s sp sl open)
    R-BACK-BACK (let (st (re-back-at n s sp sl)) (if (< st 0) -1 (re-m (+ n RE-NODE) st open s sl)))
    ;; the others only ask where they stand
    (if (case (load1 n 0)
          R-BEGIN (= sp 0)
          R-LINE (or (= sp 0) (re-nl (load1 s (- sp 1))))
          R-END (>= sp sl)
          R-LINE-END (or (>= sp sl) (re-nl (load1 s sp)))
          R-EDGE (re-edge? s sp sl)
          R-NO-EDGE (not (re-edge? s sp sl))
          0)
      (re-m (+ n RE-NODE) sp open s sl) -1)))
;; A place in a text isn't below 0: with that known, a way that matched needs no more tests.
(def (re-part n sp) (re-m n (& sp 0xffffffff) 1 (load8 RE-STATE RE-O-S) (load8 RE-STATE RE-O-SL)))
;; A backreference that reads backwards: where its text begins, if it ends at sp; sp itself when its group is unset; -1 when it differs.
(def (re-back-at n s sp sl)
  (let (g (re-number n) from (re-cs g) many (- (re-ce g) from) st (- sp many))
    (if (or (< from 0) (< many 0)) sp
      (if (and (>= st 0) (rec same (k 0) (or (= k many) (and (re-alike s (+ from k) (+ st k)) (same (+ k 1)))))) st -1))))
;; A repetition that reads backwards, in a lookbehind: the same choices as the forward one, counted to the left.
(def (re-rep-back n s sp sl open)
  (let (atom (+ n RE-NODE) after (re-behind atom) how (load8 n 8) part (>> how RE-PART) least (- sp (re-number n)) most (& how RE-ANY)
        end (if (< most sp) (- sp most) 0))
    (if (& how RE-FEW)
      (if (!= (re-run-back atom s sp (max end least)) least) -1
        (rec more (p least) (let (r (re-try after part p s sl)) (if (or (>= r 0) (= p end) (= (re-run-back atom s p (- p 1)) p)) r (more (- p 1))))))
      (let (far (re-run-back atom s sp end))
        (if (> far least) -1
          (& how RE-KEEPS) (re-m after far open s sl)
          (rec walk (p far) (if (= p least) (if part (re-called part p) (re-m after p open s sl)) (let (r (re-try after part p s sl)) (if (>= r 0) r (walk (+ p 1)))))))))))
(def (re-no-groups from many)
  (let (at (+ RE-CAPS (<< from 3)))
    (rec go (k 0)
      (if (<= (+ k 4) many)
        (let (p (+ at (<< k 3)))
          (do (store8 p 0 -1) (store8 p 8 -1) (store8 p 16 -1) (store8 p 24 -1) (go (+ k 4))))
        (< k many) (do (store8 (+ at (<< k 3)) 0 -1) (go (+ k 1)))))))

(def (re-fast? (re val)) (and (table? re) (not (compact? re)) (= (load8 re 8) (int (loadv ROOTS R-RE-LAYOUT)))))
(rare (js-re-prog-slow (re val)) val
  (if (and (table? re) (= (meta-of re) (loadv ROOTS R-REGEXP-PROTO))) (raw-get re (name-of "\s#prog")) (val 0)))
(def (js-re-prog (re val)) val
  (if (re-fast? re) (loadv re (+ INSIDE 24)) (js-re-prog-slow re)))
(def (js-re-receiver (re val)) val
  (let (prog (js-re-prog re)) (if (str? prog) prog (bad-receiver))))
(rare (bad-receiver) val
  (thrown (js-error-object (loadv ROOTS R-TYPE-ERROR-PROTO) (str-text "RegExp receiver expected"))))
(rare (js-re-last-get-slow (re val)) val (js-read re (name-of "lastIndex")))
(def (js-re-last-get (re val)) val (if (re-fast? re) (loadv re (+ INSIDE 56)) (js-re-last-get-slow re)))
(rare (js-re-last-set-slow (re val) v) (raw-set re (name-of "lastIndex") (int-word v)))
(def (js-re-last-set (re val) v) (if (re-fast? re) (store8 re (+ INSIDE 56) (int-word v)) (js-re-last-set-slow re v)))

(def (re-one-byte? code)
  (and (= (load1 code 0) R-CHAR) (= (load1 (+ code RE-NODE) 0) R-DONE)))
;; Looks for a match of the program at HEAD in text S from FROM on. Gives where it ends, and its groups in RE-CAPS, or -1.
(def (re-found at end) (do (store8 RE-CAPS 0 at) (store8 RE-CAPS 8 end) end))
(closed (re-skip-set head sp s sl)
  (let (bits (+ head RE-NODE))
    (rec go (p sp)
      (if (>= p sl) sl
        (let (c (load1 s p) w (load8 (+ bits (<< (>> c 6) 3)) 0))
          (if (& (>> w (& c 63)) 1) p (go (+ p 1))))))))
(def (re-seek head from s sl)
  (let (code (+ head RE-SET-NODE))
    (re-no-groups 2 (* 2 (re-groups head)))
    (rec go (sp from)
      ;; the next place from SP on where a match can begin, or -1
      (let (sp (let (raw (load4 head 4) places (& raw 255))
                 (if (& raw RE-FIXED-BIT)
                   (let (off (& (>> raw 12) 15) c (& (>> raw 16) 255) at (+ sp off))
                     (if (>= at sl) -1
                       (let (p (if (& raw RE-CI-BIT) (re-first-ci s at sl c)
                                 (& raw RE-TWO-BIT) (re-first-two s at sl c (& raw 255))
                                 (re-first s at sl c)))
                         (if (< p sl) (- p off) -1))))
                   (> places 1)
                   (let (jumps (- (+ head (load4 head -8)) 256))
                     (rec skip (p (+ sp (- places 1))) (if (>= p sl) -1 (let (far (load1 jumps (load1 s p))) (if far (skip (+ p far)) (- p (- places 1)))))))
                   (or (not places) (and (& raw 256) (= sp 0))) (if (> sp sl) -1 sp)
                   (let (p (if (= (load1 code 0) R-CHAR) (re-first s sp sl (re-number code)) (re-skip-set head sp s sl)))
                     (if (< p sl) p (and (& raw 512) (= p sl)) p -1)))))
        (if (< sp 0) -1
          (let (end (re-m code sp 1 s sl))
            (if (>= end 0) (re-found sp end)
              (or (= (load1 code 0) R-BEGIN) (& (load4 head 8) RE-STICKY)) -1
              (go (+ sp 1)))))))))
(closed (scan-byte-ci-long p end low)
  (let (d (* low SWAR-ONES))
    (rec go4 (p p)
      (if (<= (+ p 32) end)
        (let (z0 (zero-bytes (^ (| (load8 p 0) 0x2020202020202020) d))
              z1 (zero-bytes (^ (| (load8 p 8) 0x2020202020202020) d))
              z2 (zero-bytes (^ (| (load8 p 16) 0x2020202020202020) d))
              z3 (zero-bytes (^ (| (load8 p 24) 0x2020202020202020) d)))
          (if (not (& (| (| z0 z1) (| z2 z3)) SWAR-HIGH)) (go4 (+ p 32))
            (swar-hit4 p z0 z1 z2 z3)))
        (rec go1 (p p)
          (if (<= (+ p 8) end)
            (let (hits (& (zero-bytes (^ (| (load8 p 0) 0x2020202020202020) d)) SWAR-HIGH))
              (if (not hits) (go1 (+ p 8)) (+ p (>> (ctz hits) 3))))
            (= p end) end
            (= (| (load1 p 0) 32) low) p
            (go1 (+ p 1))))))))
(def (re-first-ci s from sl low)
  (if (>= (- sl from) 16) (- (scan-byte-ci-long (+ s from) (+ s sl) low) s)
    (rec go (p from) (if (or (>= p sl) (= (| (load1 s p) 32) low)) p (go (+ p 1))))))
(def (re-whole head from) (re-seek head (& from 0xffffffff) (load8 RE-STATE RE-O-S) (load8 RE-STATE RE-O-SL)))
(closed (re-search (prog val) (str val) from)
  (let (end (if (wide? str) (re-search-wide prog str from) (re-search-bytes prog str from)))
    (do (if (>= end 0) (do (store8 ROOTS R-LAST-AT (int-word (re-cs 0))) (store8 ROOTS R-LAST-TEXT str) (store8 ROOTS R-LAST-PROG prog))) end)))
(def (re-search-bytes (prog val) (str val) from)
  (let (head (+ (int prog) BYTES) sl (str-len str) s (+ (int str) BYTES) whole (load4 prog RE-CODE))
    (store8 RE-STATE RE-O-S s) (store8 RE-STATE RE-O-SL sl) (store8 RE-STATE RE-O-NG (re-groups head)) (store8 RE-STATE RE-O-FLAGS (load4 head 8))
    (if (> from sl) -1 whole (call whole from) (re-seek head from s sl))))
(closed (re-search-wide (prog val) (str val) from)
  (let (seen (seen-by prog str) at (if (load4 seen 12) (kind-places seen (units str)) 0))
    (store8 RE-REAL 0 (int str)) (store8 RE-STANDS 0 at)
    (if (not at) (re-search-bytes prog seen from)
      (let (end (re-search-bytes prog seen (rec go (lo 0 hi (str-len seen)) (if (>= lo hi) lo (let (m (>> (+ lo hi) 1)) (if (< (load4 at (<< m 2)) from) (go (+ m 1) hi) (go lo m)))))))
        (if (< end 0) end
          (do (rec go (c 0) (if (<= c (+ (* 2 (load8 RE-STATE RE-O-NG)) 1)) (let (p (nth RE-CAPS c) k (load8 p 0)) (do (if (>= k 0) (store8 p 0 (load4 at (<< k 2)))) (go (+ c 1))))))
              (load4 at (<< end 2))))))))
;; RegExp.lastMatch and the like: the last match is found once more. N is a group, or -1 what stands before it, -2 behind it, -3 the text, -4 its last group.
(closed (js-last (f val) (self val) (n val)) val
  (let (str (do (only-at-run) (loadv ROOTS R-LAST-TEXT)) n (int-of n))
    (if (= str 0) (empty-str) (= n -3) str
      (let (end (re-search (loadv ROOTS R-LAST-PROG) str (int-of (loadv ROOTS R-LAST-AT))) groups (load8 RE-STATE RE-O-NG) sl (units str) n (if (= n -4) (if groups groups 99) n))
        (if (= n -1) (re-sub str 0 (re-cs 0) sl) (= n -2) (re-sub str end (- sl end) sl) (> n groups) (empty-str)
          (let (cs (re-cs n) ce (re-ce n)) (if (and (>= cs 0) (>= ce cs)) (re-sub str cs (- ce cs) sl) (empty-str))))))))

(def (re-flags-of (fs val))
  (let (n (if (str? fs) (str-len fs) 0))
    (rec go (i 0 fl 0)
      (if (>= i n) fl
        (let (c (str-byte fs i) bit (case c 'd' RE-INDICES 'g' RE-G 'i' RE-I 'm' RE-M 's' RE-DOTALL 'u' RE-UNICODE 'y' RE-STICKY 0))
          (if (or (= bit 0) (& fl bit)) (int (thrown (js-error-object (loadv ROOTS R-SYNTAX-PROTO) (str-text "Invalid flags supplied to RegExp constructor"))))
            (go (+ i 1) (| fl bit))))))))
;; The flags in the order of Node's `flags`: d g i m s u y.
;; Nearly always none or one, and a single letter is a text that is there.
(def (re-flag k) val (letter (load1 (+ "gimsuyd" 8 k) 0)))
(def (re-flags-text fl) val
  (if (= fl 0) (empty-str) (= (& fl (- fl 1)) 0) (re-flag (popcount (- fl 1)))
    (rec go (k 0 b (if (& fl RE-INDICES) (append-all (text-buffer) (re-flag 6)) (text-buffer)))
      (if (< k 6) (go (+ k 1) (if (& fl (<< 1 k)) (append-all b (re-flag k)) b)) (text-done b)))))

(def (js-prog-flags (p val)) (if (str? p) (load4 (+ (int p) BYTES) 8) 0))
(def (js-re-flags (re val)) (js-prog-flags (js-re-prog re)))
(def (js-re-source (re val)) val (js-text (js-read re (name-of "source")) 0))
(def (js-is-re (x val)) (str? (js-re-prog x)))

(closed (js-re-layout) val
  (let (old (loadv ROOTS R-RE-LAYOUT))
    (if (!= old 0) old
      (let (l (loadv ROOTS R-EMPTY)
            l (layout-sure l (name-of "source"))
            l (layout-with l (name-of "flags"))
            l (layout-with l (name-of "\s#prog"))
            l (layout-with l (name-of "global"))
            l (layout-with l (name-of "ignoreCase"))
            l (layout-with l (name-of "multiline"))
            l (layout-with l (name-of "lastIndex"))
            l (layout-with l (name-of "dotAll"))
            l (layout-with l (name-of "sticky"))
            l (layout-with l (name-of "hasIndices"))
            l (layout-with l (name-of "unicode")))
        (store8 ROOTS R-RE-LAYOUT l) (holds-any l)))))
(closed (js-re-arr-layout) val
  (let (old (loadv ROOTS R-RE-ARR-LAYOUT))
    (if (!= old 0) old
      (let (l (loadv ROOTS R-EMPTY)
            l (layout-sure l (name-of "index"))
            l (layout-with l (name-of "input"))
            l (layout-with l (js-length)))
        (store8 ROOTS R-RE-ARR-LAYOUT l) (holds-any l)))))

(def (re-sub (s val) from n sl) val (if (and (= from 0) (= n sl)) s (units-part s from n)))
(closed (js-re-make-array (arr-proto val) (str val) ng) val
  (let (a (table-with-both HEAP (js-re-arr-layout) (+ ng 1)) list (list-of a) sl (units str) at (do (if (table? arr-proto) (meta-set a arr-proto)) (slot-here a 0)))
    (put-known at 1 (int-word (re-cs 0)))
    (put-known at 2 str)
    (put-known at 3 (int-word (+ ng 1)))
    (rec go (g 0 len 0 beyond 0)
      (if (<= g ng)
        (let (cs (re-cs g) ce (re-ce g) v (if (and (>= cs 0) (>= ce cs)) (re-sub str cs (- ce cs) sl) (val 0)))
          (at-set list (+ g 1) v)
          (go (+ g 1) (if (and (= g len) (!= v 0)) (+ len 1) len) (or beyond (and (!= g len) (!= v 0)))))
        (do (store4 list 8 len) (if beyond (store4 list 12 (| (load4 list 12) (| BEYOND KEYS-AHEAD)))))))
    a))

(closed (js-make-re (re-proto val) (pat val) (flags val) (prog val)) val
  (let (made (str? prog)
        pre (!= prog 0)
        is-re (if pre 0 (js-is-re pat))
        p (if pre pat is-re (js-re-source pat) (= pat 0) (str-text "") (js-text pat 0))
        fl (if made (load4 (+ (int prog) BYTES) 8) pre (js-integer prog) (re-flags-of (if (= flags 0) (if is-re (js-text (js-read pat (name-of "flags")) 0) (str-text "")) (js-text flags 0))))
        code (if made prog (re-program-of p fl))
        text (re-flags-text fl) re (lua-table (js-re-layout) (val 0))
        ;; Both may make others, and then the object moves: only now is it known where it lies.
        at (do (if (table? re-proto) (meta-set re re-proto)) (slot-here re 0)))
    (put-known at 1 p)
    (put-known at 2 text)
    (put-known at 3 code)
    (put-known at 4 (lua-bool (& fl RE-G)))
    (put-known at 5 (lua-bool (& fl RE-I)))
    (put-known at 6 (lua-bool (& fl RE-M)))
    (put-known at 7 (int-word 0))
    (put-known at 8 (lua-bool (& fl RE-DOTALL)))
    (put-known at 9 (lua-bool (& fl RE-STICKY)))
    (put-known at 10 (lua-bool (& fl RE-INDICES)))
    (put-known at 11 (lua-bool (& fl RE-UNICODE)))
    re))

;; A literal: PROG is its program or, until that is needed, its flags.
(apart (js-pattern (f val) (self val) (pat val) (prog val)) val (js-make-re (loadv ROOTS R-REGEXP-PROTO) pat (val 0) prog))
(apart (js-new-regexp (f val) (l val)) val
  (js-make-re (loadv f 24) (lua-pick l 1) (lua-pick l 2) (lua-pick l 3)))

(def (js-re-exec-fast (re val) (str val)) val
  (let (prog (loadv re (+ INSIDE 24)) fl (js-prog-flags prog)
        gs (& fl (| RE-G RE-STICKY))
        lv (if gs (loadv re (+ INSIDE 56)) (int-word 0))
        li (if gs (if (small? lv) (max 0 (int48 lv)) (max 0 (js-integer lv))) 0)
        end (if (> li (units str)) -1 (re-search prog str li)))
    (if (< end 0)
      (do (if gs (if (small? lv) (store8 re (+ INSIDE 56) (int-word 0)) (js-re-last-set re 0))) (val JS-NULL))
      (let (a (do (if gs (if (small? lv) (store8 re (+ INSIDE 56) (int-word end)) (js-re-last-set re end)))
                  (js-re-make-array (loadv ROOTS R-ARRAY-PROTO) str (load8 RE-STATE RE-O-NG))))
        (if (or (& fl RE-INDICES) (& (load4 (+ (int prog) BYTES) 4) RE-NAMES-BIT))
          (js-re-named re str a) a)))))
(apart (js-re-exec (f val) (re val) (s val)) val
  (if (and (re-fast? re) (str? s)) (js-re-exec-fast re s)
    (let (prog (js-re-receiver re) str (js-text s 0) fl (js-prog-flags prog)
          li (if (& fl (| RE-G RE-STICKY)) (max 0 (js-integer (js-re-last-get re))) 0)
          end (if (> li (units str)) -1 (re-search prog str li)))
      (if (< end 0)
        (do (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re 0)) (val JS-NULL))
        (let (a (do (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re end))
                    (js-re-make-array (loadv ROOTS R-ARRAY-PROTO) str (load8 RE-STATE RE-O-NG))))
          (if (or (& fl RE-INDICES) (& (load4 (+ (int prog) BYTES) 4) RE-NAMES-BIT))
            (js-re-named re str a) a))))))

(apart (js-re-test (f val) (re val) (s val)) val
  (if (and (re-fast? re) (str? s))
    (let (prog (loadv re (+ INSIDE 24)) fl (js-prog-flags prog)
          gs (& fl (| RE-G RE-STICKY))
          lv (if gs (loadv re (+ INSIDE 56)) (int-word 0))
          li (if gs (if (small? lv) (max 0 (int48 lv)) (max 0 (js-integer lv))) 0)
          end (if (> li (units s)) -1 (re-search prog s li)))
      (if gs (let (nv (if (< end 0) 0 end)) (if (small? lv) (store8 re (+ INSIDE 56) (int-word nv)) (js-re-last-set re nv))))
      (lua-bool (>= end 0)))
    (let (prog (js-re-receiver re) str (js-text s 0) fl (js-prog-flags prog)
          li (if (& fl (| RE-G RE-STICKY)) (max 0 (js-integer (js-re-last-get re))) 0)
          end (if (> li (units str)) -1 (re-search prog str li)))
      (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re (if (< end 0) 0 end)))
      (lua-bool (>= end 0)))))

;; lastIndex after a match with g or y: the end of the match, or 0 when there is none.
(def (js-re-note (re val) fl end) val (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re (if (< end 0) 0 end))))
;; Where a match that is not global begins: lastIndex when it is sticky, which then takes the end of the match.
(def (js-re-start (re val) (str val) fl)
  (if (& fl RE-STICKY) (let (from (max 0 (js-integer (js-re-last-get re)))) (do (js-re-note re fl (re-search (js-re-prog re) str from)) from)) 0))
(apart (js-str-match (f val) (l val)) val
  (let (str (js-text (lua-first l) 0) arg (lua-pick l 1)
        re (if (js-is-re arg) arg (js-make-re (loadv f 24) arg (val 0) (val 0)))
        prog (js-re-prog re) fl (js-prog-flags prog))
    (if (not (& fl RE-G))
      (let (end (re-search prog str (js-re-start re str fl)))
        (if (< end 0) (val JS-NULL) (js-re-named re str (js-re-make-array (loadv ROOTS R-ARRAY-PROTO) str (load8 RE-STATE RE-O-NG)))))
      (let (a (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)) sl (units str))
        (if (& fl RE-STICKY) (js-re-note re fl -1))
        (let (cnt (rec go (pos 0 n 0)
                    (if (> pos sl) n
                      (let (end (re-search prog str pos))
                        (if (< end 0) n
                          (let (cs (re-cs 0) ce (re-ce 0))
                            (raw-set a (int-word n) (units-part str cs (- ce cs)))
                            (go (if (= ce cs) (+ ce 1) ce) (+ n 1))))))))
          (if (= cnt 0) (val JS-NULL) (js-sized a cnt)))))))

(apart (js-str-search (f val) (l val)) val
  (let (str (js-text (lua-first l) 0) arg (lua-pick l 1)
        re (if (js-is-re arg) arg (js-make-re (loadv f 24) arg (val 0) (val 0)))
        end (re-search (js-re-prog re) str 0))
    (int-word (if (< end 0) -1 (re-cs 0)))))

;; The group whose name is the n bytes at a of repl, in the names of re; 0 when there is none. Reads the names from the source again.
(def (js-re-name-group (re val) (repl val) a n)
  (let (src (js-re-source re) name (bytes-written (units-part repl a n) 1))
    (do (re-read src (js-re-flags re))
        (let (g (re-name-group (+ (int name) BYTES) 0 (str-len name))) (if (< g 0) 0 g)))))
;; match.groups: an object from each name of the pattern to what its group holds. Only a pattern with names has one.
(def (js-re-has-names (re val)) (!= 0 (& (load4 (+ (int (js-re-prog re)) BYTES) 4) RE-NAMES-BIT)))
;; [start, end] of a group, as an array.
(def (js-re-pair cs ce) val
  (let (p (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)))
    (raw-set p (int-word 0) (int-word cs)) (raw-set p (int-word 1) (int-word ce)) (js-sized p 2)))
;; The groups of the last match, by name: what each group holds, or its [start, end] when pairs.
(closed (js-re-groups-of (re val) (str val) pairs) val
  (let (src (bytes-written (js-re-source re) 1) obj (new-table))
    (do (re-read src (js-re-flags re)))
    (rec go (k 0)
      (if (< k (load8 RE-NAME-COUNT 0))
        (let (at (+ RE-NAME-LIST (* 24 k)) g (load8 at 0) cs (re-cs g) ce (re-ce g))
          (do (raw-set obj (named (utf8-part src (load8 at 8) (load8 at 16)))
                       (if (and (>= cs 0) (>= ce cs)) (if pairs (js-re-pair cs ce) (units-part str cs (- ce cs))) (val 0)))
              (go (+ k 1))))))
    obj))
;; The indices of the last match with flag d: [start, end] for each group, and groups by name.
(closed (js-re-indices (re val) (str val)) val
  (let (ng (load8 RE-STATE RE-O-NG) ix (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)))
    (rec go (g 0) (if (<= g ng) (do (raw-set ix (int-word g) (if (and (>= (re-cs g) 0) (>= (re-ce g) (re-cs g))) (js-re-pair (re-cs g) (re-ce g)) (val 0))) (go (+ g 1)))))
    (js-sized ix (+ ng 1))
    (if (js-re-has-names re) (raw-set ix (name-of "groups") (js-re-groups-of re str 1)))
    ix))
;; What a match array has beyond its entries: groups with names, indices with flag d.
(closed (js-re-named (re val) (str val) (a val)) val
  (do (if (js-re-has-names re) (raw-set a (name-of "groups") (js-re-groups-of re str 0)))
      (if (& (js-re-flags re) RE-INDICES) (raw-set a (name-of "indices") (js-re-indices re str)))
      a))

(closed (js-re-expand (buf val) (str val) (repl val) cs ce ng (re val)) val
  (let (rn (units repl) sl (units str))
    (rec go (i 0 b buf)
      (if (>= i rn) b
        (let (c (unit-at repl i))
          (if (and (= c '$') (< (+ i 1) rn))
            (let (nc (unit-at repl (+ i 1)))
              (if (= nc '$') (go (+ i 2) (append-text b repl i 1))
                (= nc '&') (go (+ i 2) (append-text b str cs (- ce cs)))
                (= nc 96) (go (+ i 2) (append-text b str 0 cs))
                (= nc 39) (go (+ i 2) (append-text b str ce (- sl ce)))
                (and (= nc '<') (!= re 0)) (let (cl (rec close (k (+ i 2)) (if (or (>= k rn) (= (unit-at repl k) '>')) k (close (+ k 1)))) g (js-re-name-group re repl (+ i 2) (- cl (+ i 2))))
                  (if (>= cl rn) (go (+ i 1) (append-text b repl i 1))
                    (go (+ cl 1) (if (> g 0)
                                   (if (and (>= (re-cs g) 0) (>= (re-ce g) (re-cs g))) (append-text b str (re-cs g) (- (re-ce g) (re-cs g))) b)
                                   ;; a name the pattern doesn't have gives nothing, unless the pattern has no names at all
                                   (if (& (load4 (+ (int (js-re-prog re)) BYTES) 4) RE-NAMES-BIT) b (append-text b repl i (+ (- cl i) 1)))))))
                (and (re-digit nc) (> nc '0') (<= (- nc '0') ng))
                  (let (g (- nc '0') gs (re-cs g) ge (re-ce g))
                    (go (+ i 2) (if (and (>= gs 0) (>= ge gs)) (append-text b str gs (- ge gs)) b)))
                (go (+ i 1) (append-text b repl i 1))))
            (go (+ i 1) (append-text b repl i 1))))))))

;; What a function gives in place of a match: it gets the match, its groups, where it stands and the text.
(closed (js-re-answer (f val) (str val) ng (re val)) val
  (let (named (and (table? re) (js-re-has-names re)) n (+ ng (if named 5 4)) a (fresh-list n))
    ;; Each group takes room, so the collector may look at the list in between. Its first place stays empty: nobody is `this`.
    (rec go (k 0) (if (< k n) (do (list-put a k (val 0)) (go (+ k 1)))))
    (rec go (g 0) (if (<= g ng) (do (list-put a (+ g 1) (if (and (>= (re-cs g) 0) (>= (re-ce g) (re-cs g))) (units-part str (re-cs g) (- (re-ce g) (re-cs g))) (val 0))) (go (+ g 1)))))
    (list-put a (+ ng 2) (int-word (re-cs 0))) (list-put a (+ ng 3) str)
    (if named (list-put a (+ ng 4) (js-re-groups-of re str 0)))
    (js-text (lua-first (lua-call-list f a)) 0)))
(def (str-splice (str val) cs ce (rstr val)) val
  (let (sl (units str) rn (units rstr) tail (- sl ce))
    (if (and (= rn 0) (= cs 0)) (units-part str ce tail)
      (and (= rn 0) (= tail 0)) (units-part str 0 cs)
      (either-wide? str rstr) (text-done (append-text (append-all (append-text (text-buffer) str 0 cs) rstr) str ce tail))
      (let (r (str-room (+ cs rn tail)))
        (bytes-in r 0 str 0 cs) (bytes-in r cs rstr 0 rn) (bytes-in r (+ cs rn) str ce tail)
        r))))
(apart (js-re-glob-plain (prog val) (str val) sl (rstr val) empty start) val
  (known-as K-STR
    (let (end0 (if (> start sl) -1 (re-search prog str start)))
      (if (< end0 0) str
        (let (cs0 (re-cs 0) ce0 (re-ce 0))
          (if (and empty (= ce0 cs0))
            (if (>= ce0 sl) str
              (rec go (pos (+ ce0 1) b (val 0))
                (if (> pos sl) (if (= b 0) str (text-done b))
                  (let (end (re-search prog str pos))
                    (if (< end 0) (if (= b 0) str (text-done (if (< pos sl) (append-text b str pos (- sl pos)) b)))
                      (let (cs (re-cs 0) ce (re-ce 0))
                        (if (and (= b 0) (= ce cs))
                          (if (< ce sl) (go (+ ce 1) b) str)
                          (let (from (if (= b 0) 0 pos)
                                b (if (= b 0) (text-buffer) b)
                                b (if (> cs from) (append-text b str from (- cs from)) b))
                            (if (= ce cs)
                              (if (< ce sl) (go (+ ce 1) (append-text b str ce 1)) (text-done b))
                              (go ce b))))))))))
            (let (pos1 (if (= ce0 cs0) (+ ce0 1) ce0)
                  end1 (if (> pos1 sl) -1 (re-search prog str pos1)))
              (if (< end1 0) (str-splice str cs0 ce0 rstr)
                (let (cs1 (re-cs 0) ce1 (re-ce 0))
                  (if (and empty (= cs0 0) (= ce1 sl) (>= cs1 ce0))
                    (units-part str ce0 (- cs1 ce0))
                    (let (b (text-buffer)
                          b (if (> cs0 0) (append-text b str 0 cs0) b)
                          b (if empty b (append-all b rstr))
                          b (if (> cs1 ce0) (append-text b str ce0 (- cs1 ce0)) b)
                          b (if empty b (append-all b rstr)))
                      (rec go (pos (if (= ce1 cs1) (if (< ce1 sl) (+ ce1 1) (+ sl 1)) ce1)
                               b (if (and (= ce1 cs1) (< ce1 sl)) (append-text b str ce1 1) b))
                        (if (> pos sl) (text-done b)
                          (let (end (re-search prog str pos))
                            (if (< end 0) (text-done (if (< pos sl) (append-text b str pos (- sl pos)) b))
                              (let (cs (re-cs 0) ce (re-ce 0)
                                    b (if (> cs pos) (append-text b str pos (- cs pos)) b)
                                    b (if empty b (append-all b rstr)))
                                (if (= ce cs)
                                  (if (< ce sl) (go (+ ce 1) (append-text b str ce 1)) (text-done b))
                                  (go ce b))))))))))))))))))
(apart (js-str-replace (f val) (self val) (pat-arg val) (repl val)) val
  (let (str (js-text self 0) sl (units str)
        str-repl (str? repl)
        is-fn (if str-repl 0 (function-object? repl))
        rstr (if str-repl repl is-fn (val 0) (js-text repl 0))
        empty (and (not is-fn) (= (units rstr) 0))
        prog (if (table? pat-arg) (js-re-prog pat-arg) (val 0)))
    (if (str? prog)
      (let (fl (load8 (+ (int prog) BYTES) 8) glob (& fl RE-G) code (+ (int prog) BYTES RE-SET-NODE))
        (if (and glob empty (re-one-byte? code) (not (wide? str)))
          (do (if (& fl RE-STICKY) (js-re-note pat-arg fl -1)) (without-byte str (re-number code)))
          (let (has-dollar (and (not is-fn) (not empty) (>= (text-in rstr (letter '$') 0) 0))
                start (if (& fl RE-STICKY) (if glob (do (js-re-note pat-arg fl -1) 0) (js-re-start pat-arg str fl)) 0))
            (if (and (not glob) (not is-fn) (not has-dollar))
              (let (end (re-search prog str start))
                (if (< end 0) str (str-splice str (re-cs 0) (re-ce 0) rstr)))
              (and glob (not is-fn) (not has-dollar))
              (js-re-glob-plain prog str sl rstr empty start)
              (rec go (pos start b (val 0))
            (if (> pos sl) (if (= b 0) str (text-done b))
              (let (end (re-search prog str pos))
                (if (< end 0) (if (= b 0) str (text-done (if (< pos sl) (append-text b str pos (- sl pos)) b)))
                  (let (cs (re-cs 0) ce (re-ce 0))
                    (if (and empty (= b 0) (= ce cs))
                      (if (and glob (< ce sl)) (go (+ ce 1) b) str)
                      (let (ng (load8 RE-STATE RE-O-NG)
                            from (if (= b 0) 0 pos)
                            b (if (= b 0) (text-buffer) b)
                            b (if (> cs from) (append-text b str from (- cs from)) b)
                            b (if is-fn (append-all b (js-re-answer repl str ng pat-arg))
                                has-dollar (js-re-expand b str rstr cs ce ng pat-arg)
                                empty b
                                (append-all b rstr)))
                        (if (not glob) (text-done (if (< ce sl) (append-text b str ce (- sl ce)) b))
                          (if (= ce cs)
                            (if (< ce sl) (go (+ ce 1) (append-text b str ce 1)) (text-done b))
                            (go ce b))))))))))))))
      (let (needle (js-text pat-arg 0) nl (units needle) at (text-in str needle 0))
        (if (< at 0) str
          (and (not is-fn) (< (text-in rstr (letter '$') 0) 0)) (str-splice str at (+ at nl) rstr)
          (let (b (if (> at 0) (append-text (text-buffer) str 0 at) (text-buffer))
                b (do (store8 RE-CAPS 0 at) (store8 RE-CAPS 8 (+ at nl)) (if is-fn (append-all b (js-re-answer repl str 0 (val 0))) (js-re-expand b str rstr at (+ at nl) 0 (val 0)))))
            (text-done (if (< (+ at nl) sl) (append-text b str (+ at nl) (- sl (+ at nl))) b))))))))

(apart (js-str-replace-void (f val) (self val) (pat-arg val) (repl val)) val
  (if (and (not (str? repl)) (function-object? repl)) (js-str-replace f self pat-arg repl)
    (let (str (js-text self 0) sl (units str)
          _ (if (not (str? repl)) (js-text repl 0))
          prog (if (table? pat-arg) (js-re-prog pat-arg) (val 0)))
      (if (str? prog)
        (let (fl (load8 (+ (int prog) BYTES) 8) glob (& fl RE-G)
              start (if (& fl RE-STICKY) (if glob (do (js-re-note pat-arg fl -1) 0) (js-re-start pat-arg str fl)) 0))
          (if (not glob)
            (let (end (re-search prog str start))
              (if (& fl RE-STICKY) (js-re-note pat-arg fl (if (< end 0) -1 end))))
            (rec go (pos start)
              (if (<= pos sl)
                (let (end (re-search prog str pos))
                  (if (>= end 0) (go (if (= (re-ce 0) (re-cs 0)) (+ (re-ce 0) 1) (re-ce 0))))))))
          (val 0))
        (do (if (not (str? pat-arg)) (js-text pat-arg 0)) (val 0))))))

;; A match that is empty where the last part ended says nothing. What the groups hold stands between the parts.
(apart (js-split-re (a val) (s val) (re val) limit) val
  (let (sl (units s) prog (js-re-prog re)
        put (rec go (from 0 at 0 n 0)
              (if (>= n limit) n
                (let (end (if (and (>= at sl) (> sl 0)) -1 (re-search prog s at)) cs (re-cs 0))
                  (if (or (< end 0) (and (>= cs sl) (> sl 0))) (do (raw-set a (int-word n) (units-part s from (- sl from))) (+ n 1))
                    (= end from) (if (= sl 0) n (go from (+ at 1) n))
                    (let (ng (load8 RE-STATE RE-O-NG))
                      (raw-set a (int-word n) (units-part s from (- cs from)))
                      (go end end
                        (rec groups (g 1 n (+ n 1))
                          (if (or (> g ng) (>= n limit)) n
                            (do (raw-set a (int-word n) (if (>= (re-ce g) (max 0 (re-cs g))) (units-part s (re-cs g) (- (re-ce g) (re-cs g))) (val 0))) (groups (+ g 1) (+ n 1))))))))))))
    (js-sized a put)))
;; RegExp.escape: signs that mean something get a backslash, what could belong to what stands in front of it its number.
(def (hex-of n) (+ n (if (< n 10) '0' 87)))
(def (hex-2 (out val) c) val (append-byte (append-byte out (hex-of (>> c 4))) (hex-of (& c 15))))
(def (escaped (out val) c) val (hex-2 (append-byte (append-byte out 92) 'x') c))
(closed (js-escape (f val) (self val) (s val)) val
  (rec go (i 0 out (text-buffer))
    (if (>= i (units s)) (text-done out)
      (let (c (unit-at s i) short (case c 9 't' 10 'n' 11 'v' 12 'f' 13 'r' 0))
        (if (and (> c 127) (not (two-units? (code-at s i))) (or (js-white c) (= (& c 0xf800) 0xd800))) (go (+ i 1) (if (< c 256) (escaped out c) (hex-2 (hex-2 (append-byte (append-byte out 92) 'u') (>> c 8)) (& c 255))))
          (> c 127) (let (n (+ 1 (two-units? (code-at s i)))) (go (+ i n) (append-text out s i n)))
          short (go (+ i 1) (append-byte (append-byte out 92) short))
          (or (and (= i 0) (u< (- (| c 32) 'a') 26)) (and (= i 0) (digit? c)) (= c ' ') (one-of-signs? c ",-=<>#&!%:;@~'`\"")) (go (+ i 1) (escaped out c))
          (go (+ i 1) (append-byte (if (one-of-signs? c "^$\\.*+?()[]{}|/") (append-byte out 92) out) c)))))))
(def (one-of-signs? c signs) (rec go (i 0) (and (< i (load8 signs 0)) (or (= (load1 (+ signs 8 i) 0) c) (go (+ i 1))))))
