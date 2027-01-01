;; REGULAR EXPRESSIONS IN JAVASCRIPT. A pattern is read once, when its object is made, into a small program: nodes of 16 bytes with what they do, a number and
;; how far it is to another node. Matching walks that program and never looks at the pattern again. Nothing is allocated while it runs, so texts don't move.
(def RE-GROUPS 1024)
(room RE-CAPS (* 16 RE-GROUPS))    ; where each group begins and ends, or -1
(room RE-MARKS (* 8 RE-GROUPS))    ; where the round of each loop began
(room RE-MADE (<< 1 18)) (room RE-MADE-AT 8) (room RE-LOOPS 8)
(room RE-FLAGS 8) (room RE-NG 8)
(room RE-BACK 8)   ; 1 while the pattern of a lookbehind is read: its reading nodes go from right to left
(room RE-HAS-NAMES 8) (room RE-NAME-COUNT 8) (room RE-NAME-LIST (* 24 RE-GROUPS))   ; per named group: number, where its name begins, its length
(room RE-P 8) (room RE-PL 8)
(room RE-S 8) (room RE-SL 8)
(def RE-G 1) (def RE-I 2) (def RE-M 4) (def RE-DOTALL 8) (def RE-UNICODE 16) (def RE-STICKY 32) (def RE-INDICES 64)
(def R-DONE 0) (def R-CHAR 1) (def R-SET 2) (def R-REP 3) (def R-TRY 4) (def R-LAZY 5) (def R-JUMP 6) (def R-SAVE 7) (def R-MARK 8) (def R-MOVED 9)
(def R-LOOK 10) (def R-BACK 11) (def R-BEGIN 12) (def R-LINE 13) (def R-END 14) (def R-LINE-END 15) (def R-EDGE 16) (def R-NO-EDGE 17)
(def R-CHAR-BACK 18) (def R-SET-BACK 19) (def R-REP-BACK 20) (def R-BACK-BACK 21) (def R-UNSET 22)   ; the reading kinds of a lookbehind, read from right to left
(def RE-NODE 16) (def RE-SET-NODE 48)   ; a set has a bit for each byte behind it
(def RE-NAMES-BIT 1024)   ; in the program's raw word: some group has a name

(def (re-cs g) (load8 (+ RE-CAPS (<< g 4)) 0))
(def (re-ce g) (load8 (+ RE-CAPS (<< g 4)) 8))
(def (re-pb i) (load1 (load8 RE-P 0) i))
(def (re-fold c) (if (and (& (load8 RE-FLAGS 0) RE-I) (u< (- c 'A') 26)) (+ c 32) c))
(def (re-eq a b) (= (re-fold a) (re-fold b)))
(def (re-digit c) (u< (- c '0') 10))
(def (re-word c) (or (re-digit c) (u< (- (| c 32) 'a') 26) (= c '_')))
(def (re-space c) (or (= c ' ') (= c 9) (= c 10) (= c 11) (= c 12) (= c 13)))
(def (re-nl c) (or (= c 10) (= c 13)))
(def (re-hex c) (if (re-digit c) (- c '0') (u< (- (| c 32) 'a') 6) (+ (- (| c 32) 'a') 10) -1))

;; Returns decoded escape char at index i (after '\'); stores next index in RE-ESC-NEXT.
(room RE-ESC-NEXT 8)
(def (re-esc-char i pe)
  (let (c (re-pb i))
    (store8 RE-ESC-NEXT 0 (+ i 1))
    (case c
      'n' 10 'b' 8 'r' 13 't' 9 'f' 12 'v' 11 '0' 0
      'x' (if (<= (+ i 3) pe)
            (let (h1 (re-hex (re-pb (+ i 1))) h2 (re-hex (re-pb (+ i 2))))
              (if (and (>= h1 0) (>= h2 0)) (do (store8 RE-ESC-NEXT 0 (+ i 3)) (| (<< h1 4) h2)) c)) c)
      'u' (if (<= (+ i 5) pe)
            (let (h1 (re-hex (re-pb (+ i 1))) h2 (re-hex (re-pb (+ i 2)))
                  h3 (re-hex (re-pb (+ i 3))) h4 (re-hex (re-pb (+ i 4))))
              (if (and (>= h1 0) (>= h2 0) (>= h3 0) (>= h4 0))
                (do (store8 RE-ESC-NEXT 0 (+ i 5)) (& (| (<< h1 12) (<< h2 8) (<< h3 4) h4) 255)) c)) c)
      c)))


(def (re-esc-class esc c)
  (case esc
    'd' (re-digit c) 'D' (not (re-digit c))
    'w' (re-word c) 'W' (not (re-word c))
    's' (re-space c) 'S' (not (re-space c))
    -1))

;; Find end index of [...] starting at '[' index i.
(def (re-class-end i pe)
  (rec go (p (+ i 1))
    (if (>= p pe) pe
      (let (c (re-pb p))
        (if (and (= c 92) (< (+ p 1) pe)) (go (+ p 2))
          (= c ']') (+ p 1)
          (go (+ p 1)))))))

;; Find matching ')' index for '(' at index i.
(def (re-paren-end i pe)
  (rec go (p (+ i 1) d 1)
    (if (>= p pe) pe
      (let (c (re-pb p))
        (if (and (= c 92) (< (+ p 1) pe)) (go (+ p 2) d)
          (= c '[') (go (re-class-end p pe) d)
          (= c '(') (go (+ p 1) (+ d 1))
          (= c ')') (if (= d 1) p (go (+ p 1) (- d 1)))
          (go (+ p 1) d))))))

;; Find next top-level '|' in [p, pe), or pe.
(def (re-find-bar p pe)
  (rec go (i p d 0)
    (if (>= i pe) pe
      (let (c (re-pb i))
        (if (and (= c 92) (< (+ i 1) pe)) (go (+ i 2) d)
          (= c '[') (go (re-class-end i pe) d)
          (= c '(') (go (+ i 1) (+ d 1))
          (= c ')') (go (+ i 1) (max 0 (- d 1)))
          (and (= d 0) (= c '|')) i
          (go (+ i 1) d))))))

;; Count capturing group index of '(' at index gpos within the whole pattern.
(def (re-group-num gpos)
  (rec go (i 0 n 1)
    (if (>= i gpos) n
      (let (c (re-pb i))
        (if (and (= c 92) (< (+ i 1) gpos)) (go (+ i 2) n)
          (= c '[') (go (re-class-end i (load8 RE-PL 0)) n)
          (= c '(') (if (re-capture? i (load8 RE-PL 0)) (go (+ i 1) (+ n 1)) (go (+ i 1) n))
          (go (+ i 1) n))))))
;; A '(' that makes a group: not (?: (?= (?! (?<= (?<!. A named group is (?<name>.
(def (re-capture? i pe)
  (or (>= (+ i 1) pe) (!= (re-pb (+ i 1)) '?')
      (and (< (+ i 3) pe) (= (re-pb (+ i 2)) '<') (!= (re-pb (+ i 3)) '=') (!= (re-pb (+ i 3)) '!'))))
(def (re-named? i pe) (and (< (+ i 2) pe) (= (re-pb (+ i 1)) '?') (= (re-pb (+ i 2)) '<')))
;; Where the name of a group that begins at j ends: at its '>'.
(def (re-name-close j pe) (rec go (k j) (if (or (>= k pe) (= (re-pb k) '>')) k (go (+ k 1)))))
;; The names of the pattern in RE-P, read before its nodes are made: each named group is kept with its number and where its name is.
(def (re-note-name g a b)
  (let (k (load8 RE-NAME-COUNT 0) at (+ RE-NAME-LIST (* 24 k)))
    (rec dup (j 0) (if (< j k) (let (old (+ RE-NAME-LIST (* 24 j))) (if (and (= (- b a) (load8 old 16)) (re-same? (load8 RE-P 0) (load8 old 8) (load8 RE-P 0) a (- b a))) (re-wrong (str-text "Duplicate capture group name")) (dup (+ j 1))))))
    (if (< k RE-GROUPS) (do (store8 at 0 g) (store8 at 8 a) (store8 at 16 (- b a)) (store8 RE-NAME-COUNT 0 (+ k 1))))))
;; Gives the number of capturing groups, which is what re-group-num counts up to the end.
(def (re-scan-names)
  (let (pe (load8 RE-PL 0))
    (store8 RE-NAME-COUNT 0 0)
    (let (groups (rec go (i 0 g 0)
                   (if (< i pe)
                     (let (c (re-pb i))
                       (if (and (= c 92) (< (+ i 1) pe)) (go (+ i 2) g)
                         (= c '[') (go (re-class-end i pe) g)
                         (and (= c '(') (re-capture? i pe)) (do (if (re-named? i pe) (re-note-name (+ g 1) (+ i 3) (re-name-close (+ i 3) pe))) (go (+ i 1) (+ g 1)))
                         (go (+ i 1) g)))
                     g)))
      (do (store8 RE-HAS-NAMES 0 (load8 RE-NAME-COUNT 0)) groups))))
(def (re-same? x i y j n) (rec go (k 0) (or (= k n) (and (= (load1 x (+ i k)) (load1 y (+ j k))) (go (+ k 1))))))
;; The group whose name is the n bytes at j of y (after re-scan-names), or -1.
(def (re-name-group y j n)
  (rec go (k 0)
    (if (>= k (load8 RE-NAME-COUNT 0)) -1
      (let (at (+ RE-NAME-LIST (* 24 k)))
        (if (and (= n (load8 at 16)) (re-same? (load8 RE-P 0) (load8 at 8) y j n)) (load8 at 0) (go (+ k 1)))))))
;; The group of a \k<name> that begins at p, or -1 when no group has that name.
(def (re-backref-name p pe)
  (if (and (< (+ p 3) pe) (= (re-pb (+ p 2)) '<'))
    (let (c (re-name-close (+ p 3) pe)) (if (< c pe) (re-name-group (load8 RE-P 0) (+ p 3) (- c (+ p 3))) -1))
    -1))

;; Parse quantifier starting at qpos. Stores min in RE-QMIN, max in RE-QMAX (-1=inf), lazy in RE-QLAZY; returns next pattern index.
(room RE-QMIN 8) (room RE-QMAX 8) (room RE-QLAZY 8)
(def (re-parse-num p pe)
  (rec go (i p v 0 any 0)
    (if (and (< i pe) (re-digit (re-pb i))) (go (+ i 1) (+ (* v 10) (- (re-pb i) '0')) 1)
      (do (store8 RE-ESC-NEXT 0 i) (if any v -1)))))
(def (re-parse-quant p pe)
  (if (>= p pe) (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 1) (store8 RE-QLAZY 0 0) p)
    (let (c (re-pb p)
          end (case c
                '*' (do (store8 RE-QMIN 0 0) (store8 RE-QMAX 0 -1) (+ p 1))
                '+' (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 -1) (+ p 1))
                '?' (do (store8 RE-QMIN 0 0) (store8 RE-QMAX 0 1) (+ p 1))
                '{' (let (mn (re-parse-num (+ p 1) pe) i (load8 RE-ESC-NEXT 0))
                      (if (and (>= mn 0) (< i pe))
                        (if (= (re-pb i) '}')
                          (do (store8 RE-QMIN 0 mn) (store8 RE-QMAX 0 mn) (+ i 1))
                          (= (re-pb i) ',')
                          (let (mx (re-parse-num (+ i 1) pe) j (load8 RE-ESC-NEXT 0))
                            (if (and (< j pe) (= (re-pb j) '}'))
                              (do (store8 RE-QMIN 0 mn) (store8 RE-QMAX 0 mx) (+ j 1))
                              (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 1) p)))
                          (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 1) p))
                        (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 1) p)))
                (do (store8 RE-QMIN 0 1) (store8 RE-QMAX 0 1) p)))
      (if (and (> end p) (< end pe) (= (re-pb end) '?'))
        (do (store8 RE-QLAZY 0 1) (+ end 1))
        (do (store8 RE-QLAZY 0 0) end)))))

;; End position of the atom starting at p (returns end index in pattern).
(def (re-atom-end p pe)
  (let (c (re-pb p))
    (if (= c '(') (+ (re-paren-end p pe) 1)
      (= c '[') (re-class-end p pe)
      (and (= c 92) (< (+ p 1) pe))
        (let (e (re-pb (+ p 1)))
          (if (and (= e 'x') (<= (+ p 4) pe)) (+ p 4)
            (and (= e 'u') (<= (+ p 6) pe)) (+ p 6)
            (and (= e 'k') (>= (re-backref-name p pe) 0)) (+ (re-name-close (+ p 3) pe) 1)
            (+ p 2)))
      (+ p 1))))

;; MAKING THE PROGRAM.
(def (re-wrong (what val))   ; Node's message: the pattern and its flags, then what is wrong
  (int (fail (str-join (str-join (str-text "Invalid regular expression: /") (str-join (str-of (load8 RE-P 0) (load8 RE-PL 0)) (str-join (str-text "/") (re-flags-text (load8 RE-FLAGS 0)))))
                       (str-join (str-text ": ") what)))))
(def (re-kind op) (if (load8 RE-BACK 0) (case op R-CHAR R-CHAR-BACK R-SET R-SET-BACK R-REP R-REP-BACK R-BACK R-BACK-BACK op) op))
(def (re-put op number to)
  (let (at (load8 RE-MADE-AT 0) n (+ RE-MADE at))
    (if (> at (- (<< 1 18) 256)) (re-wrong (str-text "too large")))
    (store8 n 0 (| (re-kind op) (<< number 32))) (store8 n 8 to) (store8 RE-MADE-AT 0 (+ at RE-NODE)) n))
(def (re-here) (+ RE-MADE (load8 RE-MADE-AT 0)))
(def (re-aim n) (store8 n 8 (- (re-here) n)))
(def (re-number n) (load4 n 4))
(def (re-to n) (+ n (load8 n 8)))
(def (re-behind n) (+ n (if (or (= (load1 n 0) R-SET) (= (load1 n 0) R-SET-BACK)) RE-SET-NODE RE-NODE)))
(def (re-bits n c) (+ n RE-NODE (<< (>> c 6) 3)))
(def (re-add! n c) (let (w (re-bits n c)) (store8 w 0 (| (load8 w 0) (<< 1 (& c 63))))))
(def (re-in? n c) (& (>> (load8 (re-bits n c) 0) (& c 63)) 1))
(def (re-set) (let (n (re-put R-SET 0 0)) (do (clear-bytes (+ n RE-NODE) 32) (store8 RE-MADE-AT 0 (+ (load8 RE-MADE-AT 0) 32)) n)))
(def (re-letter? c) (u< (- (| c 32) 'a') 26))
(def (re-char c)
  (if (and (& (load8 RE-FLAGS 0) RE-I) (re-letter? c)) (let (n (re-set)) (do (re-add! n (| c 32)) (re-add! n (& c 223)) 0)) (do (re-put R-CHAR c 0) 0)))
;; What \d \D \w \W \s \S stand for: qx fills these sets.
(def (re-class-kind e) (case e 'd' 0 'D' 1 'w' 2 'W' 3 's' 4 5))
(room RE-CLASS-SETS (* 6 RE-SET-NODE) re-classes-start)
(closed (re-classes-start at)
  (rec each (k 0)
    (if (< k 6)
      (do (rec go (c 0) (if (< c 256) (do (if (> (re-esc-class (load1 (+ "dDwWsS" 8) k) c) 0) (re-add! (+ at (* k RE-SET-NODE)) c)) (go (+ c 1)))))
          (each (+ k 1))))))
(def (re-class-in n e) (re-join! n (+ RE-CLASS-SETS (* (re-class-kind e) RE-SET-NODE))))
;; one character of a class at I, and in RE-ESC-NEXT where it ends
(def (re-one-in i ce) (if (and (= (re-pb i) 92) (< (+ i 1) ce)) (re-esc-char (+ i 1) ce) (do (store8 RE-ESC-NEXT 0 (+ i 1)) (re-pb i))))
(closed (re-class i ce)
  (let (n (re-set) neg (and (< i ce) (= (re-pb i) '^')))
    (rec go (i (if neg (+ i 1) i))
      (if (< i ce)
        (if (and (= (re-pb i) 92) (< (+ i 1) ce) (>= (re-esc-class (re-pb (+ i 1)) 0) 0)) (do (re-class-in n (re-pb (+ i 1))) (go (+ i 2)))
          (let (from (re-one-in i ce) next (load8 RE-ESC-NEXT 0)
                to (if (and (< (+ next 1) ce) (= (re-pb next) '-')) (re-one-in (+ next 1) ce) from))
            (rec all (c from) (if (<= c to) (do (re-add! n c) (all (+ c 1)))))
            (go (load8 RE-ESC-NEXT 0))))))
    (if (& (load8 RE-FLAGS 0) RE-I) (rec go (c 'a') (if (<= c 'z') (do (if (or (re-in? n c) (re-in? n (- c 32))) (do (re-add! n c) (re-add! n (- c 32)))) (go (+ c 1))))))
    (if neg (rec go (k 0) (if (< k 4) (let (w (+ n RE-NODE (<< k 3))) (do (store8 w 0 (^ (load8 w 0) -1)) (go (+ k 1)))))))))
;; The groups in p..e begin anew.
(closed (re-anew p e) (rec go (c (* 2 (re-group-num p)) end (* 2 (re-group-num e))) (if (< c end) (do (re-put R-UNSET c 0) (go (+ c 1) end)))))
;; Where the inside of the group at P begins, or 0 for a look-around.
(def (re-inside p)
  (if (re-capture? p (load8 RE-PL 0)) (if (re-named? p (load8 RE-PL 0)) (+ (re-name-close (+ p 3) (load8 RE-PL 0)) 1) (+ p 1))
    (= (re-pb (+ p 2)) ':') (+ p 3) 0))
;; Does each way through the atom p..e read a character? Then a round of it surely moves.
(closed (re-eats? p e)
  (if (re-single? p) 1
    (or (!= (re-pb p) '(') (not (re-inside p))) 0
    (rec ways (p (re-inside p))
      (let (bar (re-find-bar p (- e 1)))
        (and (rec go (q p) (and (< q bar) (let (end (re-atom-end q bar) next (re-parse-quant end bar) least (load8 RE-QMIN 0)) (or (and least (re-eats? q end)) (go next)))))
             (or (= bar (- e 1)) (ways (+ bar 1))))))))
(def (re-lines?) (& (load8 RE-FLAGS 0) RE-M))
;; A look-around. What stands in a lookbehind is read backwards: its nodes come in reverse order, and each reading node says so.
(closed (re-look p e behind)
  (let (old (load8 RE-BACK 0) neg (= (re-pb (+ p (if behind 3 2))) '!') look (do (re-anew p e) (re-put R-LOOK neg 0)))
    (do (store8 RE-BACK 0 behind) (re-alt (+ p (if behind 4 3)) (- e 1)) (re-put R-DONE 0 0) (store8 RE-BACK 0 old) (re-aim look))))
(closed (re-atom p e)
  (let (c (re-pb p))
    (case c
      '(' (if (re-capture? p (load8 RE-PL 0))
              (let (g (re-group-num p) body (re-inside p))
                (if (>= g RE-GROUPS) (re-wrong (str-text "too many groups")))
                ;; read backwards, a group's end comes first
                (if (load8 RE-BACK 0)
                  (do (re-put R-SAVE (+ (* 2 g) 1) 0) (re-alt body (- e 1)) (re-put R-SAVE (* 2 g) 0))
                  (do (re-put R-SAVE (* 2 g) 0) (re-alt body (- e 1)) (re-put R-SAVE (+ (* 2 g) 1) 0)))
                0)
            (case (re-pb (+ p 2))
              ':' (re-alt (+ p 3) (- e 1))
              ;; what its groups hold is given back if the match doesn't go on
              ('=' '!') (re-look p e 0)
              '<' (if (or (= (re-pb (+ p 3)) '=') (= (re-pb (+ p 3)) '!')) (re-look p e 1) (re-wrong (str-text "Invalid group")))
              (re-wrong (str-text "Invalid group"))))
      '^' (do (re-put (if (re-lines?) R-LINE R-BEGIN) 0 0) 0)
      '$' (do (re-put (if (re-lines?) R-LINE-END R-END) 0 0) 0)
      '.' (let (n (re-set)) (rec go (c 0) (if (< c 256) (do (if (or (& (load8 RE-FLAGS 0) RE-DOTALL) (not (re-nl c))) (re-add! n c)) (go (+ c 1))))))
      '[' (re-class (+ p 1) (- e 1))
      92 (let (k (re-pb (+ p 1)))
           (if (= k 'b') (do (re-put R-EDGE 0 0) 0) (= k 'B') (do (re-put R-NO-EDGE 0 0) 0)
             (and (u< (- k '1') 9) (<= (- k '0') (load8 RE-NG 0))) (do (re-put R-BACK (- k '0') 0) 0)
             (>= (re-backref-name p e) 0) (do (re-put R-BACK (re-backref-name p e) 0) 0)
             (>= (re-esc-class k 0) 0) (re-class-in (re-set) k)
             (re-char (re-esc-char (+ p 1) e))))
      (re-char c))))
(def (re-single? p)
  (case (re-pb p) ('(' '^' '$') 0 92 (let (k (re-pb (+ p 1))) (not (or (= k 'b') (= k 'B') (or (= k 'k') (and (u< (- k '1') 9) (<= (- k '0') (load8 RE-NG 0))))))) 1))
;; In the second word of a repetition: how often at most, taken as few as can be, and that what follows can't begin with what is repeated: then nothing is given back.
(def RE-ANY 0x7fffffff) (def RE-FEW (<< 1 32)) (def RE-KEEPS (<< 1 33)) (def RE-PART 40)
;; One round of a loop: its groups begin anew if there was one before, and it may not stay where it is.
(closed (re-round p e before)
  (let (stays (not (re-eats? p e)) k (load8 RE-LOOPS 0))
    (if before (re-anew p e))
    (if stays (do (if (>= k RE-GROUPS) (re-wrong (str-text "too many loops"))) (store8 RE-LOOPS 0 (+ k 1)) (re-put R-MARK k 0)))
    (re-atom p e)
    (if stays (re-put R-MOVED k 0))))
(closed (re-times p e least most lazy)
  (if (and (= least 1) (= most 1)) (re-atom p e)
    (re-single? p) (do (re-put R-REP least (| (if (< most 0) RE-ANY most) (if lazy RE-FEW 0))) (re-atom p e))
    (do
      (rec go (n 0) (if (< n least) (do (if n (re-anew p e)) (re-atom p e) (go (+ n 1)))))
      (if (< most 0) (let (try (re-put (if lazy R-LAZY R-TRY) 0 0)) (do (re-round p e 1) (re-put R-JUMP 0 (- try (re-here))) (re-aim try)))
        ;; until the end is known each choice leads to the one before it
        (rec go (n least last 0)
          (if (< n most) (let (try (re-put (if lazy R-LAZY R-TRY) 0 last)) (do (re-round p e n) (go (+ n 1) (int try))))
            (rec aim (n last) (if n (let (try (pointer n) more (load8 try 8)) (do (re-aim try) (aim more)))))))))))
(closed (re-seq p pe)   ; read backwards, the rest comes first
  (if (< p pe)
    (let (e (re-atom-end p pe) next (re-parse-quant e pe) least (load8 RE-QMIN 0) most (load8 RE-QMAX 0) lazy (load8 RE-QLAZY 0))
      (if (load8 RE-BACK 0) (do (re-seq next pe) (re-times p e least most lazy))
        (do (re-times p e least most lazy) (re-seq next pe))))))
(closed (re-alt p pe)
  (let (bar (re-find-bar p pe))
    (if (= bar pe) (re-seq p pe)
      (let (try (re-put R-TRY 0 0) jump (do (re-seq p bar) (re-put R-JUMP 0 0))) (do (re-aim try) (re-alt (+ bar 1) pe) (re-aim jump))))))
;; WHAT CAN STAND WHERE. For each of the next places of a match, from node N on, the set of bytes that can stand there. RE-LEAST: so many places are known;
;; behind them a match can end, or it isn't known. Each node is asked once for each place.
(def RE-PLACES 8)
(room RE-AHEAD (* RE-PLACES RE-SET-NODE)) (room RE-LEAST 8) (room RE-ANCHOR 8) (room RE-ASKED (<< 1 14))
(def (re-place k) (+ RE-AHEAD (* k RE-SET-NODE)))
(def (re-join! set n) (if (= (load1 n 0) R-CHAR) (re-add! set (re-number n)) (rec go (k 0) (if (< k 4) (let (w (+ set RE-NODE (<< k 3))) (do (store8 w 0 (| (load8 w 0) (load8 (+ n RE-NODE (<< k 3)) 0))) (go (+ k 1))))))))
(closed (re-ways n k)
  (rec go (n n k k)
    (let (asked (+ RE-ASKED (>> (- n RE-MADE) 4)) before (load1 asked 0))
      (if (>= k (load8 RE-LEAST 0)) 0
        (& before (<< 1 k)) 0
        (do (store1 asked 0 (| before (<< 1 k)))
            (case (load1 n 0)
              (R-CHAR R-SET) (do (re-join! (re-place k) n) (go (re-behind n) (+ k 1)))
              R-REP (let (atom (+ n RE-NODE) least (re-number n) most (& (load8 n 8) RE-ANY))
                      (rec times (i 0 k k)
                        (if (>= k (load8 RE-LEAST 0)) 0
                          (do (if (>= i least) (re-ways (re-behind atom) k)) (if (< i most) (do (if (< k (load8 RE-LEAST 0)) (re-join! (re-place k) atom)) (times (+ i 1) (+ k 1))))))))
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
(def (re-best-places least)
  (rec go (k 0 far 0 best 0 most 512)
    (if (= k least) best
      (let (far (>> (* (+ far 256) (- 256 (re-width (re-place k)))) 8) k (+ k 1)) (if (> far most) (go k far k far) (go k far best most))))))
;; SYNTAX. What Node refuses is refused here before any node is made, with Node's message. RE-STACK: per open '(', 0 a group, 1 a lookbehind, 2 a lookahead.
(room RE-STACK RE-GROUPS)
(def (re-at j pe) (if (< j pe) (re-pb j) 0))
(def (re-ascii-letter? c) (u< (- (| c 32) 'a') 26))
(def (re-hex-all? j e) (rec go (q j) (or (>= q e) (and (>= (re-hex (re-pb q)) 0) (go (+ q 1))))))
(def (re-until j pe ch) (rec go (q j) (if (or (>= q pe) (= (re-pb q) ch)) q (go (+ q 1)))))
(def (re-brace? i pe) (= (re-at (+ i 2) pe) '{'))
(def (re-code-value j e) (rec go (q j v 0) (if (or (>= q e) (> v 1114111)) v (go (+ q 1) (+ (* v 16) (re-hex (re-pb q)))))))
(def (re-brace-ok? i pe) (let (q (re-until (+ i 3) pe '}')) (and (< q pe) (> q (+ i 3)) (re-hex-all? (+ i 3) q) (<= (re-code-value (+ i 3) q) 1114111))))
(def (re-name-ok? j e) (and (< j e) (not (re-digit (re-pb j))) (rec go (q j) (or (>= q e) (and (or (re-word (re-pb q)) (= (re-pb q) '$') (>= (re-pb q) 128)) (go (+ q 1)))))))
;; The message of a refused escape at i (a backslash), or 0 when it is read.
(def (re-esc-err i pe)
  (let (k (re-pb (+ i 1)) u (& (load8 RE-FLAGS 0) RE-UNICODE))
    (if (u< (- k '1') 9) (if (<= (- k '0') (load8 RE-NG 0)) 0 (if u 1 0))
      (case k
        'x' (if (and (<= (+ i 4) pe) (re-hex-all? (+ i 2) (+ i 4))) 0 (if u 1 0))
        'u' (if (and u (re-brace? i pe)) (if (re-brace-ok? i pe) 0 2)
              (and (<= (+ i 6) pe) (re-hex-all? (+ i 2) (+ i 6))) 0
              u 2 0)
        'c' (if (and (< (+ i 2) pe) (re-ascii-letter? (re-pb (+ i 2)))) 0 (if u 2 0))
        'k' (if (or u (load8 RE-HAS-NAMES 0))
              (if (>= (re-backref-name i pe) 0) 0 (if (= (re-at (+ i 2) pe) '<') 3 4))
              0)
        ('p' 'P') (if (and u (not (re-brace? i pe))) 5 0)
        '0' (if (and u (re-digit (re-at (+ i 2) pe))) 1 0)
        ('b' 'B' 'd' 'D' 'w' 'W' 's' 'S' 'f' 'n' 'r' 't' 'v' '^' '$' 92 '.' '*' '+' '?' '(' ')' '[' ']' '{' '}' '|' '/' '-') 0
        (if u 1 0)))))
(def (re-esc-msg err) val
  (case err 2 (str-text "Invalid Unicode escape") 3 (str-text "Invalid named capture referenced") 4 (str-text "Invalid named reference")
    5 (str-text "Invalid property name") (str-text "Invalid escape")))
;; The index after the escape at i.
(def (re-esc-end i pe)
  (let (k (re-pb (+ i 1)) u (& (load8 RE-FLAGS 0) RE-UNICODE))
    (case k
      'x' (if (and (<= (+ i 4) pe) (re-hex-all? (+ i 2) (+ i 4))) (+ i 4) (+ i 2))
      'u' (if (and u (re-brace? i pe)) (+ 1 (re-until (+ i 3) pe '}')) (if (and (<= (+ i 6) pe) (re-hex-all? (+ i 2) (+ i 6))) (+ i 6) (+ i 2)))
      'c' (if (and (< (+ i 2) pe) (re-ascii-letter? (re-pb (+ i 2)))) (+ i 3) (+ i 2))
      'k' (if (>= (re-backref-name i pe) 0) (+ 1 (re-name-close (+ i 3) pe)) (+ i 2))
      ('p' 'P') (if (and u (re-brace? i pe)) (+ 1 (re-until (+ i 3) pe '}')) (+ i 2))
      (+ i 2))))
;; The items of a class from k up to its ']' at ce: escapes are read, and a range must go up.
(def (re-class-check k ce)
  (let (u (& (load8 RE-FLAGS 0) RE-UNICODE))
    (rec item (k k)
      (if (>= k ce) 0
        (let (esc (and (= (re-pb k) 92) (< (+ k 1) ce)))
          (if (and esc (>= (re-esc-class (re-pb (+ k 1)) 0) 0))
            (do (if (and u (< (+ k 3) ce) (= (re-pb (+ k 2)) '-')) (re-wrong (str-text "Invalid character class"))) (item (+ k 2)))
            (let (err (if esc (re-esc-err k ce) 0))
              (do (if (> err 0) (re-wrong (re-esc-msg err)))
                  (let (from (re-one-in k ce) nx (load8 RE-ESC-NEXT 0))
                    (if (and (< (+ nx 1) ce) (= (re-pb nx) '-'))
                      (let (fk (+ nx 1) esc2 (and (= (re-pb fk) 92) (< (+ fk 1) ce)))
                        (if (and esc2 (>= (re-esc-class (re-pb (+ fk 1)) 0) 0))
                          (do (if u (re-wrong (str-text "Invalid character class"))) (item nx))
                          (let (err2 (if esc2 (re-esc-err fk ce) 0))
                            (do (if (> err2 0) (re-wrong (re-esc-msg err2)))
                                (let (to (re-one-in fk ce))
                                  (do (if (> from to) (re-wrong (str-text "Range out of order in character class"))) (item (load8 RE-ESC-NEXT 0))))))))
                      (item nx)))))))))))
(def (re-quant-ok prev) (if (= prev 1) 0 (if (= prev 3) (re-wrong (str-text "Invalid quantifier")) (re-wrong (str-text "Nothing to repeat")))))
;; The whole pattern, in the order Node reads it. prev: 0 nothing to repeat yet, 1 an atom, 2 an assertion (^ $ \\b \\B), 3 a lookbehind.
(def (re-check)
  (let (pl (load8 RE-PL 0) u (& (load8 RE-FLAGS 0) RE-UNICODE))
    (rec go (i 0 d 0 prev 0)
      (if (>= i pl) (if (> d 0) (re-wrong (str-text "Unterminated group")) 0)
        (let (c (re-pb i))
          (if (= c 92)
            (if (>= (+ i 1) pl) (re-wrong (str-text "\\ at end of pattern"))
              (let (err (re-esc-err i pl))
                (if (> err 0) (re-wrong (re-esc-msg err))
                  (go (re-esc-end i pl) d (if (or (= (re-pb (+ i 1)) 'b') (= (re-pb (+ i 1)) 'B')) 2 1)))))
            (= c '[')
              (let (ce (rec close (q (+ i 1)) (if (>= q pl) -1 (let (x (re-pb q)) (if (and (= x 92) (< (+ q 1) pl)) (close (+ q 2)) (= x ']') q (close (+ q 1)))))))
                (do (if (< ce 0) (re-wrong (str-text "Unterminated character class")))
                    (re-class-check (if (and (< (+ i 1) ce) (= (re-pb (+ i 1)) '^')) (+ i 2) (+ i 1)) ce)
                    (go (+ ce 1) d 1)))
            (= c '(')
              (if (!= (re-at (+ i 1) pl) '?')
                (do (store1 (+ RE-STACK d) 0 0) (go (+ i 1) (+ d 1) 0))
                (let (k (re-at (+ i 2) pl))
                  (if (= k ':') (do (store1 (+ RE-STACK d) 0 0) (go (+ i 3) (+ d 1) 0))
                    (or (= k '=') (= k '!')) (do (store1 (+ RE-STACK d) 0 2) (go (+ i 3) (+ d 1) 0))
                    (and (= k '<') (or (= (re-at (+ i 3) pl) '=') (= (re-at (+ i 3) pl) '!'))) (do (store1 (+ RE-STACK d) 0 1) (go (+ i 4) (+ d 1) 0))
                    (= k '<') (let (close (re-until (+ i 3) pl '>'))
                                (do (if (or (>= close pl) (not (re-name-ok? (+ i 3) close))) (re-wrong (str-text "Invalid capture group name")))
                                    (store1 (+ RE-STACK d) 0 0) (go (+ close 1) (+ d 1) 0)))
                    (re-wrong (str-text "Invalid group")))))
            (= c ')')
              (if (= d 0) (re-wrong (str-text "Unmatched ')'"))
                (let (kind (load1 (+ RE-STACK (- d 1)) 0))
                  (go (+ i 1) (- d 1) (if (= kind 1) 3 (if (and (= kind 2) u) 3 1)))))
            (or (= c '*') (= c '+') (= c '?'))
              (let (e (re-parse-quant i pl)) (do (re-quant-ok prev) (go e d 0)))
            (= c '{')
              (let (e (re-parse-quant i pl) mn (load8 RE-QMIN 0) mx (load8 RE-QMAX 0))
                (if (> e i)
                  (do (re-quant-ok prev) (if (and (>= mx 0) (> mn mx)) (re-wrong (str-text "numbers out of order in {} quantifier"))) (go e d 0))
                  (if u (re-wrong (if (= prev 1) (str-text "Incomplete quantifier") (str-text "Lone quantifier brackets")))
                    (go (+ i 1) d 1))))
            (or (= c '}') (= c ']')) (if u (re-wrong (str-text "Lone quantifier brackets")) (go (+ i 1) d 1))
            (= c '|') (go (+ i 1) d 0)
            (or (= c '^') (= c '$')) (go (+ i 1) d 2)
            (go (+ i 1) d 1)))))))

;; The program: a node with the number of groups and how many places say where a match can begin (1: the set behind it, more: the table at the end); then the nodes.
(closed (re-read (pat val) flags)
  (store8 RE-P 0 (+ (int pat) BYTES)) (store8 RE-PL 0 (str-len pat)) (store8 RE-FLAGS 0 flags) (store8 RE-MADE-AT 0 0) (store8 RE-LOOPS 0 0) (store8 RE-BACK 0 0)
  (store8 RE-NG 0 (re-scan-names)) (re-check))
;; A pattern written in the program is checked where it is read. Its program is made when it is first asked for, and what stands there till then are its flags;
;; a finished program begins with it.
(apart (re-literal-program (pat val) flags) val (if (ahead?) (re-program pat flags 0) (do (re-read pat flags) (int-word flags))))
(apart (re-program (pat val) flags own) val
  (re-read pat flags)
  (let (head (re-set) code (re-here) pl (str-len pat))
    (re-alt 0 pl) (re-put R-DONE 0 0)
    (let (end (re-here) atom (re-set))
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
            best (if (> anc 1) 0 (re-best-places least))
            tail (if best 256 0) many (- end head)
            places (if best best (> least 0)))
        (store8 head 0 (| (load8 RE-NG 0) (<< (| (if places (| places (<< (>> anc 1) 8)) 0) (if (load8 RE-HAS-NAMES 0) RE-NAMES-BIT 0)) 32))) (store8 head 8 flags)
        (copy (+ head RE-NODE) (+ RE-AHEAD RE-NODE) 32)
        (if best (re-jumps table best))
        (let (t (string-room (+ many tail) own)) (do (copy (+ (int t) BYTES) head many) (copy (+ (int t) BYTES many) table tail) (if (not own) (re-literal t)) t))))))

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
(closed (re-parted prog)
  (let (head (+ prog BYTES) code (+ head RE-SET-NODE) end (- (+ head (load4 prog 8)) (if (> (& (load4 head 4) 255) 1) 256 0)) whole (re-part-new head 1))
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
(def (re-run atom s sp end)   ; how far the atom goes on
  (if (= (load1 atom 0) R-CHAR) (let (c (re-number atom)) (rec go (p sp) (if (and (< p end) (= (load1 s p) c)) (go (+ p 1)) p)))
    (rec go (p sp) (if (and (< p end) (re-in? atom (load1 s p))) (go (+ p 1)) p))))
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
               (and (<= (+ sp many) sl) (rec same (k 0) (or (= k many) (and (re-eq (load1 s (+ from k)) (load1 s (+ sp k))) (same (+ k 1)))))) (re-m (+ n RE-NODE) (+ sp many) open s sl) -1))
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
(def (re-part n sp) (re-m n (& sp 0xffffffff) 1 (load8 RE-S 0) (load8 RE-SL 0)))
;; A backreference that reads backwards: where its text begins, if it ends at sp; sp itself when its group is unset; -1 when it differs.
(def (re-back-at n s sp sl)
  (let (g (re-number n) from (re-cs g) many (- (re-ce g) from) st (- sp many))
    (if (or (< from 0) (< many 0)) sp
      (if (and (>= st 0) (rec same (k 0) (or (= k many) (and (re-eq (load1 s (+ from k)) (load1 s (+ st k))) (same (+ k 1)))))) st -1))))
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
(def (re-no-groups from many) (rec go (k 0) (if (< k many) (do (store8 (nth RE-CAPS (+ from k)) 0 -1) (go (+ k 1))))))

(def (re-fast? (re val)) (and (table? re) (= (layout-of re) (loadv ROOTS R-RE-LAYOUT))))
(def (js-re-prog (re val)) val (if (re-fast? re) (loadv (slot-at re 3) 0) (raw-get re (name-of "__prog"))))
(def (js-re-last-get (re val)) val (if (re-fast? re) (loadv (slot-at re 7) 0) (lua-index re (name-of "lastIndex"))))
(def (js-re-last-set (re val) v) (if (re-fast? re) (put-slot re 7 (int-word v)) (raw-set re (name-of "lastIndex") (int-word v))))

(def (re-one-byte? code)
  (and (= (load1 code 0) R-CHAR) (= (load1 (+ code RE-NODE) 0) R-DONE)))
;; Looks for a match of the program at HEAD in text S from FROM on. Gives where it ends, and its groups in RE-CAPS, or -1.
(def (re-found at end) (do (store8 RE-CAPS 0 at) (store8 RE-CAPS 8 end) end))
;; The next place from SP on where a match can begin, or -1.
(def (re-next head sp s sl)
  (let (raw (load4 head 4) places (& raw 255))
    (if (> places 1)
      (let (jumps (- (+ head (load4 head -8)) 256))
        (rec skip (p (+ sp (- places 1))) (if (>= p sl) -1 (let (far (load1 jumps (load1 s p))) (if far (skip (+ p far)) (- p (- places 1)))))))
      (or (not places) (and (& raw 256) (= sp 0))) (if (> sp sl) -1 sp)
      (let (code (+ head RE-SET-NODE)
            p (if (= (load1 code 0) R-CHAR) (re-first s sp sl (re-number code)) (rec skip (p sp) (if (and (< p sl) (not (re-in? head (load1 s p)))) (skip (+ p 1)) p))))
        (if (< p sl) p (and (& raw 512) (= p sl)) p -1)))))
(def (re-seek head from s sl)
  (let (code (+ head RE-SET-NODE))
    (rec go (sp from)
      (let (sp (re-next head sp s sl))
        (if (< sp 0) -1
          (let (end (do (re-no-groups 2 (* 2 (load4 head 0))) (re-m code sp 0 s sl)))
            (if (>= end 0) (re-found sp end)
              (or (= (load1 code 0) R-BEGIN) (& (load4 head 8) RE-STICKY)) -1
              (go (+ sp 1)))))))))
(def (re-first s from sl c) (if (>= (- sl from) 64) (- (scan-byte-long (+ s from) (+ s sl) c) s) (byte-at-or-end s from sl c)))
(def (re-whole head from) (re-seek head (& from 0xffffffff) (load8 RE-S 0) (load8 RE-SL 0)))
(closed (re-search (prog val) (str val) from)
  (let (head (+ (int prog) BYTES) sl (str-len str) s (+ (int str) BYTES) whole (load4 prog RE-CODE))
    (store8 RE-S 0 s) (store8 RE-SL 0 sl) (store8 RE-NG 0 (load4 head 0)) (store8 RE-FLAGS 0 (load4 head 8))
    (if (> from sl) -1 whole (call whole from) (re-seek head from s sl))))

(def (re-flags-of (fs val))
  (let (n (if (str? fs) (str-len fs) 0))
    (rec go (i 0 fl 0)
      (if (>= i n) fl
        (let (c (str-byte fs i) bit (case c 'd' RE-INDICES 'g' RE-G 'i' RE-I 'm' RE-M 's' RE-DOTALL 'u' RE-UNICODE 'y' RE-STICKY 0))
          (if (or (= bit 0) (& fl bit)) (int (fail (str-text "Invalid flags supplied to RegExp constructor")))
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
(def (js-re-source (re val)) val (js-text (lua-index re (name-of "source")) 0))
(def (js-is-re (x val)) (and (table? x) (str? (js-re-prog x))))

(closed (js-re-layout) val
  (let (old (loadv ROOTS R-RE-LAYOUT))
    (if (!= old 0) old
      (let (l (loadv ROOTS R-EMPTY)
            l (layout-with l (name-of "source"))
            l (layout-with l (name-of "flags"))
            l (layout-with l (name-of "__prog"))
            l (layout-with l (name-of "global"))
            l (layout-with l (name-of "ignoreCase"))
            l (layout-with l (name-of "multiline"))
            l (layout-with l (name-of "lastIndex"))
            l (layout-with l (name-of "dotAll"))
            l (layout-with l (name-of "sticky"))
            l (layout-with l (name-of "hasIndices"))
            l (layout-with l (name-of "unicode")))
        (store8 ROOTS R-RE-LAYOUT l) l))))
(closed (js-re-arr-layout) val
  (let (old (loadv ROOTS R-RE-ARR-LAYOUT))
    (if (!= old 0) old
      (let (l (loadv ROOTS R-EMPTY)
            l (layout-with l (name-of "index"))
            l (layout-with l (name-of "input"))
            l (layout-with l (js-length)))
        (store8 ROOTS R-RE-ARR-LAYOUT l) l))))

(def (re-sub (s val) from n sl) val (if (and (= from 0) (= n sl)) s (str-part s from n)))
(closed (js-re-make-array (arr-proto val) (str val) ng) val
  (let (a (table-with-both HEAP (js-re-arr-layout) (+ ng 1)) list (list-of a) sl (str-len str) at (slot-here a 0) asks (asks-shapes? a))
    (if (table? arr-proto) (meta-set a arr-proto))
    (put-known a at asks 1 (int-word (re-cs 0)))
    (put-known a at asks 2 str)
    (put-known a at asks 3 (int-word (+ ng 1)))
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
        fl (if made (load4 (+ (int prog) BYTES) 8) pre (js-integer prog) (re-flags-of (if (= flags 0) (if is-re (js-text (lua-index pat (name-of "flags")) 0) (str-text "")) (js-text flags 0))))
        code (if made prog (re-program-of p fl))
        re (lua-table (js-re-layout) (val 0)) at (slot-here re 0) asks (asks-shapes? re))
    (if (table? re-proto) (meta-set re re-proto))
    (put-known re at asks 1 p)
    (put-known re at asks 2 (re-flags-text fl))
    (put-known re at asks 3 code)
    (put-known re at asks 4 (lua-bool (& fl RE-G)))
    (put-known re at asks 5 (lua-bool (& fl RE-I)))
    (put-known re at asks 6 (lua-bool (& fl RE-M)))
    (put-known re at asks 7 (int-word 0))
    (put-known re at asks 8 (lua-bool (& fl RE-DOTALL)))
    (put-known re at asks 9 (lua-bool (& fl RE-STICKY)))
    (put-known re at asks 10 (lua-bool (& fl RE-INDICES)))
    (put-known re at asks 11 (lua-bool (& fl RE-UNICODE)))
    re))

;; A literal: PROG is its program or, until that is needed, its flags.
(apart (js-pattern (f val) (self val) (pat val) (prog val)) val (js-make-re (loadv ROOTS R-REGEXP-PROTO) pat (val 0) prog))
(apart (js-new-regexp (f val) (l val)) val
  (js-make-re (loadv f 24) (lua-pick l 1) (lua-pick l 2) (lua-pick l 3)))

(apart (js-re-exec (f val) (re val) (s val)) val
  (let (str (js-text s 0) prog (js-re-prog re) fl (js-prog-flags prog)
        li (if (& fl (| RE-G RE-STICKY)) (max 0 (js-integer (js-re-last-get re))) 0)
        end (if (> li (str-len str)) -1 (re-search prog str li)))
    (if (< end 0)
      (do (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re 0)) (val 0))
      (let (a (do (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re end))
                  (js-re-make-array (loadv ROOTS R-ARRAY-PROTO) str (load8 RE-NG 0))))
        (if (or (& fl RE-INDICES) (& (load4 (+ (int prog) BYTES) 4) RE-NAMES-BIT))
          (js-re-named re str a) a)))))

(apart (js-re-test (f val) (re val) (s val)) val
  (let (str (js-text s 0) prog (js-re-prog re) fl (js-prog-flags prog)
        li (if (& fl (| RE-G RE-STICKY)) (max 0 (js-integer (js-re-last-get re))) 0)
        end (if (> li (str-len str)) -1 (re-search prog str li)))
    (if (& fl (| RE-G RE-STICKY)) (js-re-last-set re (if (< end 0) 0 end)))
    (lua-bool (>= end 0))))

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
        (if (< end 0) (val 0) (js-re-named re str (js-re-make-array (loadv ROOTS R-ARRAY-PROTO) str (load8 RE-NG 0)))))
      (let (a (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)) sl (str-len str))
        (if (& fl RE-STICKY) (js-re-note re fl -1))
        (let (cnt (rec go (pos 0 n 0)
                    (if (> pos sl) n
                      (let (end (re-search prog str pos))
                        (if (< end 0) n
                          (let (cs (re-cs 0) ce (re-ce 0))
                            (raw-set a (int-word n) (str-part str cs (- ce cs)))
                            (go (if (= ce cs) (+ ce 1) ce) (+ n 1))))))))
          (if (= cnt 0) (val 0) (do (raw-set a (js-length) (int-word cnt)) a)))))))

(apart (js-str-search (f val) (l val)) val
  (let (str (js-text (lua-first l) 0) arg (lua-pick l 1)
        re (if (js-is-re arg) arg (js-make-re (loadv f 24) arg (val 0) (val 0)))
        end (re-search (js-re-prog re) str 0))
    (int-word (if (< end 0) -1 (re-cs 0)))))

;; The group whose name is the n bytes at a of repl, in the names of re; 0 when there is none. Reads the names from the source again.
(def (js-re-name-group (re val) (repl val) a n)
  (let (src (js-re-source re))
    (do (store8 RE-P 0 (+ (int src) BYTES)) (store8 RE-PL 0 (str-len src)) (re-scan-names)
        (let (g (re-name-group (+ (int repl) BYTES) a n)) (if (< g 0) 0 g)))))
;; match.groups: an object from each name of the pattern to what its group holds. Only a pattern with names has one.
(def (js-re-has-names (re val)) (!= 0 (& (load4 (+ (int (js-re-prog re)) BYTES) 4) RE-NAMES-BIT)))
;; [start, end] of a group, as an array.
(def (js-re-pair cs ce) val
  (let (p (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)))
    (raw-set p (int-word 0) (int-word cs)) (raw-set p (int-word 1) (int-word ce)) (raw-set p (js-length) (int-word 2)) p))
;; The groups of the last match, by name: what each group holds, or its [start, end] when pairs.
(closed (js-re-groups-of (re val) (str val) pairs) val
  (let (src (js-re-source re) obj (new-table))
    (do (store8 RE-P 0 (+ (int src) BYTES)) (store8 RE-PL 0 (str-len src)) (re-scan-names))
    (rec go (k 0)
      (if (< k (load8 RE-NAME-COUNT 0))
        (let (at (+ RE-NAME-LIST (* 24 k)) g (load8 at 0) cs (re-cs g) ce (re-ce g))
          (do (raw-set obj (named (str-part src (load8 at 8) (load8 at 16)))
                       (if (and (>= cs 0) (>= ce cs)) (if pairs (js-re-pair cs ce) (str-part str cs (- ce cs))) (val 0)))
              (go (+ k 1))))))
    obj))
;; The indices of the last match with flag d: [start, end] for each group, and groups by name.
(closed (js-re-indices (re val) (str val)) val
  (let (ng (load8 RE-NG 0) ix (js-instance (loadv ROOTS R-ARRAY-PROTO) (val 0)))
    (rec go (g 0) (if (<= g ng) (do (raw-set ix (int-word g) (if (and (>= (re-cs g) 0) (>= (re-ce g) (re-cs g))) (js-re-pair (re-cs g) (re-ce g)) (val 0))) (go (+ g 1)))))
    (raw-set ix (js-length) (int-word (+ ng 1)))
    (if (js-re-has-names re) (raw-set ix (name-of "groups") (js-re-groups-of re str 1)))
    ix))
;; What a match array has beyond its entries: groups with names, indices with flag d.
(closed (js-re-named (re val) (str val) (a val)) val
  (do (if (js-re-has-names re) (raw-set a (name-of "groups") (js-re-groups-of re str 0)))
      (if (& (js-re-flags re) RE-INDICES) (raw-set a (name-of "indices") (js-re-indices re str)))
      a))

(closed (js-re-expand (buf val) (str val) (repl val) cs ce ng (re val)) val
  (let (rn (str-len repl) sl (str-len str))
    (rec go (i 0 b buf)
      (if (>= i rn) b
        (let (c (str-byte repl i))
          (if (and (= c '$') (< (+ i 1) rn))
            (let (nc (str-byte repl (+ i 1)))
              (if (= nc '$') (go (+ i 2) (append-text b repl i 1))
                (= nc '&') (go (+ i 2) (append-text b str cs (- ce cs)))
                (= nc 96) (go (+ i 2) (append-text b str 0 cs))
                (= nc 39) (go (+ i 2) (append-text b str ce (- sl ce)))
                (= nc '<') (let (cl (rec close (k (+ i 2)) (if (or (>= k rn) (= (str-byte repl k) '>')) k (close (+ k 1)))) g (js-re-name-group re repl (+ i 2) (- cl (+ i 2))))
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
  (let (named (and (table? re) (js-re-has-names re)) a (fresh-list (+ ng (if named 5 4))))
    (rec go (g 0) (if (<= g ng) (do (list-put a (+ g 1) (if (and (>= (re-cs g) 0) (>= (re-ce g) (re-cs g))) (str-part str (re-cs g) (- (re-ce g) (re-cs g))) (val 0))) (go (+ g 1)))))
    (list-put a (+ ng 2) (int-word (re-cs 0))) (list-put a (+ ng 3) str)
    (if named (list-put a (+ ng 4) (js-re-groups-of re str 0)))
    (js-text (lua-first (lua-call-list f a)) 0)))
(def (str-splice (str val) cs ce (rstr val)) val
  (let (sl (str-len str) rn (str-len rstr) tail (- sl ce) r (str-room (+ cs rn tail)))
    (bytes-in r 0 str 0 cs) (bytes-in r cs rstr 0 rn) (bytes-in r (+ cs rn) str ce tail)
    r))
(apart (js-str-replace (f val) (self val) (pat-arg val) (repl val)) val
  (let (str (js-text self 0) sl (str-len str) is-fn (and (not (str? repl)) (function-object? repl))
        rstr (if is-fn (val 0) (js-text repl 0))
        empty (and (not is-fn) (= (str-len rstr) 0))
        has-dollar (and (not is-fn) (not empty) (>= (text-in rstr (letter '$') 0) 0))
        prog (if (table? pat-arg) (js-re-prog pat-arg) (val 0)))
    (if (str? prog)
      (let (fl (load8 (+ (int prog) BYTES) 8) glob (& fl RE-G) code (+ (int prog) BYTES RE-SET-NODE)
            start (if (& fl RE-STICKY) (if glob (do (js-re-note pat-arg fl -1) 0) (js-re-start pat-arg str fl)) 0))
        (if (and glob empty (re-one-byte? code)) (without-byte str (re-number code))
          (and (not glob) (not is-fn) (not has-dollar))
          (let (end (re-search prog str start))
            (if (< end 0) str (str-splice str (re-cs 0) (re-ce 0) rstr)))
          (rec go (pos start b (val 0))
            (if (> pos sl) (if (= b 0) str (text-done b))
              (let (end (re-search prog str pos))
                (if (< end 0) (if (= b 0) str (text-done (if (< pos sl) (append-text b str pos (- sl pos)) b)))
                  (let (cs (re-cs 0) ce (re-ce 0))
                    (if (and empty (= b 0) (= ce cs))
                      (if (and glob (< ce sl)) (go (+ ce 1) b) str)
                      (let (ng (load8 RE-NG 0)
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
                            (go ce b))))))))))))
      (let (needle (js-text pat-arg 0) nl (str-len needle) at (text-in str needle 0))
        (if (< at 0) str
          (not is-fn) (str-splice str at (+ at nl) rstr)
          (let (b (if (> at 0) (append-text (text-buffer) str 0 at) (text-buffer))
                b (append-all b (do (store8 RE-CAPS 0 at) (store8 RE-CAPS 8 (+ at nl)) (js-re-answer repl str 0 (val 0)))))
            (text-done (if (< (+ at nl) sl) (append-text b str (+ at nl) (- sl (+ at nl))) b))))))))

;; A match that is empty where the last part ended says nothing. What the groups hold stands between the parts.
(apart (js-split-re (a val) (s val) (re val) limit) val
  (let (sl (str-len s) prog (js-re-prog re)
        put (rec go (from 0 at 0 n 0)
              (if (>= n limit) n
                (let (end (if (and (>= at sl) (> sl 0)) -1 (re-search prog s at)) cs (re-cs 0))
                  (if (or (< end 0) (and (>= cs sl) (> sl 0))) (do (raw-set a (int-word n) (str-part s from (- sl from))) (+ n 1))
                    (= end from) (if (= sl 0) n (go from (+ at 1) n))
                    (let (ng (load8 RE-NG 0))
                      (raw-set a (int-word n) (str-part s from (- cs from)))
                      (go end end
                        (rec groups (g 1 n (+ n 1))
                          (if (or (> g ng) (>= n limit)) n
                            (do (raw-set a (int-word n) (if (>= (re-ce g) (max 0 (re-cs g))) (str-part s (re-cs g) (- (re-ce g) (re-cs g))) (val 0))) (groups (+ g 1) (+ n 1))))))))))))
    (raw-set a (js-length) (int-word put)) a))
