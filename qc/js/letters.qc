;; LETTERS ABOVE 127: their other case, and the kinds that a pattern tells apart.
(use "js/unicode.qc")
;; What Unicode says of a letter: its category, from 0 on in the order of CATEGORIES, and a bit for each of some properties.
(room LETTER-RUNS (* 4 JS-LETTER-COUNT) js-letters-fill) (def (js-letters-fill to) (term-words to (JS-LETTER-TERMS) (* 2 JS-LETTER-COUNT)))
(def SAYS 11) (def SAYS-ID-START 5) (def SAYS-ID-ON 6)
(def (letters-row i) (load4 (+ LETTER-RUNS (<< i 2)) 0))
(rare (letter-says c) (rec go (lo 0 hi JS-LETTER-COUNT) (if (<= (- hi lo) 1) (& (letters-row lo) 2047) (let (m (>> (+ lo hi) 1)) (if (< c (>> (letters-row m) SAYS)) (go lo m) (go m hi))))))
(room JS-UPPER-RUNS (* 8 JS-UPPER-COUNT) js-upper-fill) (def (js-upper-fill to) (term-words to (JS-UPPER-TERMS) (* 4 JS-UPPER-COUNT)))
(room JS-LOWER-RUNS (* 8 JS-LOWER-COUNT) js-lower-fill) (def (js-lower-fill to) (term-words to (JS-LOWER-TERMS) (* 4 JS-LOWER-COUNT)))
(room JS-SEVERAL (* 8 JS-SEVERAL-COUNT) js-several-fill) (def (js-several-fill to) (term-words to (JS-SEVERAL-TERMS) (* 4 JS-SEVERAL-COUNT)))
;; The last of MANY rows of 8 bytes, each with its letter in the low bits of MASK, that doesn't come after letter C.
(def (letter-row rows many mask c)
  (rec go (lo 0 hi many) (if (<= (- hi lo) 1) (+ rows (<< lo 3)) (let (m (>> (+ lo hi) 1)) (if (< c (& (load4 rows (<< m 3)) mask)) (go lo m) (go m hi))))))
(rare (run-cased rows many c)
  (let (p (letter-row rows many 0x1fffff c) w (load4 p 0) away (- c (& w 0x1fffff)) odd (& (>> w 21) 1))
    (if (and (>= away 0) (< (>> away odd) (>> w 22)) (not (& away odd))) (& (+ c (load4 p 4)) 0xffffffff) c)))
(def (upper-of c) (if (< c 128) (other-case c 'a') (run-cased JS-UPPER-RUNS JS-UPPER-COUNT c)))
(def (lower-of c) (if (< c 128) (other-case c 'A') (run-cased JS-LOWER-RUNS JS-LOWER-COUNT c)))
(def (has-case? c) (or (!= (upper-of c) c) (!= (lower-of c) c)))
(rare (append-upper (out val) c) val
  (let (p (letter-row JS-SEVERAL JS-SEVERAL-COUNT 0xffff c) third (load2 p 6))
    (if (!= (load2 p 0) c) (append-utf8 out (upper-of c))
      (let (out (append-utf8 (append-utf8 out (load2 p 2)) (load2 p 4))) (if third (append-utf8 out third) out)))))
;; A sigma at the end of a word has a form of its own, and one capital has two small ones.
(rare (append-lower (out val) c (s val) i) val
  (if (= c 0x130) (append-utf8 (append-utf8 out 'i') 0x307)
    (and (= c 0x3a3) (> i 0) (has-case? (unit-at s (- i 1))) (not (and (< (+ i 1) (units s)) (has-case? (unit-at s (+ i 1)))))) (append-utf8 out 0x3c2)
    (append-utf8 out (lower-of c))))
(closed (js-cased (s val) from) val
  (let (s (flat s))
    (if (not (wide? s))
      (if (= from 'A')
        (let (n (str-len s) p (+ (int s) BYTES))
          (if (rec has-up (i 0) (if (>= i n) 0 (let (c (load1 p i)) (if (and (>= c 'A') (<= c 'Z')) 1 (has-up (+ i 1))))))
            (cased s from)
            s))
        (cased s from))
      (rec go (i 0 out (text-buffer))
        (if (>= i (units s)) (text-done out)
          (let (c (code-at s i)) (go (+ i 1 (two-units? c)) (if (= from 'a') (append-upper out c) (append-lower out c s i)))))))))

;; A pattern reads bytes. In a wide text a letter below 128 is its own byte, and of the others each byte above 127 stands for all that the pattern doesn't tell apart.
;; LETTER-CUTS: where a new kind begins, in order, as letter * 256 + byte. A pattern that names none of these letters knows only blanks and the two ends of a line.
(def KIND-OTHER 128) (def KIND-BLANK 129) (def KIND-LINE 130) (def KIND-PARAGRAPH 131) (def KINDS-USUAL 132)
(def CUTS-MOST 8192) (room LETTER-CUTS (* 4 CUTS-MOST)) (room CUTS-IN CUTS-MOST)
(room CUT-COUNT 8) (room CUT-KINDS 8) (room CUTS-NEW 8) (room CUTS-NAMED 8)   ; CUTS-NEW: the kinds have changed since the reading began. CUTS-NAMED: some are marked in CUTS-IN
(def USUAL-CUTS 18)
(data (USUAL-TERMS) 32896 0 41089 0 41344 0 32897 22 33152 22 129 32 2944 32 10370 32 10627 32 10880 32 12161 32 12416 32 24449 32 24704 32 129 48 384 48 65409 254 128 255)
(room USUAL-LETTERS (* 4 USUAL-CUTS) usual-fill) (def (usual-fill to) (term-words to (USUAL-TERMS) (* 2 USUAL-CUTS)))
(def (cut-word cuts i) (load4 (+ cuts (<< i 2)) 0))
;; The last cut that isn't behind letter C.
(def (cut-of cuts many c) (rec go (lo 0 hi many) (if (<= (- hi lo) 1) lo (let (m (>> (+ lo hi) 1)) (if (< c (>> (cut-word cuts m) 8)) (go lo m) (go m hi))))))
(def (cuts-begin) (if (= (load8 CUT-COUNT 0) 0) (do (copy LETTER-CUTS USUAL-LETTERS (* 4 USUAL-CUTS)) (clear-bytes CUTS-IN CUTS-MOST) (store8 CUT-COUNT 0 USUAL-CUTS) (store8 CUT-KINDS 0 KINDS-USUAL) (store8 CUTS-NEW 0 1))))
;; Letter C begins a cut: which one.
(closed (cut-at c)
  (let (many (load8 CUT-COUNT 0) i (cut-of LETTER-CUTS many c) w (cut-word LETTER-CUTS i))
    (if (= (>> w 8) c) i
      (do (if (= many CUTS-MOST) (re-wrong (str-text "too large")))
          (rec go (k many) (if (> k i) (do (store4 (+ LETTER-CUTS (<< k 2)) 0 (cut-word LETTER-CUTS (- k 1))) (store1 (+ CUTS-IN k) 0 (load1 (+ CUTS-IN (- k 1)) 0)) (go (- k 1)))))
          (store4 (+ LETTER-CUTS (<< (+ i 1) 2)) 0 (| (<< c 8) (& w 255))) (store8 CUT-COUNT 0 (+ many 1)) (store8 CUTS-NEW 0 1) (+ i 1)))))
;; The set at N gets the letters A to B, all above 127.
(closed (letters-named n a b)
  (cuts-begin)
  (let (from (cut-at a) to (if (>= b 0x10ffff) (load8 CUT-COUNT 0) (cut-at (+ b 1))))
    (store8 CUTS-NAMED 0 1)
    (rec go (i from) (if (< i to) (do (store1 (+ CUTS-IN i) 0 1) (re-add! n (& (cut-word LETTER-CUTS i) 255)) (go (+ i 1)))))))
;; The blanks above 127, or all others.
(closed (blanks-in n not)
  (rec go (i 0) (if (< i (load8 CUT-COUNT 0)) (let (w (cut-word LETTER-CUTS i)) (do (if (!= (js-white (>> w 8)) not) (re-add! n (& w 255))) (go (+ i 1)))))))
;; What a set names has kinds of its own: those that lie half in it are divided.
(room KIND-IN 256) (room KIND-OUT 256)
(closed (kinds-parted)
  (clear-bytes KIND-IN 256) (clear-bytes KIND-OUT 256)
  (let (many (load8 CUT-COUNT 0))
    (rec go (i 0) (if (< i many) (do (store1 (+ (if (load1 (+ CUTS-IN i) 0) KIND-IN KIND-OUT) (& (cut-word LETTER-CUTS i) 255)) 0 1) (go (+ i 1)))))
    (rec go (k 128) (if (< k 256)
      (do (store1 (+ KIND-IN k) 0 (if (and (load1 (+ KIND-IN k) 0) (load1 (+ KIND-OUT k) 0))
            (let (new (load8 CUT-KINDS 0)) (do (if (= new 256) (re-wrong (str-text "too large"))) (store8 CUT-KINDS 0 (+ new 1)) (store8 CUTS-NEW 0 1) new)) k)) (go (+ k 1)))))
    (rec go (i 0) (if (< i many)
      (let (w (cut-word LETTER-CUTS i)) (do (if (load1 (+ CUTS-IN i) 0) (store4 (+ LETTER-CUTS (<< i 2)) 0 (| (& w -256) (load1 (+ KIND-IN (& w 255)) 0)))) (store1 (+ CUTS-IN i) 0 0) (go (+ i 1))))))
    (store8 CUTS-NAMED 0 0)))
(def (named-in? c) (load1 (+ CUTS-IN (cut-of LETTER-CUTS (load8 CUT-COUNT 0) c)) 0))
;; With flag i all letters with the same capital as a named one are named too: first the capitals, then what else has them.
(def (cases-in n) (do (capitals-in n) (capitals-in n)))
(closed (capitals-in n)
  (rec go (p JS-UPPER-RUNS left JS-UPPER-COUNT)
    (if left
      (let (w (load4 p 0) first (& w 0x1fffff) step (+ 1 (& (>> w 21) 1)) end (+ first (* step (>> w 22))) far (load4 p 4))
        (rec each (c first)
          (if (< c end)
            (let (d (& (+ c far) 0xffffffff)) (do (if (and (>= d 128) (!= (named-in? c) (named-in? d))) (do (letters-named n c c) (letters-named n d d))) (each (+ c step))))))
        (go (+ p 8) (- left 1))))))
;; WIDE TEXT S as pattern PROG reads it: a byte for each unit, or with flag u for each letter. If one of them has two units, 4 bytes for each say where it stands,
;; and the word of the hash says that they are there.
(closed (as-kinds (s val) (prog val) whole) val
  (let (n (units s) pairs (and whole (rec any (i 0) (and (< i n) (or (two-units? (code-at s i)) (any (+ i 1)))))) out (str-room (if pairs (+ (* 5 n) 12) n))
        own (re-cuts prog) many (if own own USUAL-CUTS) cuts (if own (re-cuts-at prog) USUAL-LETTERS) places (kind-places out n))
    (rec go (i 0 k 0)
      (if (>= i n) (do (if pairs (do (store4 places (<< k 2) n) (store4 out 12 1))) (store4 out 8 k) out)
        (let (p (+ (int s) BYTES (<< i 1)) low (if pairs 0 (low-units p (- n i))))
         (if low (do (units-packed (+ (int out) BYTES k) p low) (go (+ i low) (+ k low)))
         (let (c (if pairs (code-at s i) (wide-at s i)))
          (store1 (+ (int out) k) BYTES (if (< c 128) c (& (cut-word cuts (cut-of cuts many c)) 255)))
          (if pairs (store4 places (<< k 2) i))
          (go (+ i 1 (two-units? c)) (+ k 1)))))))))
(def (kind-places (seen val) n) (+ (int seen) BYTES (align8 n)))
;; The patterns that have read recent wide texts, and what they saw: without letters of its own a pattern sees what others do.
(def SEEN-SLOTS 128)
(closed (seen-by (prog val) (s val)) val
  (let (whole (& (js-prog-flags prog) RE-UNICODE) who (if (re-cuts prog) prog (lua-bool whole))
        ring (let (r (loadv ROOTS R-SEEN)) (if (!= r 0) r (let (new (js-empty)) (do (store8 ROOTS R-SEEN new) (store8 ROOTS R-SEEN-TEXT (int-word 0)) (rec init (i 0) (if (< i (* 3 SEEN-SLOTS)) (do (raw-set new (int-word i) (int-word 0)) (init (+ i 1))))) (loadv ROOTS R-SEEN)))))
        h (& (^ (load4 s 8) (^ (load2 s 16) (if (str? who) (^ (load4 who 8) (load2 who 16)) (int who)))) (- SEEN-SLOTS 1))
        i0 (* h 3) i1 (* (^ h 1) 3) list (list-of ring) n (load4 list 8))
    (if (and (< (+ i0 2) n) (= (at list (+ i0 1)) s) (= (at list (+ i0 2)) who)) (at list (+ i0 3))
      (and (< (+ i1 2) n) (= (at list (+ i1 1)) s) (= (at list (+ i1 2)) who)) (at list (+ i1 3))
      (let (seen (as-kinds s prog whole) ring (loadv ROOTS R-SEEN)
            flip (int-of (loadv ROOTS R-SEEN-TEXT)) at (if flip i1 i0))
        (do (store8 ROOTS R-SEEN-TEXT (int-word (^ flip 1)))
            (raw-set ring (int-word at) s) (raw-set ring (int-word (+ at 1)) who) (raw-set ring (int-word (+ at 2)) seen)
            seen)))))
;; \p{NAME}: each name with the categories it stands for, or, above them, the bit that says it. Any and ASCII are told by their numbers.
(def (property-names) "Lu:1 Uppercase_Letter:1 Ll:2 Lowercase_Letter:2 Lt:4 Titlecase_Letter:4 LC:7 Cased_Letter:7 Lm:8 Modifier_Letter:8 Lo:16 Other_Letter:16 L:31 Letter:31 Mn:32 Nonspacing_Mark:32 Mc:64 Spacing_Mark:64 Me:128 Enclosing_Mark:128 M:224 Mark:224 Combining_Mark:224 Nd:256 Decimal_Number:256 digit:256 Nl:512 Letter_Number:512 No:1024 Other_Number:1024 N:1792 Number:1792 Pc:2048 Connector_Punctuation:2048 Pd:4096 Dash_Punctuation:4096 Ps:8192 Open_Punctuation:8192 Pe:16384 Close_Punctuation:16384 Pi:32768 Initial_Punctuation:32768 Pf:65536 Final_Punctuation:65536 Po:131072 Other_Punctuation:131072 P:260096 Punctuation:260096 punct:260096 Sm:262144 Math_Symbol:262144 Sc:524288 Currency_Symbol:524288 Sk:1048576 Modifier_Symbol:1048576 So:2097152 Other_Symbol:2097152 S:3932160 Symbol:3932160 Zs:4194304 Space_Separator:4194304 Zl:8388608 Line_Separator:8388608 Zp:16777216 Paragraph_Separator:16777216 Z:29360128 Separator:29360128 Cc:33554432 Control:33554432 cntrl:33554432 Cf:67108864 Format:67108864 Cs:134217728 Surrogate:134217728 Co:268435456 Private_Use:268435456 Cn:536870912 Unassigned:536870912 C:1040187392 Other:1040187392 =Assigned:536870911 =Any:1073741823 =ID_Start:1099511627776 =IDS:1099511627776 =ID_Continue:2199023255552 =IDC:2199023255552 =Alphabetic:4398046511104 =Alpha:4398046511104 =Uppercase:8796093022208 =Upper:8796093022208 =Lowercase:17592186044416 =Lower:17592186044416 =Case_Ignorable:35184372088832 =CI:35184372088832 ")
;; What the N letters at P stand for, or 0. ALONE: no category was asked for in front of it.
(rare (property-of p n alone)
  (let (all (property-names) end (+ all 8 (load8 all 0)))
    (rec go (q (+ all 8))
      (if (>= q end) 0
        (let (own (= (load1 q 0) '=') at (+ q own) to (byte-behind at ':') next (+ 1 (byte-behind to ' ')))
          (if (and (= (- to at) n) (or alone (not own)) (bytes-alike? p at n)) (rec number (i (+ to 1) v 0) (if (= (load1 i 0) ' ') v (number (+ i 1) (+ (* v 10) (- (load1 i 0) '0')))))
            (go next)))))))
(def (byte-behind p c) (rec go (p p) (if (= (load1 p 0) c) p (go (+ p 1)))))
(def (has-property? w what) (if (>> what 40) (!= (& (& w 2016) (<< (>> what 40) 5)) 0) (& (>> what (& w 31)) 1)))
;; The set at N gets the letters of that property, or all others.
(closed (property-in n what not)
  (rec go (i 0 from -1)
    (let (w (if (< i JS-LETTER-COUNT) (letters-row i) 0) in (and (< i JS-LETTER-COUNT) (!= (has-property? w what) not)))
      (if (and (>= from 0) (not in)) (re-between n from (- (if (< i JS-LETTER-COUNT) (>> w SAYS) 0x110000) 1)))
      (if (< i JS-LETTER-COUNT) (go (+ i 1) (if (not in) -1 (>= from 0) from (>> w SAYS)))))))
