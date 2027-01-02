;; MIX: rows and facts in, fewer rows with more facts out, in one walk forward.
;;
;; Each value is made once, in its final form, from the facts of its inputs: known at once (calc), equal to one that is there, decided by ranges,
;; or a new row. A call is opened if that pays. A way whose test is known is the only one that is walked.
;; Everything mix believes is written through `note!`, so a way, or a trial that didn't pay, is taken back in one step.
(use "core/bounds.qc")
(use "qx/blocks.qc")
(use "core/terms.qc")
(use "mix/rules.qc")
(use "mix/examples.qc")
;; TRAIL: address and old value of everything that was noted.
(def TRAIL TURNS-1)
(def (trail) (load8 TRAIL-AT 0))
(def (note! p v) (note-in TRAIL TRAIL-AT p v))
(def (note-in trail at p v)
  (let (old (load8 p 0))
    (if (!= old v)
      (let (n (load8 at 0) t (+ trail (* 16 n)))
        (store8 t 0 p) (store8 t 8 old) (store8 at 0 (+ n 1))
        (store8 p 0 v)))))
(rare (undo mark) (undo-in TRAIL TRAIL-AT mark))
(rare (undo-in trail at mark)
  (let (end (load8 at 0))
    (if (> end mark)
      (let (stop (+ trail (<< mark 4)))
        (rec go (t (+ trail (<< (- end 1) 4)))
          (store8 (load8 t 0) 0 (load8 t 8))
          (if (> t stop) (go (- t 16))))
        (store8 at 0 mark)))))
;; What a walk says of the program outlives it, but not the round of a loop that is walked again.
(def SAID TURNS-6)
(def (learn! p v) (note-in SAID SAID-AT p v))

;; Mix's own memory: what a function takes is given back when the function is done.
(def SPACE TURNS-2)
(def (space n) (let (a (load8 SPACE-AT 0)) (store8 SPACE-AT 0 (+ a (& (+ n 7) -8))) (+ SPACE a)))

;; FACTS of the new registers
(def (lo r) (fact-lo (range-at r)))
(def (hi r) (fact-hi (range-at r)))
(def (range r l h) (and (<= l (lo r)) (<= (hi r) h)))
(def (known r) (= (lo r) (hi r)))
(def (being r) (load8 (made-entry r) 24))
(rare (being! r s) (do (note! (+ (made-entry r) 24) s) r))
;; What object a register holds, if it holds an address: the object's first byte, + 256 * who it is; 0 = not known. An identity below 65536 is what
;; stands in the 4 bytes behind the object's first word. GIVEN: the same for the parameters of the function that mix gets.
(def (given-range f i) (if (and (= (load8 GIVEN-RANGES 0) f) (< i 8)) (+ GIVEN-RANGE (<< i 4)) (param-range f i)))
;; What object r is, if it is one, as far as a load of its first byte has shown it too.
(def (what-of r) (if (being r) (being r) (let (n (load8 (equal-place 16 r 0) 0)) (if (and n (known (- n 1))) (lo (- n 1)) (let (u (recall r 0 17)) (if (and u (known (- u 1))) (& (lo (- u 1)) 255) (let (w (recall r 0 19)) (if (and w (known (- w 1))) (& (lo (- w 1)) 255) 0))))))))
(def (is r v) (and (= (lo r) v) (= (hi r) v)))
;; How a register was made and what object it holds: op, a, b, being in 32 bytes; op NONE for parameters and for registers that are written more than once.
(def MADE TURNS-4)
(def (made-entry r) (+ MADE (<< r 5)))
(def (made-op r) (load4 (made-entry r) 0))
(def (made-a r) (load8 (made-entry r) 8))
(def (made-b r) (load8 (made-entry r) 16))
(def KNOWN-BITS TURNS-9)
(def (bits-at r) (+ KNOWN-BITS (<< r 4)))
(def (bits! r z o) (let (p (bits-at r)) (store8 p 0 z) (store8 p 8 o) r))
(def (bits-note! r z o)
  (if (and (!= (kind r) NUM) (or z o))
    (let (p (bits-at r))
      (if z (note! p (| (load8 p 0) z)))
      (if o (note! (+ p 8) (| (load8 p 8) o)))
      (let (nz (load8 p 0) no (load8 p 8))
        (if (& (| nz no) LOWEST) (narrow r no (^ nz -1)))))))
(def (same-prefix l h) (if (< (^ l h) 0) 0 (= l h) -1 (^ (- (<< 2 (top-bit (^ l h))) 1) -1)))
(def (known-zeros r)
  (if (= (kind r) NUM) 0 (known r) (^ (lo r) -1)
    (| (load8 (bits-at r) 0) (& (same-prefix (lo r) (hi r)) (^ (lo r) -1)))))
(def (known-ones r)
  (if (= (kind r) NUM) 0 (known r) (lo r)
    (| (load8 (bits-at r) 8) (& (same-prefix (lo r) (hi r)) (lo r)))))
(def (made! r op a b) (let (m (made-entry r)) (store8 m 0 op) (store8 m 8 a) (store8 m 16 b) (store8 m 24 0) (store8 (example-at r) 0 0) (bits! r 0 0)))
;; A register of which nothing is known yet, and WHY: 1 read from memory, 2 another form of a value, 3 what the test of a form gives, 4 ways meet,
;; 5 new from the system, 6 a loop changes it, 7 the answer of a call, 8 given by the caller, 9 a word of an object that stays in registers.
(def (fresh-register k why) (made! (register k) NONE 0 why))
(def (ranged! r lo hi) (let (f (range-at r)) (store8 f 0 lo) (store8 f 8 hi) r))
(def (low-zeros m) (if (= m 0) -1 (- (& m (- 0 m)) 1)))
(def (bits-for op r a b)
  (let (za (known-zeros a) oa (known-ones a) zb (known-zeros b) ob (known-ones b))
    (case op
      (1 54) (bits! r za oa)
      (24 25) (if (and (= op 24) (= (& (^ za -1) (^ zb -1)) 0)) (bits! r (& za zb) (| oa ob))
                (and (= op 25) (= (& (^ zb -1) (^ oa -1)) 0)) (bits! r (| za (& oa ob)) (& oa zb))
                (let (m (| (^ za -1) (^ zb -1)) unk (| (^ (| za oa) -1) (^ (| zb ob) -1)) ak (low-zeros unk) s (if (= op 24) (+ oa ob) (- oa ob)))
                  (bits! r (| (low-zeros m) (& ak (^ s -1))) (& ak s))))
      26 (let (ma (^ za -1) mb (^ zb -1))
           (if (or (= ma 0) (= mb 0)) (bits! r -1 0)
             (let (unk (| (^ (| za oa) -1) (^ (| zb ob) -1)) ak (low-zeros unk) p (* oa ob))
               (bits! r (| (low-zeros (* (& ma (- 0 ma)) (& mb (- 0 mb)))) (& ak (^ p -1))) (& ak p)))))
      30 (bits! r (| za zb) (& oa ob))
      31 (bits! r (& za zb) (| oa ob))
      32 (bits! r (| (& za zb) (& oa ob)) (| (& za ob) (& oa zb)))
      33 (if (known b) (let (k (& (lo b) 63)) (bits! r (| (<< za k) (if (= k 0) 0 (- (<< 1 k) 1))) (<< oa k))) r)
      34 (if (known b) (let (k (& (lo b) 63)) (bits! r (| (>> za k) (if (= k 0) 0 (^ (>> -1 k) -1))) (>> oa k))) r)
      35 (if (known b) (let (k (& (lo b) 63)) (bits! r (>>> za k) (>>> oa k))) r)
      r)))

;; EQUAL: the values that are there now, by how they were made (from core operations without memory only).
;; Pack two register numbers and the operation. The upper half of the product: constants can differ only in their high bits.
;; An odd stride visits every slot in a power-of-two table. After four misses try the next table unless this is the last.
(def EQUAL-BYTES (<< 1 21))
(room EQUAL EQUAL-BYTES)
(room EQUAL-START 8)
(def (equal-place op a b)
  (let (first (>>> (* (^ (+ (<< op 32) (<< b 16)) a) GOLDEN-MULTIPLIER) 32))
    (rec go (size (load8 EQUAL-START 0) h first i first tries 4)
      (let (p (+ (- EQUAL 4096) (+ size (& (<< i 3) (- size 8)))) r (load8 p 0))
        (if (or (= r 0) (let (m (made-entry (- r 1))) (and (= (load4 m 0) op) (= (load8 m 8) a) (= (load8 m 16) b)))) p
          (or (!= tries 1) (= size (<< 1 20))) (go size h (+ i (| 1 (>> h 16))) (- tries 1))
          (go (* 2 size) (>> h 3) (>> h 3) 4))))))

;; CONSTANTS: op 0 with the value and the kind. In a bound program one is made once and holds on every way: its row is put in front when all is done.
;; Not in a function of the system: mix reads that again, and what follows a call there tells it how the answer is used.
;; CONSTANTS says where one was made last: it is that one still if the register is there and was made so.
(def CONSTANT-BITS 12)    ; a function of 225 rows has made 1,200 of them
(room CONSTANTS (<< 2 CONSTANT-BITS))
(def (constant-is? r v k) (let (m (made-entry r)) (and (>= r 0) (< r (load8 REGISTERS 0)) (= (load4 m 0) 0) (= (load8 m 8) v) (= (load8 m 16) k))))
(def (new-const v k) (let (r (register k)) (do (if (not (load8 BOUND 0)) (put-const r v)) (made! r 0 v k) (ranged! r v v))))
(def (const v k)
  (let (p (equal-place 0 v k))
    (if (load8 p 0) (- (load8 p 0) 1)
      ;; Another constant that is still there keeps its place: this one looks further. One that is pushed out is made again, and then two equal values look different.
      (rec go (i (>> (* (+ v k) GOLDEN-MULTIPLIER) (- 64 CONSTANT-BITS)) tries 256)
        (let (at (+ CONSTANTS (<< (& i (- (<< 1 CONSTANT-BITS) 1)) 1)) had (- (load2 at 0) 1) mine (and (load8 BOUND 0) (constant-is? had v k)))
          (if (and tries (not mine) (load8 BOUND 0) (>= had 0) (< had (load8 REGISTERS 0)) (= (made-op had) 0)) (go (+ i 1) (- tries 1))
            (let (r (if mine had (new-const v k))) (do (store2 at 0 (+ r 1)) (note! p (+ r 1)) r))))))))
(closed (constants-first)
  (let (all (load8 REGISTERS 0) old (rows)
        n (rec go (r 0 n 0) (if (= r all) n (go (+ r 1) (+ n (= (made-op r) 0))))))
    (rec go (i (- old 1))
      (if (>= i 0)
        (let (to (row (+ i n)))
          (store8 to 0 (load8 (row i) 0))
          (if (and (< (row-op to) 8) (& (>> 0xec (row-op to)) 1)) (place! to (+ (row-place to) n)))
          (go (- i 1)))))
    (store8 ROW-COUNT 0 0)
    (rec go (r 0) (if (< r all) (do (if (= (made-op r) 0) (put-const r (made-a r))) (go (+ r 1)))))
    (store8 ROW-COUNT 0 (+ old n))))
(def (simple r) (if (and (known r) (!= (made-op r) 0)) (let (c (const (lo r) (kind r))) (if (and (being r) (not (being c))) (being! c (being r)) c)) r))
(def (int-const v) (const v INT))

;; A constant too long for an instruction costs a word in memory or a register. So the next sum of the same value with one near it is worked out from the
;; first: an address then adds the rest for nothing. What is known of the sum says how it came from the value; only its row is the shorter one.
(room LONG-SUMS 2048)     ; the newest sum of a value, + 1
(def (put-long-sum r a b)
  (let (p (+ LONG-SUMS (<< (& a 255) 3)) had (- (load8 p 0) 1) of-a (and (>= had 0) (= (made-op had) 24) (= (made-a had) a) (known (made-b had)))
        rest (if of-a (- (lo b) (lo (made-b had))) 0))
    (do (if (and of-a (u< (+ rest 4096) 8192)) (let (c (int-const rest)) (put 24 r had c)) (put 24 r a b))
        (note! p (+ r 1)))))
;; MAKE: a value from an operation without memory.
(def (make op a0 b0)
  (if (and (= op 36) (load8 FORMS 0)
           (or (and (known b0) (made-by-form? a0) (< (seen-what a0) SOME-FORM) (!= (seen-what (const (lo b0) VAL)) (seen-what a0)))
               (and (known a0) (made-by-form? b0) (< (seen-what b0) SOME-FORM) (!= (seen-what (const (lo a0) VAL)) (seen-what b0)))
               (and (made-by-form? a0) (made-by-form? b0) (< (seen-what a0) SOME-FORM) (< (seen-what b0) SOME-FORM) (!= (seen-what a0) (seen-what b0)))))
    (int-const 0)
    (make-word op (written-as a0 INT) (if (one op) 0 (written-as b0 INT)))))
(def (make-word op a0 b0)
  (let (a (simple a0) b (if (one op) 0 (simple b0)) ka (known a) kb (or (one op) (known b)))
    (if (and ka kb (gives? op (lo a) (lo b))) (const (calc op (lo a) (lo b)) (result op))
      ;; A constant goes last. Give commutative expressions one key.
      (and (or ka (and (not kb) (> a b))) (case op (24 26 29 30 31 32 36 40 42 45) 1 0)) (made-new op b a)
      (and (= op 36) kb (= (lo b) 0) (boxed-float? a)) (int-const 0)
      (and (= op 38) kb (= (lo b) (<< 0xfff9 48)) (float-bits? a)) (int-const 1)
      (made-new op (if (and (= op 36) kb (= (lo b) 0)) (tested a) a) b))))
(closed (made-new op a b)
  (let (kb (if (not (one op))
             (case op
               36 (if (!= (| (& (known-ones a) (known-zeros b)) (& (known-zeros a) (known-ones b))) 0) (no) 0)
               30 (if (= (| (known-zeros a) (known-zeros b)) -1) (no)
                    (= (& (^ (known-zeros a) -1) (known-ones b)) (^ (known-zeros a) -1)) (+ a 1)
                    (= (& (^ (known-zeros b) -1) (known-ones a)) (^ (known-zeros b) -1)) (+ b 1) 0)
               31 (if (= (| (known-ones a) (known-ones b)) -1) (+ (int-const -1) 1)
                    (= (& (known-ones a) (^ (known-zeros b) -1)) (^ (known-zeros b) -1)) (+ a 1)
                    (= (& (known-ones b) (^ (known-zeros a) -1)) (^ (known-zeros a) -1)) (+ b 1) 0)
               0) 0)
        v (if kb kb (rule op a b)))
    (if v (- v 1)
      (do (between op a b)
          (if (= (load8 LOW 0) (load8 HIGH 0)) (const (load8 LOW 0) (result op))
            (let (p (equal-place op a b))
              (if (load8 p 0) (let (r (- (load8 p 0) 1)) (do (narrow r (load8 LOW 0) (load8 HIGH 0)) r))   ; a and b may be known better by now
                (let (r (made! (register (result op)) op a b))
                  (note! p (+ r 1))
                  (if (and (= op 24) (known b) (not (in-bits (lo b) (lo b) LONG-BITS))) (put-long-sum r a b) (put op r a b))
                  (if (and (= op 36) (known b) (range a (& (lo b) -2) (| (lo b) 1))) (kind! r (| INT TWINS)))
                  (if (not (one op)) (bits-for op r a b))
                  (let (z (load8 (bits-at r) 0) o (load8 (bits-at r) 8)
                        ok (and (!= (kind r) NUM) (& (| z o) LOWEST))
                        l (if ok (max (load8 LOW 0) o) (load8 LOW 0))
                        h (if ok (min (load8 HIGH 0) (^ z -1)) (load8 HIGH 0)))
                    (if (<= l h) (ranged! r l h) (ranged! r (load8 LOW 0) (load8 HIGH 0))))))))))))
;; A RULE gives 1 + the register, or 0: what is sure already, an identity (rules.qc), or what the machine does for less.
(def (rule-word r) (if (stable-copy? r INT) (made-a r) r))
;; An object with a tag put on and taken off again is that object, also after it has moved: 1 + its word as it is now, or 0.
(closed (untagged a m)
  (let (v (holder a) n (if (= (made-op v) 1) (made-a v) v))
    (if (and (known m) (= (kind v) VAL) (= (made-op n) 31) (known (made-b n)) (= (& (lo (made-b n)) (lo m)) 0))
      (let (w (holder (made-a n))) (if (= (kind w) VAL) (+ (make 30 (moved w INT) m) 1) 0))
      0)))
(def (rule op a b)
  (let (s (if (u< (- op 36) 3) (compared op a b) 0) s (if (= op 30) (untagged a b) s) r (if s s (u< (- op 24) 15) (ruled op (rule-word a) (rule-word b)) 0)) (if r r (dearer op a b))))
(def (yes) (+ (int-const 1) 1))
(def (no) (+ (int-const 0) 1))
;; What a question asked before says of this one, even when the two intervals overlap: 1 yes, -1 no, 0 nothing. Two that are equal are asked in one order
;; (make-word). A question of two is one fact, however it is asked: BEFORE: op a b or op b a says it, or that they aren't equal.
(def (answered-before op a b) (let (n (load8 (equal-place op a b) 0)) (if n (answer-of (- n 1)) 0)))
(def (equal-before a b) (if (or (known a) (and (not (known b)) (> a b))) (answered-before 36 b a) (answered-before 36 a b)))
(def (before op a b)
  (let (l (answered-before op a b))
    (if l l
      (let (g (answered-before op b a) e (if (> g 0) 1 (equal-before a b)))
        (if (> e 0) -1 (and (< g 0) (< e 0)) 1 0)))))
(def (equal-by op a b)
  (let (l (answered-before op a b) g (answered-before op b a)) (if (or (> l 0) (> g 0)) -1 (and (< l 0) (< g 0)) 1 0)))
;; Conversion can round the integer, but the result is always integral.
(def (exact-float a) (range (made-a a) (- 0 (<< 1 53)) (<< 1 53)))
(closed (exact-float-const? r)
  (and (known r) (< (& (>> (lo r) 52) 2047) 1076)
       (or (= (& (lo r) HIGHEST) 0) (= (calc 48 (calc 49 (lo r) 0) 0) (lo r)))))
(closed (float-const-int r) (if (= (& (lo r) HIGHEST) 0) 0 (calc 49 (lo r) 0)))
(def (sums-fit a b) (sum-range-fits (lo a) (hi a) (lo b) (hi b)))
(def (subs-fit a b) (and (!= (lo b) LOWEST) (sum-fits (lo a) (- 0 (hi b))) (sum-fits (hi a) (- 0 (lo b)))))
(def (mul-fits a b) (muls-fit (lo a) (hi a) (lo b) (hi b)))
(def (high-power? b) (and (known b) (>= (lo b) (<< 1 24)) (= (& (lo b) (- (lo b) 1)) 0)))
(def (bounded-by j b) (let (l (load8 LOOPS 0)) (and l (= (load8 l 248) (+ j 1)) (= (load8 l 256) b))))
;; `rarely x` is x under another name. Where x turns out to be what it is asked for, nothing was in doubt, so the way isn't cold.
(def (renamed? r x) (and (= (made-op r) 54) (= (made-a r) x) (do (surely r (- (load8 ROW-COUNT 0) 1)) 1)))
(def (surely r i) (and (>= i 0) (if (and (= (row-op (row i)) 54) (= (row-d (row i)) r)) (store1 (row i) 0 1) (surely r (- i 1)))))
(def (from-float? r) (if (= (made-op r) 1) (from-float? (made-a r)) (= (made-op r) 48)))
;; What is no object, and not below 0 nor above BELOW-TAG, is one of these two. `a u< x + a` with a = -BELOW-TAG asks whether x is neither: x, or NONE.
(def (asked-object a b)
  (if (and (is a (- 0 BELOW-TAG)) (= (made-op b) 24) (is (made-b b) (- 0 BELOW-TAG)))
    (let (x (holder (made-a b))) (if (range x 0 BELOW-TAG) x NONE)) NONE))
;; What is already sure of a comparison: by what the two lie in, or by one that was made before.
(closed (compared op a b)
  (let (signs (and (>= (^ (lo a) (hi a)) 0) (>= (^ (lo b) (hi b)) 0))
        is (case op
             36 (if (or (= a b) (renamed? a b) (renamed? b a)) 1
                  (or (< (hi a) (lo b)) (< (hi b) (lo a))
                      (and (is b LOWEST) (from-float? a)) (and (is a LOWEST) (from-float? b))) -1
                  (let (e (equal-before a b) s (if e e (equal-by 37 a b))) (if s s (equal-by 38 a b))))
             37 (if (< (hi a) (lo b)) 1 (or (= a b) (>= (lo a) (hi b)) (bounded-by b a)) -1 (known b) 0
                  (let (s (before 37 a b)) (if (or s (< (lo a) 0) (< (lo b) 0)) s (before 38 a b))))
             (if (= a b) -1
               (and signs (u< (hi a) (lo b))) 1
               (and signs (not (u< (lo a) (hi b)))) -1
               (let (x (asked-object a b)) (and (!= x NONE) (= (being x) NIL))) -1
               (let (u (before 38 a b) s (if u 0 (before 37 a b))) (if u u (if (>= (if (> s 0) (lo a) (lo b)) 0) s 0))))))
    (case is 1 (yes) -1 (no) 0)))
(rare (power v) (if (and (> v 1) (= (& v (- v 1)) 0)) (top-bit v) 0))
;; n = ceil(log2(v)), k = 62+n, M = floor(2^k/v)+1. Rounding moves a/v away
;; from zero by |a|*(v-r)/(v*2^k), r = 2^k mod v. Keep the error below 1/v,
;; doubling the precision once if necessary (then v is not a power of two).
;; Thus floor gives truncation less one for a<0, even at exact multiples.
(def (bounded-dividend a) (range a (- 0 (<< 1 61)) (<< 1 61)))
;; Signed remainders need the quotient, sign correction and another product.
;; Where the machine divides about as fast, only a multiply-add dependency chain takes them.
(def (divides v a quotient)
  (and (> v 1) (< v (<< 1 47))
       (or SLOW-DIVISION (!= (power v) 0) (bounded-dividend a) quotient (>= (lo a) 0)
           (and (= (made-op a) 24) (or (= (made-op (made-a a)) 26) (= (made-op (made-b a)) 26))))))
;; A short dividend needs no upper half: with |a| <= m and 2^k > 2*m*v the product with M = floor(2^k/v)+1 fits one word. It is above a/v by less than 1/(2v)
;; away from zero. So floor gives the same as above, and with MORE = m added before the shift, which is less than 1/(2v) too, the true floor for every a.
(def SHORT-DIVIDEND (<< 1 30))
(def (short-dividend? a v) (and (range a (- 0 SHORT-DIVIDEND) SHORT-DIVIDEND) (< v SHORT-DIVIDEND)))
(def (most-of a) (max (- 0 (lo a)) (hi a)))
(rare (over-short a v more)
  (let (k (+ (top-bit (* (max 1 (most-of a)) v)) 2)) (make 35 (make 24 (make 26 a (int-const (+ (/ (<< 1 k) v) 1))) (int-const more)) (int-const k))))
;; (x^s)/v with s the sign of x is floor(x/v)^s, and who divides downward takes that s back.
(def (signed-by a) (if (and (= (made-op a) 32) (= (made-op (made-b a)) 35) (is (made-b (made-b a)) 63) (= (made-a (made-b a)) (made-a a))) (made-a a) NONE))
(rare (quotient-of a v)
  (let (x (signed-by a))
    (if (and (!= x NONE) (not (power v)) (short-dividend? x v))
      (let (q (over-short x v (most-of x))) (do (narrow q (- (/ (+ (lo x) 1) v) 1) (/ (max 0 (hi x)) v)) (make 32 q (made-b a))))
      (over a v))))
;; QC division truncates. Bias negative dividends before a right shift unless the low bits are all zero.
(rare (over a v) (if (power v) (over-power a v (power v)) (over-other a v)))
(rare (over-power a v k)
  (let (q (make 35 (if (or (>= (lo a) 0) (= (& (known-zeros a) (- v 1)) (- v 1))) a (make 24 a (make 34 (make 35 a (int-const 63)) (int-const (- 64 k))))) (int-const k)))
    (do (narrow q (/ (lo a) v) (/ (hi a) v)) q)))
(rare (over-other a v)
  (let (n (+ (top-bit (- v 1)) 1)
        q (if (short-dividend? a v) (over-short a v 0) (rec go (k (+ n 62) q 0 r 1)
            (if (> k 0)
              (let (r (+ r r) more (>= r v)) (go (- k 1) (+ q q more) (if more (- r v) r)))
              (or (bounded-dividend a) (< (- v r) (<< 1 (- n 1))))
                (make 35 (make 29 a (int-const (+ q 1))) (int-const (- n 2)))
              ;; The extra bit makes M signed M-2^64, so add a back.
              (let (by (+ q q (>= (+ r r) v) 1))
                (make 35 (make 24 (make 29 a (int-const by)) a) (int-const (- n 1))))))))
    (if (< (lo a) 0) (make 25 q (make 35 a (int-const 63))) (do (narrow q 0 (/ (hi a) v)) q))))
;; What no identity says: the machine's prices, and floats that hold whole numbers.
(given PLAIN-WORDS 8)    ; 1 for a language whose words are numbers and nothing else: no guess is made of what they hold, and it sees the bits of a NaN, so a sum with nothing isn't what went in, as the machine makes a signalling NaN a quiet one
(closed (dearer op a b)
  (let (v (if (one op) 0 (lo b)) whole (and (= (made-op a) 48) (exact-float a)) other (if (known b) (if (exact-float-const? b) (int-const (float-const-int b)) NONE) (and (= (made-op b) 48) (exact-float b)) (made-a b) NONE))
    (case op
      27 (if (and (known b) (divides v a 1)) (+ (quotient-of a v) 1) 0)
      28 (if (and (known b) (divides v a 0)) (let (r (make 25 a (make 26 (over a v) b))) (do (narrow r (if (< (lo a) 0) (- 1 v) 0) (- v 1)) (+ r 1))) 0)
      37 (if (and (>= (lo a) 0) (or (and (is a 0) (>= (lo b) 0)) (high-power? b))) (+ (make 38 a b) 1) 0)
      38 (if (and (not (is a 0)) (not (high-power? b)) (>= (^ (lo a) (hi a)) 0) (>= (^ (lo b) (hi b)) 0) (>= (^ (lo a) (lo b)) 0)) (+ (make 37 a b) 1)
           ;; A sum above a negative word is so only until it is none itself: one end is asked for, where the other one is known.
           (and (known a) (= (made-op b) 24) (< (lo a) (lo b)) (< (lo a) 0) (>= (hi b) 0) (known (made-b b)) (sums-fit (made-a b) (made-b b)))
             (+ (make 37 (made-a b) (int-const (- 0 (lo (made-b b))))) 1) 0)
      40 (if (or (and (is b LOWEST) (not (load8 PLAIN-WORDS 0))) (and (is b 0) (= (made-op a) 48))) (+ a 1) 0)
      41 (if (and (is b 0) (not (load8 PLAIN-WORDS 0))) (+ a 1) 0)
      42 (if (and (is b 0x3ff0000000000000) (not (load8 PLAIN-WORDS 0))) (+ a 1)
           (is b 0x4000000000000000) (+ (make 40 a a) 1)
           (and (is b 0x3fe0000000000000) (= (made-op a) 48) (exact-float a) (& (known-zeros (made-a a)) 1))
             (+ (make 48 (make 34 (made-a a) (int-const 1)) 0) 1) 0)  ; twice as much is a sum, which is ready sooner
      43 (let (e (& (>> v 52) 2047)) (if (and (known b) (= (& v 0xfffffffffffff) 0) (> e 1) (< e 2046)) (+ (make 42 a (const (| (& v LOWEST) (<< (- 2046 e) 52)) NUM)) 1) 0))
      49 (if (and (= (made-op a) 48) (exact-float a)) (+ (made-a a) 1) 0)
      50 (if (or (= (made-op a) 48) (= (made-op a) 50)) (+ a 1) (floor-int-div a))
      29 (if (and (>= (lo a) 0) (>= (lo b) 0) (muls-fit (lo a) (hi a) (lo b) (hi b))) (no) 0)
      (45 46 47) (if (and (= a b) (= (made-op a) 48)) (if (= op 46) (no) (yes))
                   (and whole (!= other NONE))
                     (if (= op 47) (+ (make 36 (make 37 other (made-a a)) (int-const 0)) 1) (+ (make (- op 9) (made-a a) other) 1))
                   (and (known a) (exact-float-const? a) (= (made-op b) 48) (exact-float b))
                     (let (ai (int-const (float-const-int a)) bi (made-a b))
                       (if (= op 47) (+ (make 36 (make 37 bi ai) (int-const 0)) 1) (+ (make (- op 9) ai bi) 1)))
                   0)
      0)))

;; For negative x and positive y, floor(x/y) is the complement of (-1-x)/y.
;; With |x|, y at most 2^51 both inputs and any integral quotient are exact.
;; Otherwise the distance to an integer is at least 1/y, the rounding error at most 1/(4y).
(def (div-down x y)
  (let (sign (make 35 x (int-const 63))) (make 32 (make 27 (make 32 x sign) y) sign)))
(def (floor-int-div a)
  (let (op (made-op a) x (if (or (= op 42) (= op 43)) (made-a a) NONE) y (if (or (= op 42) (= op 43)) (made-b a) NONE))
    (if (and (!= x NONE) (= (made-op x) 48)
             (range (made-a x) (- 0 (<< 1 51)) (<< 1 51)))
      (let (xi (made-a x))
        (if (= op 43)
          (if (and (= (made-op y) 48) (let (yi (made-a y)) (and (>= (lo yi) 1) (<= (hi yi) (<< 1 51)))))
            (+ (make 48 (div-down xi (made-a y)) 0) 1)
            (and (known y) (exact-float-const? y) (>= (float-const-int y) 1) (<= (float-const-int y) (<< 1 51)))
              (+ (make 48 (div-down xi (int-const (float-const-int y))) 0) 1)
            0)
          (if (known y)
            (let (bits (lo y) e (& (>> bits 52) 2047) k (- 1023 e))
              (if (and (= (& bits LOWEST) 0) (= (& bits 0xfffffffffffff) 0) (>= k 1) (< k 64))
                (+ (make 48 (make 35 xi (int-const k)) 0) 1) 0))
            0)))
      0)))

(def (between op a b)
  (bounds op (lo a) (hi a) (if (two op) (lo b) 0) (if (two op) (hi b) 0))
  ;; Subtracting a subset of the bits of a only clears those bits.
  (if (and (= op 25) (>= (lo a) 0) (= (made-op b) 30) (or (= a (made-a b)) (= a (made-b b))))
    (store8 LOW 0 (max 0 (load8 LOW 0))))
  ;; With its own sign: a ^ s is a or -1 - a, and a rest gets what it is short of, if that is more than it can lack.
  (if (and (= op 32) (sign-of? b a)) (in-bounds 0 (max (hi a) (- -1 (lo a))))
    (and (= op 24) (= (made-op b) 30))
      (let (x (made-a b) y (made-b b) k (if (known x) x y) s (if (known x) y x))
        (if (and (known k) (sign-of? s a) (>= (lo a) (- 0 (lo k))) (> (lo k) 0)) (in-bounds 0 (max (hi a) (- (lo k) 1)))))))
;; What is not below 0 takes the sign of s by m ^ s.
(def (sign-of? s a)
  (and (= (made-op s) 35) (is (made-b s) 63)
       (or (= (made-a s) a) (and (= (made-op a) 32) (or (and (= (made-b a) s) (>= (lo (made-a a)) 0)) (and (= (made-a a) s) (>= (lo (made-b a)) 0)))))))
(def (in-bounds l h) (both (max l (load8 LOW 0)) (min h (load8 HIGH 0))))

(def ONE-OR-NIL 64)     ; made by a join: it is the word a or 0
;; Was r found to be another word than V before? What is refused inside its range doesn't show in its ends.
(def (refused-as? r v k) (let (c (load8 (equal-place 0 v k) 0) e (if c (load8 (equal-place 36 r (- c 1)) 0) 0)) (and e (is (- e 1) 0))))
(def (refused? r v) (or (refused-as? r v INT) (refused-as? r v VAL)))
;; LEARN: register r was tested and is TRUTH (0 or not 0). NARROW: r lies in l..h; what it was made from learns with it, and its plain copy.
(closed (narrow r l h)
  (let (nl (max l (lo r)) nh (min h (hi r)) end (and (= (being r) NIL) (>= nl 0) (<= nh BELOW-TAG))
        nl (if (and end (> nl 0)) BELOW-TAG nl) nh (if (and end (< nh BELOW-TAG)) 0 nh))
    (if (and (<= nl nh) (or (!= nl (lo r)) (!= nh (hi r))))
      (let (f (range-at r) op (made-op r) a (made-a r) b (made-b r))
        (note! f nl)
        (note! (+ f 8) nh)
        (let (k (if (= (kind r) VAL) INT (= (kind r) INT) VAL 0) m (if k (recall r 0 k) 0) c (if m m (if k (load8 (equal-place 1 r k) 0) 0))) (if c (narrow (- c 1) nl nh)))
        (if (and (= nl nh) (two op) (known b))
          (let (v (lo b))
            (if (= op 30) (do (bits-note! a (& v (^ nl -1)) (& v nl))
                              (if (and (= v 1) (< (lo a) HIGHEST) (= (hi a) (+ (lo a) 1)))
                                (let (w (if (= (& (lo a) 1) nl) (lo a) (hi a))) (narrow a w w))))
                (= op 31) (bits-note! a (^ nl -1) (& (^ v -1) nl))
                (and (= op 33) (> v 0) (< v 64)) (let (m (>> -1 v) val (>> nl v)) (bits-note! a (& m (^ val -1)) (& m val)))
                (and (or (= op 34) (= op 35)) (> v 0) (< v 64)) (let (m (<< -1 v) val (<< nl v)) (bits-note! a (& m (^ val -1)) (& m val))))))
        (if (and (= nl 1) (= a b) (or (= op 45) (= op 47))) (number-made a)
          (and (= nl nh) (or (u< (- op 36) 3) (= op 45))) (learned op a b nl)
          (= op 1) (narrow a nl nh)
          (and (= op ONE-OR-NIL) (> nl 0)) (narrow r a a)
          (and (= op 30) (known b) (< (lo b) 0) (!= (lo b) LOWEST) (= (& (lo b) (- 0 (lo b))) (- 0 (lo b))))
            (narrow a nl (| nh (- (- 0 (lo b)) 1)))
          (and (= op 31) (known b) (>= (lo b) 0) (< (lo b) HIGHEST) (= (& (lo b) (+ (lo b) 1)) 0))
            (narrow a (& nl (^ (lo b) -1)) nh)
          (and (= op 30) (< nh 0)) (do (narrow a nl -1) (narrow b nl -1))
          (and (= op 30) (> nl 0) (>= (lo a) 0) (>= (lo b) 0)) (do (narrow a nl HIGHEST) (narrow b nl HIGHEST))
          (and (= op 31) (>= nl 0)) (do (narrow a 0 nh) (narrow b 0 nh))
          (and (= op 32) (is b -1)) (narrow a (^ nh -1) (^ nl -1))
          (and (= op 32) (= nl nh) (known b)) (let (x (^ nl (lo b))) (narrow a x x))
          (and (= op 32) (= nl 0) (= nh 0)) (learned 36 a b 1)
          (and (= op 24) (known b)) (let (x (- nl (lo b)) y (- nh (lo b))) (if (<= x y) (narrow a x y)))   ; also where the sum may wrap: the range moves as a whole
          (and (= op 24) (sums-fit a b)) (do (summand a b nl nh) (summand b a nl nh))
          (and (= op 25) (known b)) (if (and (sum-fits nl (lo b)) (sum-fits nh (lo b))) (narrow a (+ nl (lo b)) (+ nh (lo b))))
          (and (= op 25) (known a)) (let (x (- (lo a) nh) y (- (lo a) nl)) (if (<= x y) (narrow b x y)))
          (and (= op 25) (subs-fit a b))
            (do (narrow a (if (sum-fits nl (lo b)) (+ nl (lo b)) LOWEST) (if (sum-fits nh (hi b)) (+ nh (hi b)) HIGHEST))
                (narrow b (if (and (!= nh LOWEST) (sum-fits (lo a) (- 0 nh))) (- (lo a) nh) LOWEST)
                          (if (and (!= nl LOWEST) (sum-fits (hi a) (- 0 nl))) (- (hi a) nl) HIGHEST)))
          (and (= op 26) (= a b) (= nl 0) (= nh 0) (mul-fits a b)) (narrow a 0 0)
          (and (= op 26) (known b) (!= (lo b) 0) (mul-fits a b))
            (let (v (lo b))
              (if (> v 0) (narrow a (+ (/ nl v) (> (% nl v) 0)) (- (/ nh v) (< (% nh v) 0)))
                (and (or (!= nl LOWEST) (!= v -1)) (or (!= nh LOWEST) (!= v -1)))
                  (narrow a (+ (/ nh v) (< (% nh v) 0)) (- (/ nl v) (> (% nl v) 0)))))
          (and (= op 34) (known b))
            (let (v (lo b))
              (if (and (u< v 64) (= (< (<< nl v) 0) (< (<< nh v) 0)) (= (>> (<< nh v) v) nh)) (narrow a (<< nl v) (| (<< nh v) (- (<< 1 v) 1)))))
          (and (= op 35) (known b))
            (let (v (lo b))
              (if (and (> v 0) (< v 64) (= (>>> (<< nl v) v) nl) (= (>>> (<< nh v) v) nh)) (narrow a (<< nl v) (| (<< nh v) (- (<< 1 v) 1)))))
          (and (= op 33) (known b))
            (let (v (lo b))
              (if (and (> v 0) (< v 64) (= (>>> (<< (lo a) v) v) (lo a)) (= (>>> (<< (hi a) v) v) (hi a))) (narrow a (>>> nl v) (>>> nh v)))))))))
;; r is a number, so all that it was made from were: no word that stands for none, as nothing (0) does behind the constant that fractions are kept with.
(def (number-made r)
  (let (op (made-op r) a (made-a r))
    (if (u< (- op 40) 4) (do (number-made a) (number-made (made-b r)))
      (and (= op 1) (= (kind r) NUM) (!= (kind a) NUM) (= (made-op a) 24) (known (made-b a)) (let (x (num (lo (made-b a)))) (not (f= x x)))) (learn (made-a a) 1))))
;; If a + b cannot wrap, l <= a + b <= h implies l - max(b) <= a <= h - min(b).
;; A difference that wrapped gives no bound on that side.
(def (summand a b l h)
  (let (x (- l (hi b)) y (- h (lo b)))
    (narrow a (if (sum-fits x (hi b)) x LOWEST) (if (sum-fits y (lo b)) y HIGHEST))))
(def (learn r truth)
  (if truth (do (sure r) (if (range r 0 1) (narrow r 1 1) (= (lo r) 0) (narrow r 1 HIGHEST) (= (hi r) 0) (narrow r LOWEST -1)
              (let (work (load8 WORK 0)) (do (narrow (make-word 36 r (int-const 0)) 0 0) (store8 WORK 0 work)))))   ; no range says that
    (narrow r 0 0)))
(def (sure r)
  (do (if (= (made-op r) 1) (sure (made-a r)))
      (if (and (< (being r) NO-OBJECT) (& (being r) 1)) (being! r (- (being r) 1)))
      (if (and (!= (made-op r) FORMED) (< (lo r) 0))
        (let (d (load4 (made-entry r) 4))
          (if (and d (sum-fits (lo r) (- d 1))) (narrow r LOWEST (+ (lo r) (- d 1))))))))
;; The last false a < b suggests a as an upper bound. Only the entry and every back edge can prove it.
(room LAST-OTHER 8)          ; the constant that something last wasn't equal to
(room LAST-LIMIT 8)
(room LAST-BOUND 8)          ; that b of the last true one: only a counter of a loop goes by it
(def (learned op a b truth)
  (case op
    36 (if truth (let (l (lo a) h (hi a) x (made-a a))
         (do (narrow a (lo b) (hi b)) (narrow b l h)
             (bits-note! a (known-zeros b) (known-ones b))
             (bits-note! b (known-zeros a) (known-ones a))
             (if (and (= (made-op a) 30) (known (made-b a)) (known b))
               (let (m (lo (made-b a)) c (lo b)) (bits-note! (made-a a) (& m (^ c -1)) (& m c))))
             (if (and (= (kind a) VAL) (= (kind b) VAL))
               (if (and (= (being a) 0) (!= (being b) 0)) (being! a (being b))
                   (and (= (being b) 0) (!= (being a) 0)) (being! b (being a))))
             (if (and (or (= (made-op a) 16) (= (made-op a) 17)) (= (made-b a) 0) (known b))
               (let (k (& (lo b) 255))
                 (if (and (load8 OF-KIND 0) (> (being x) 255) (= (& (being x) 255) 0))
                   (being! x (call (load8 OF-KIND 0) (being x) k))
                   (if (and (= (kind x) VAL) (= (being x) 0) (> k 0))
                     (being! x k)))))))
         (known b) (do (store8 LAST-OTHER 0 (lo b)) (if (= (lo b) 0) (sure a))
                       (if (and (= (made-op a) 30) (known (made-b a)))
                         (let (m (lo (made-b a)) c (lo b))
                           (if (and (!= m 0) (= (& m (- m 1)) 0))
                             (if (= c 0) (bits-note! (made-a a) 0 m) (= c m) (bits-note! (made-a a) m 0)))))
                       (if (= (lo a) (lo b)) (narrow a (+ (lo b) 1) HIGHEST) (= (hi a) (lo b)) (narrow a LOWEST (- (lo b) 1)))))
    37 (if truth (let (l (lo a))
                  (note! LAST-BOUND (+ b 1)) (narrow a LOWEST (- (hi b) 1)) (narrow b (+ l 1) HIGHEST)
                  (if (and (= (made-op a) 24) (known (made-b a)) (> (lo (made-b a)) 0) (sums-fit (made-a a) (made-b a)) (= (load8 (equal-place 37 (made-a a) b) 0) 0))
                    (note! (equal-place 37 (made-a a) b) (yes))))
         (let (h (hi a)) (note! LAST-LIMIT (+ a 1)) (narrow a (lo b) HIGHEST) (narrow b LOWEST h)))
    38 (if (>= (lo b) 0)
         (if truth (let (h (hi b)) (narrow a 0 (- h 1)) (narrow b (+ (lo a) 1) HIGHEST))
           (< (hi a) (lo b)) (narrow a LOWEST -1)
           (>= (lo a) 0) (let (h (hi a)) (narrow a (lo b) HIGHEST) (narrow b LOWEST h)))
         (and (not truth) (>= (lo a) 0)) (narrow b 0 (hi a))
         (and (not truth) (!= (asked-object a b) NONE)) (being! (asked-object a b) NIL)
         (and (not truth) (< (hi b) 0)) (let (h (hi a)) (narrow a (lo b) -1) (sure a) (if (< h 0) (narrow b LOWEST h)))
         ;; Above a word with the highest bit are only such words.
         (and truth (< (hi a) 0)) (let (l (lo a)) (if (and (< (hi b) 0) (> (hi b) LOWEST)) (narrow a LOWEST (- (hi b) 1))) (narrow b (+ l 1) -1)))
    45 (if (and truth (known b) (!= (& (lo b) HIGHEST) 0)
                (or (< (& (>> (lo b) 52) 2047) 2047) (= (& (lo b) 0xfffffffffffff) 0)))
         (narrow a (lo b) (lo b)))
    0))

;; MEMORY: what is known to stand where. An entry: alive 8 (1, or NESTED), base register (NONE: the address is known) 8, bytes added 8, operation 8, value 8.
;; Operation 1 or 2: that value of the base register itself, as a plain number or a float (`moved`). Only the last 128 are asked. FLOOR: all entries before it are dead.
(room TRAIL-AT 8)
(given SAID-AT 8)
(room SPACE-AT 8)
(given GIVEN 512)
(given GIVEN-LAYOUT 64)
(given GIVEN-RANGE 128)
(given GIVEN-RANGES 8)
(room ENTRY-COUNT 8)
(room FLOOR 8)
(room MEM-HASH (* 512 8))
(def (mem-slot base off op) (+ MEM-HASH (<< (& (^ (* base 0x9e3779b1) (* off 0x85ebca6b) op) 511) 3)))
(def (entry i) (+ ENTRIES (<< i 6)))
(def (size op) (<< 1 (if (= op 39) 3 (& op 3))))
(def (first-entry) (max (load8 FLOOR 0) (- (load8 ENTRY-COUNT 0) 128)))
;; An object is known by its value: its plain address is good only until the collector moves it.
(def (base-of r) (if (known r) NONE (and (= (made-op r) 24) (known (made-b r))) (holder (made-a r)) (holder r)))
(def (holder r) (if (and (= (made-op r) 1) (or (= (kind (made-a r)) (kind r)) (= (kind (made-a r)) VAL))) (holder (made-a r)) r))
(rare (added-of r) (if (known r) (lo r) (and (= (made-op r) 24) (known (made-b r))) (lo (made-b r)) 0))
;; An object that a word in memory holds is asked for there again once another may stand there. HELD-IN: of a register: the last entry that says that
;; an object stood there, + 1. Word 48 of an entry: that of its base, or 0. So one entry leads to the next, from a table to its list and to how long that is.
(def (holds! i v) (let (p (fact (holder v))) (note! p (| (& (load8 p 0) (<< -1 32)) (+ i 1)))))
(def (held-in x) (let (n (load4 (fact x) 0)) (if (and (> n 0) (<= n (load8 ENTRY-COUNT 0)) (load8 (entry (- n 1)) 32) (= (holder (- (load8 (entry (- n 1)) 32) 1)) x)) n 0)))
;; What stands now where entry j - 1 leads, + 1, or 0.
(def (led-to j)
  (let (e (entry (- j 1)) up (load8 e 48))
    (if (not up) (if (load8 e 0) (load8 e 32) 0)
      (let (x (led-to up)) (if x (recall (base-of (- x 1)) (+ (added-of (- x 1)) (load8 e 16)) (load8 e 24)) 0)))))
(def LED (<< 1 62))        ; an item that is named by an entry that leads on
(def (leads-noted known m)
  (rec go (i (first-entry) m m)
    (if (>= i known) m
      (let (e (entry i) op (load8 e 24))
        (go (+ i 1) (if (and (load8 e 48) (or (= op 18) (and (= op 39) (load8 e 56))) (led-to (+ i 1))) (do (store8 (on-ways VALUE-OF) 0 (| LED (+ i 1))) (+ m 1)) m))))))
(def NESTED 2)             ; such an entry's base lies in another object
(def (alive! e) (note! e (if (nested? (load8 e 8)) NESTED 1)))
(def (remember base off op v)
  (let (n (load8 ENTRY-COUNT 0) e (entry n) slot (mem-slot base off op))
    (note! (+ e 56) 0)
    (let (up (if (or (= base NONE) (< op 16)) 0 (held-in base))) (do (note! (+ e 48) up) (if up (note! (+ (entry (- up 1)) 56) 1))))
    (if (= op 39) (holds! n v))
    (note! ENTRY-COUNT (+ n 1))
    (note! (+ e 40) (load8 slot 0)) (note! slot (+ n 1))
    (note! (+ e 8) base) (note! (+ e 16) off) (note! (+ e 24) op) (note! (+ e 32) (+ v 1)) (alive! e)))
(def (value-cell? p n) (and (u< (- p ENTRIES) (<< n 6)) (= (& (- p ENTRIES) 63) 32) (load8 (- p 32) 0) (>= (load8 (- p 8) 0) 16)))
;; Which entry says what stands at base + off, and what that is, + 1.
(def (standing base off op)
  (let (from (first-entry))
    (rec go (idx (load8 (mem-slot base off op) 0))
      (if (<= idx from) 0
        (let (e (entry (- idx 1)))
          (if (and (load8 e 0) (= (load8 e 8) base) (= (load8 e 16) off) (= (load8 e 24) op)) e (go (load8 e 40))))))))
(def (recall base off op) (let (e (standing base off op)) (if e (load8 e 32) 0)))
;; Can n bytes at base + off and those of entry e be the same memory?
(given APART-OBJ 8)        ; whether two known objects are certainly not the same
;; A load from a list of distinct objects keeps its proof at its definition.
;; Only loads from the same base at different offsets can use it.
(def ELEMENT-LOAD (+ O-LOADV 65536))
(closed (element-load? base off)
  (let (f (load8 APART-OBJ 0))
    (and f
      (let (at (call f (being base) -2))
        (if (> at 0) (>= off at)
          (and (= (made-op base) 1) (= (made-op (made-a base)) 24) (known (made-b (made-a base))) (!= (base-of (made-a base)) NONE))
            (let (tat (call f (being (base-of (made-a base))) -2))
              (and (> tat 0) (>= (+ off (lo (made-b (made-a base)))) tat)))
          (and (= (made-op base) 39) (= (made-b base) 16) (>= off 16)
               (= (call f (being (made-a base)) -2) 0)))))))
(def (apart-loads? a b)
  (and (= (made-op a) ELEMENT-LOAD) (= (made-op b) ELEMENT-LOAD)
       (= (made-a a) (made-a b)) (!= (made-b a) (made-b b))))
;; What was there before an object was made is another. Where ways meet no object is made: of such a register `made-a` holds the first and the last that they bring, each + 1;
;; what isn't unused may be any.
(def (met? x) (and (= (made-op x) NONE) (= (made-b x) 4)))
(def (first-brought x) (if (met? x) (- (& (made-a x) 0xffffffff) 1) (= (made-op x) 1) (first-brought (made-a x)) x))
(def (last-brought x) (if (met? x) (max x (- (>> (made-a x) 32) 1)) (= (made-op x) 1) (max x (last-brought (made-a x))) x))
(def BRINGS-ANY (+ (<< 0xffff 32) 1))
(def (brings! j x)
  (let (now (made-a j) first (& now 0xffffffff))
    (if (= now BRINGS-ANY) 0
      (store8 (made-entry j) 8 (if (unused? (fact x)) (let (e (+ (first-brought x) 1)) (| (if (or (= first 0) (< e first)) e first) (<< (max (>> now 32) (+ (last-brought x) 1)) 32))) BRINGS-ANY)))))
(def (newer? a b) (and (< b a) (unused? (fact a)) (< (last-brought b) (first-brought a))))
(def (apart-roots? a b) (if (< b a) (newer? a b) (newer? b a)))
(def (apart-objects a b)
  (and (!= a b)
    (or (apart-roots? a b) (< (hi a) (lo b)) (< (hi b) (lo a))
        (< (equal-before a b) 0)
        (apart-kinds a 0 b 0)
        (let (la (recall a 8 19) lb (recall b 8 19))
          (and la lb (known (- la 1)) (known (- lb 1)) (!= (lo (- la 1)) (lo (- lb 1)))))
        (apart-loads? (holder a) (holder b))
        (let (f (load8 APART-OBJ 0) x (being a) y (being b))
          (and f (!= x y) (call f x y))))))
(def (static-room? p)
  (let (at (- p (table)))
    (or (and (>= at SMALL-ROOMS) (< at (* FIRST-OWN FN)))
        (and (not (u< at ROOMS-AT)) (u< at VALUES-AT)))))
(def (root-of x)
  (if (and (= (made-op x) 1) (!= (kind (made-a x)) NUM)) (root-of (made-a x)) (and (= (made-op x) 24) (known (made-b x))) (root-of (made-a x)) x))
(def (behind-root x)
  (if (and (= (made-op x) 1) (!= (kind (made-a x)) NUM)) (behind-root (made-a x))
    (and (= (made-op x) 24) (known (made-b x))) (+ (lo (made-b x)) (behind-root (made-a x))) 0))
;; An object may lie in another, as a list in its table: what stands in it stands in that one too, whatever kind the two are of. Who asks says that one for BASE.
(def (nested? x) (and (!= x NONE) (or (= (made-op x) 24) (= (made-op x) 1)) (= (kind x) VAL) (!= (behind-root x) 0) (= (kind (root-of x)) VAL)))
(def (meets base off n e)
  (let (b (load8 e 8) o (load8 e 16))
    (if (= (load8 e 0) NESTED) (meets-at base off n (root-of b) (+ o (behind-root b)) e) (meets-at base off n b o e))))
(closed (meets-at base off n b o e)
  (let (m (size (load8 e 24)))
    (if (or (= (load8 e 24) 3) (= (load8 e 24) 4))
        (let (kb (kind-at b 0) kbase (kind-at base off) f (load8 APART-OBJ 0) rel (if (and f kbase) (call f (being b) (- -3 kbase)) 0))
          (if (and (= base NONE) (a-room off)) 0
            (and kb (= kb kbase) (!= base NONE) (!= b base) (apart-objects b base)) 0
            (= rel 1) 0
            (and (= rel 2) (= (load8 e 24) 3) (!= base NONE) (= (kind base) VAL) (>= off 16)) (and (< off (+ o 8)) (< o (+ off n)))
            1))
      (= b base) (and (< off (+ o m)) (< o (+ off n)))
      ;; An address in an object may lead into one that lies in it.
      (and (!= b NONE) (!= base NONE) (= (root-of b) (root-of base)))
        (let (off (+ off (behind-root base)) o (+ o (behind-root b))) (and (< off (+ o m)) (< o (+ off n))))
      (and (= b NONE) (static-room? o) (!= base NONE) (= (kind base) VAL)) 0
      (and (= base NONE) (static-room? off) (!= b NONE) (= (kind b) VAL)) 0
      (and (!= b NONE) (!= base NONE) (= (kind b) VAL) (= (kind base) VAL))
        (and (< off (+ o m)) (< o (+ off n)) (not (apart-objects b base)))
      (let (wb (if (!= b NONE) (whose b) NONE) wbase (if (!= base NONE) (whose base) NONE))
        (if (and (!= wb NONE) (!= wbase NONE) (= (kind wb) VAL) (= (kind wbase) VAL) (apart-objects wb wbase)) 0
          (and (!= wb NONE) (= (made-op wb) 13) (or (= wbase NONE) (= (kind wbase) VAL) (and (!= wb wbase) (= (made-op wbase) 13)))) 0
          (and (!= wbase NONE) (= (made-op wbase) 13) (or (= wb NONE) (= (kind wb) VAL))) 0
          (apart-from base off b o) 0
          (and (!= b NONE) (!= base NONE) (apart-roots? (root-of b) (root-of base))) 0
          (or (behind-it base off b (+ o m)) (behind-it b o base (+ off n))) 0
          (apart-kinds base off b o) 0
          (let (l (if (= base NONE) off (+ (lo base) off)) h (if (= base NONE) off (+ (hi base) off))
                bl (if (= b NONE) o (+ (lo b) o)) bh (if (= b NONE) o (+ (hi b) o)))
            (or (whole base) (whole b) (not (or (< (+ h n -1) bl) (< (+ bh m -1) l))))))))))
(def (apart-kinds x p y q) (let (j (kind-at x p) k (kind-at y q)) (and j k (!= j k))))
;; Is x + p an element of what y holds, behind its first Q bytes?
(def (same-kind? x y) (or (= x y) (and (= (kind x) VAL) (= (kind y) VAL) (let (k (kind-at x 0)) (and k (= k (kind-at y 0)))))))
(def (behind-it x p y q)
  (and (!= x NONE) (!= y NONE) (= (made-op x) 24)
       (let (a (made-a x) b (made-b x) i (if (same-kind? (holder a) y) b (same-kind? (holder b) y) a NONE)) (and (!= i NONE) (>= (+ (at-least i) p) q)))))
;; The least i can be, if it is no more than 1 << 60, or LOWEST. An index was compared as i - 1, and that says more of it.
(def (at-least i)
  (if (range i 0 (<< 1 60)) (lo i)
    (and (= (made-op i) 33) (is (made-b i) 3))
      (let (k (made-a i) sum (and (= (made-op k) 24) (known (made-b k)))
            x (if sum (made-a k) k) add (if sum (lo (made-b k)) 0)
            j1 (- (load8 (equal-place 24 x (int-const (- add 1))) 0) 1))
        (if (and (!= j1 -1) (range j1 0 (<< 1 32))) (<< (+ (lo j1) 1) 3)
          (let (j2 (- (load8 (equal-place 24 x (int-const (- add 2))) 0) 1))
            (if (and (!= j2 -1) (range j2 0 (<< 1 32))) (<< (+ (lo j2) 2) 3) LOWEST))))
    LOWEST))
;; Objects of two kinds, or an object and a room.
(def (apart-from x p y q)
  (if (= x NONE)
      (and (!= y NONE) (= (kind (whose y)) VAL)
           (or (a-room p) (let (f (load8 APART-OBJ 0) s (being (whose y))) (and f s (call f s -1)))))
    (= y NONE) (apart-from y q x p) 0))
;; The kind of the object that base + off lies in, or 0.
(def (kind-at base off)
  (if (= base NONE) (if (and (not (a-room off)) (< (- off (load8 OBJECTS 0)) MOST-STONE)) (& (load1 (stone off) 0) (- FOREVER 1)) 0)
    (let (x (whose base)) (if (and (= (kind x) VAL) (> (being x) 0)) (& (being x) 255) 0))))
(def (whose r)
  (if (= (kind r) VAL) r (= (made-op r) 1) (whose (made-a r))
    (= (made-op r) 24) (let (x (whose (made-a r))) (if (= (kind x) VAL) x (whose (made-b r)))) r))
(def (a-room p) (or (< p (load8 OBJECTS 0)) (>= p (load8 OBJECTS 8))))
(def (whole r) (and (!= r NONE) (or (< (lo r) (- 0 (<< 1 61))) (> (hi r) (<< 1 61)))))
;; WHAT A CALL CHANGES, in one word. Each promise is a bit: IN-PLACE, no object moves and no room changes but the place that is named; SAME-LAYOUTS, no object
;; that was there is laid out anew; UNREAD, it reads no memory. WHERE is all that it changes beside that: what its parameter (bits 6..8) leads to, a room, or
;; objects of one kind; from bit 16 on stand how far behind the parameter, the room's address or the kind, and in 9 and 10 log2 of how many bytes. 0: nobody knows.
(def IN-PLACE 1) (def WHERE 14) (def SAME-LAYOUTS 16) (def UNREAD 32) (def IS-EFFECT LOWEST)
(def ANYWHERE 0) (def BEHIND 2) (def IN-ROOM 4) (def IN-KIND 6) (def NO-PLACE 8)
(def PROMISES (| IN-PLACE SAME-LAYOUTS UNREAD IS-EFFECT))
(def MOVING (| IS-EFFECT NO-PLACE SAME-LAYOUTS))     ; as the collector (`moves`): it changes where objects are, and its rooms, but not what stands in an object
(def NO-EFFECT (| MOVING IN-PLACE UNREAD))
(def (effect-at g) (+ EFFECTS (<< g 3)))
(def (effect-of g)
  (let (w (load8 (effect-at g) 0) f (fn g)) (if w w (from-qx? f) (effect-in f) (fn-rows f) 0 (min (fn-constants f) 0))))
(def (effect! g w) (store8 (effect-at g) 0 (better (load8 (effect-at g) 0) w)))
(def (changes-nothing? g) (= (& (effect-of g) (| WHERE IN-PLACE)) (| NO-PLACE IN-PLACE)))
(def (effect-place w) (>>> (<< w 1) 17))
(def (where? w where) (= (& w WHERE) where))
;; What both change together. A room among other places is one of all.
(def (effects a b)
  (let (both (& a b PROMISES) x (& a (^ PROMISES -1)) y (& b (^ PROMISES -1)))
    (if (or (= x y) (= y NO-PLACE)) (| both x) (= x NO-PLACE) (| both y)
      (where? a IN-ROOM) (effects (| NO-PLACE (& a PROMISES (^ IN-PLACE -1))) b)
      (where? b IN-ROOM) (effects b a) both)))
;; Two words that are both true of one function.
(def (better a b) (if (< (& a 15) (& b 15)) (better b a) (| a (& b (| SAME-LAYOUTS UNREAD IS-EFFECT)))))
;; The system writes no word of an object that says what its slots are, and behind a throw nobody goes on.
(closed (effect-in f)
  (rec go (i 0 e NO-EFFECT)
    (if (& (fn-notes f) MOVER) MOVING (& (fn-notes f) OWN-ONLY) (^ NO-EFFECT UNREAD) (from-qx? f) (load8 (ahead-words f) 8) (= (| e IS-EFFECT) IS-EFFECT) 0
      ;; What it does by calling itself is what it does anyway; only what lies behind its own parameter is another place there.
      (= i (fn-count f)) (if (and (where? e BEHIND) (some-row f 0 calls-itself)) (& e PROMISES) e)
      (let (r (row-at (fn-rows f) i) op (row-op r) g (callee r))
        (go (+ i 1)
          (effects e
            (if (and g (= (fn g) f)) NO-EFFECT
              (and g (& (fn-notes (fn g)) TOLD-OF)) (& (effect-of g) (^ UNREAD -1))      ; a language answers, and not always the same
              g (let (w (effect-of g) p (& (>> w 6) 7))
                    (if (where? w BEHIND) (| (& w PROMISES) (if (< p (arity r)) (trace-target f (row-arg r p) (effect-place w) (& (>> w 9) 3)) 0)) w))
              (stores op)
                (if (or (just-made f (- i 1) (row-a r)) (some-room? f (row-a r) 0)) MOVING
                  (let (w (trace-target f (row-a r) (row-b r) (- op 20)))
                    (| w IS-EFFECT IN-PLACE UNREAD (if (or (!= op O-STORE8) (where? w IN-ROOM) (= (kind-in f (row-d r)) VAL) (and (= (kind-in f (row-a r)) VAL) (!= (row-b r) 8))) SAME-LAYOUTS 0))))
              (case op (10 14) 0 12 (| IS-EFFECT SAME-LAYOUTS) 15 MOVING (52 56 59 O-HAPPENS) (| IS-EFFECT SAME-LAYOUTS) (if (loads op) (^ NO-EFFECT UNREAD) NO-EFFECT)))))))))
;; Whatever way was taken, register R holds the address of a room.
(rare (some-room? f r i)
  (if (= i (fn-count f)) (not (u< r (fn-params f)))
    (let (w (row-at (fn-rows f) i) op (row-op w))
      (and (or (not (writes op)) (!= (row-d w) r) (and (= op O-CONST) (a-room (pool-word f w))) (and (= op O-MOVE) (let (j (unique-writer f (row-a w)) c (row-at (fn-rows f) (max j 0))) (and (>= j 0) (= (row-op c) O-CONST) (a-room (pool-word f c)))))) (some-room? f r (+ i 1))))))
(def (calls-itself f i) (let (g (callee (row-at (fn-rows f) i))) (and g (= (fn g) f))))
(rare (unique-writer f r)
  (rec go (i 0 found -1)
    (if (= i (fn-count f)) found
      (let (w (row-at (fn-rows f) i) op (row-op w))
        (if (and (writes op) (= (row-d w) r))
          (if (>= found 0) -2 (go (+ i 1) i))
          (go (+ i 1) found))))))
(def (row-arg (r place) n)
  (if (>= (row-op r) FIRST-OWN) (case n 0 (row-a r) 1 (row-b r) (row-d r))
    (let (p (+ r ROW (* ROW (/ n 3)))) (case (% n 3) 0 (row-d p) 1 (row-a p) (row-b p)))))
;; The place off behind register reg, or 0.
(rare (trace-target f reg off sh)
  (rec trace (reg reg off off depth 0)
    (if (>= depth 4) 0
      (let (j (unique-writer f reg) w (row-at (fn-rows f) (max j 0)) op (row-op w))
        (if (= j -1) (if (< reg (min (fn-params f) 8)) (| BEHIND (<< reg 6) (<< sh 9) (& (<< off 16) HIGHEST)) 0)
          (< j 0) 0
          (= op O-CONST) (let (at (+ (pool-word f w) off)) (if (a-room at) (| IN-ROOM (<< sh 9) (<< at 16)) 0))
          (or (= op 1) (= op 54)) (trace (row-a w) off (+ depth 1))
          (= op 24) (let (a (constant-row f (row-a w)) b (constant-row f (row-b w)))
                      (if b (trace (row-a w) (+ off (pool-word f b)) (+ depth 1)) a (trace (row-b w) (+ off (pool-word f a)) (+ depth 1)) 0))
          0)))))
(rare (constant-row f r) (let (j (unique-writer f r)) (if (and (>= j 0) (= (row-op (row-at (fn-rows f) j)) O-CONST)) (row-at (fn-rows f) j) 0)))
;; THE ONE THAT ENDS FACTS: what entry I says is over if effect W, whose place is OFF behind BASE, may change it. AGAIN: the way behind a rare call gets again what
;; stands in objects, so that the usual way, where it comes back, still has it.
(def (ended? e w base off)
  (let (b (load8 e 8) at (load8 e 16) op (load8 e 24) v (load8 e 32))
    (or (and (not (& w IN-PLACE))
             ;; A number that was loaded may be an address, but not the first word of an object: that says what it is, and is odd.
             (or (< op 16) (if (= b NONE) (a-room at) (!= (kind b) VAL)) (and (= op 19) (or (= b NONE) at) (not (and v (non-address? (- v 1)))))))
        (case (& w WHERE)
          NO-PLACE 0
          (BEHIND IN-ROOM) (and (> op 2) (or (not (made-to-stay? b at)) (made-to-stay? base off)) (meets base off (<< 1 (& (>> w 9) 3)) e))
          IN-KIND (let (k (kind-at b at)) (or (< op 16) (= k 0) (= k (effect-place w))))
          (not (or (made-to-stay? b at) (and (& w SAME-LAYOUTS) (= op 19) (= at 8) (!= b NONE) (= (kind b) VAL) v (known (- v 1)))))))))
;; MADE-FULL: the kinds of objects of which a language writes words only as it makes them, a bit each, and from which byte on. Who writes
;; one has just made it and knows its kind.
(given MADE-FULL 16)
(def (made-to-stay? b at) (and (>= at (load8 MADE-FULL 8)) (!= b NONE) (& (>> (load8 MADE-FULL 0) (& (kind-at b at) 63)) 1)))
;; For --blocks ENDED-BY keeps of an entry who ended it, the function that the last row calls or its operation, and with it the value that is over.
(room ENDED-BY (<< 1 21))
(def (ender r) (if (= (row-op r) O-ARGS) (ender (- r ROW)) (callee r) (callee r) (row-op r)))
(rare (enders-told w base off)
  (rec go (i (first-entry))
    (if (< i (load8 ENTRY-COUNT 0)) (let (e (entry i)) (do (if (and (load8 e 0) (ended? e w base off)) (store8 (nth ENDED-BY i) 0 (| (ender (row (- (rows) 1))) (<< (load8 e 32) 32)))) (go (+ i 1)))))))
(only (note! FLOOR) end-facts still-dead)   ; still-dead: where ways meet, what was over on each of them
(closed (end-facts w base off again)
  (if (= (& w (| WHERE IN-PLACE)) (| NO-PLACE IN-PLACE)) 0
    (nested? base) (end-facts w (root-of base) (+ off (behind-root base)) again)
    (let (end (load8 ENTRY-COUNT 0) from (if (or again (& w (| WHERE SAME-LAYOUTS))) (first-entry) end) work (load8 WORK 0)
          ;; most words beside it are of the same object: one that begins 8 bytes in front of the place or earlier, or behind it, stays
          near (if (and (& w IN-PLACE) (or (where? w BEHIND) (where? w IN-ROOM))) (+ (<< 1 (& (>> w 9) 3)) 7) 0))
      (if (load8 WITH-BLOCKS 0) (enders-told w base off))
      (note! FLOOR from)
      (rec go (i from)
        (if (< i end)
          (let (e (entry i))
            (do (if (and (load8 e 0) (not (and near (= (load8 e 8) base) (>= (load8 e 24) 16) (not (u< (+ (- (load8 e 16) off) 7) near)))) (ended? e w base off)) (if (and again (restorable e)) (reloaded e i) (note! e 0)))
                (go (+ i 1))))))
      (store8 WORK 0 work))))
(def (ended-by-call w t i again)
  (let (x (if (where? w BEHIND) (simple (argument t i (& (>> w 6) 7))) NONE) room (= x NONE))
    (end-facts w (if room NONE (base-of x)) (+ (if room 0 (added-of x)) (effect-place w)) again)))
;; Does a word of the objects that a finished program starts from stay as it is?
(def (spares? w at) (and (not (a-room at)) (case (& w WHERE) (NO-PLACE IN-ROOM) 1 IN-KIND (let (k (kind-at NONE at)) (and k (!= k (effect-place w)))) 0)))
(def (works-out? g) (= (& (effect-of g) NO-EFFECT) NO-EFFECT))
(def (reloaded e i)
  (let (op (load8 e 24) r (fresh-register (result op) 1))
    (if (u< (- op 16) 3) (ranged! r 0 (narrower op)))
    (put-memory op r (load8 e 8) (load8 e 16)) (example-read r op (load8 e 8) (load8 e 16))
    (note! (+ e 32) (+ r 1)) (if (= op 39) (holds! i r)) (if (load8 e 48) (led-again e op))))
(def (led-again e op)
  (let (x (led-to (load8 e 48)))
    (if x
      (let (base (base-of (- x 1)) at (+ (added-of (- x 1)) (load8 e 16)))
        (if (and (!= base NONE) (not (recall base at op)))
          (let (r (fresh-register (result op) 1)) (do (if (= op 18) (ranged! r 0 (narrower op))) (put-memory op r base at) (example-read r op base at) (remember base at op r))))))))
(def (non-address? v)
  (or (known v) (= (kind v) NUM) (< (hi v) 4096) (>= (lo v) (<< 1 48))))
(def (restorable e) (let (op (load8 e 24) b (load8 e 8)) (and (load8 e 0) (or (u< (- op 16) 3) (= op 39)) (or (= b NONE) (= (kind b) VAL)))))
;; The program's own memory up to its rooms never changes, except for the globals in the table gap and a few words of its table: where a function's code is (24) and how hot it is (44),
;; and in record 0 what is free (8) and the innermost catch (16). OBJECTS: where those begin that a finished program starts from, and their end.
;; IN-STONE: for each word of theirs the kind of the object that it lies in, + FOREVER if it never changes.
(given OBJECTS 16)
(def MOST-STONE (<< 1 18))
(def FOREVER 128)
(def (stone p) (+ IN-STONE (>> (- p (load8 OBJECTS 0)) 3)))
(given MAPPED-ROWS 16)  ; where outside the arena lies what qx wrote of the interpreter, which never changes, and how many bytes
(given FIXED-WORDS 16)        ; where words begin that a language says stay as they are, and how many bytes
(def (frozen p)
  (let (at (- p (table)))
    (if (and (>= at SMALL-ROOMS) (< at (* FIRST-OWN FN))) 0
      (not (u< at ROOMS-AT)) (or (u< (- p (load8 MAPPED-ROWS 0)) (load8 MAPPED-ROWS 8)) (u< (- p STAYS-AT) STAYS-BYTES))
      (and (or (< p (load8 OBJECTS 0)) (>= p (load8 OBJECTS 8)) (and (< (- p (load8 OBJECTS 0)) MOST-STONE) (& (load1 (stone p) 0) FOREVER))) (or (>= at (* 65536 FN)) (if (< at FN) (or (< at 8) (>= at 24)) (let (w (& at 63)) (and (!= w 24) (!= w 44)))))))))
(def (loaded at op) (let (p (pointer at)) (case op 16 (load1 p 0) 17 (load2 p 0) 18 (load4 p 0) (load8 p 0))))
(def (narrower op) (case op 16 255 17 65535 18 0xffffffff HIGHEST))
;; A fixed, private frame can live in registers: a slot is a cell that says what is in it now, + 1, as the registers of an act are.
;; A frame: its slots 8, how many 8, the frame before it 8.
(room HELD 8)
(def (slots base) (and (!= base NONE) (= (made-op base) 52)))
(def (local-frame r n)
  (let (p (space (* 8 n)) f (space 24) zero (const 0 VAL))
    (rec go (i 0) (if (< i n) (do (store8 (+ p (* 8 i)) 0 (+ zero 1)) (go (+ i 1)))))
    (if (not (load8 HELD 0)) (store8 OUTMOST-SLOTS 0 (int p)))
    (store8 f 0 p) (store8 f 8 n) (store8 f 16 (load8 HELD 0)) (note! HELD (int f))
    (made! r 52 (int p) n)))
(def (slot base at)
  (if (or (& at 7) (not (u< at (* 8 (made-b base))))) (wrong "invalid frame offset\n") (+ (pointer (made-a base)) at)))
(def (slot? p) (slot-of? p (load8 HELD 0)))
(def (slot-of? p held) (rec go (f held) (and f (or (u< (- p (load8 f 0)) (* 8 (load8 f 8))) (go (load8 f 16))))))
(def (now-in cell) (simple (- (load8 cell 0) 1)))

;; FORMS. (form (MAKE n) ..) states a way to write a plain number as a value; the two definitions behind it are its test and what takes it apart
;; again. In a bound program such a value stays the number it is made of: a register that no row writes, until something needs the value itself.
(def FORMED 66)
(room FORMS 8)
(room BOUND 8)           ; 1 while a whole program is bound, 0 while a function of the system is mixed
;; A form remembers the register that holds its value, plus one, above the operation.
;; Like any fact this belongs to the path that proved it. Undo restores the previous word.
(def (written-reg x) (load4 (made-entry x) 4))
(def (written-reg! x w) (note! (made-entry x) (| FORMED (<< w 32))))
(def (formed x) (= (made-op x) FORMED))
;; Direct calls still need the program's argument forms when folding is off.
(def (form-table) (let (offset (load8 (fn 0) 32)) (if offset (+ (table) offset) 0)))
;; Rows that a bound program may open later name the forms. 1: this walk opens them, and nothing else, for machine code.
(room OPENING 8)
(given HELD-FORM 8)        ; HOLDS-FORM if one that asks for the form was opened in this walk
;; The form that s says for certain, or 0.
(def (certain s) (if (or (& s 1) (>= s SOME-FORM)) 0 (+ (/ (- SOME-FORM s) 2) (- FIRST-OWN 1))))
;; PLAINER: what does the same as function n, but gets the numbers that it always gets as they are, or 0. Its facts say which. A call that knows whom it
;; calls goes there. It has no rows: n stands in the place of its constants. BARE: the function that mix gets is one of those.
(room PLAINER 24)  ; entries, first function, count before adding plain entries
(def (plain-entries first end)
  (let (n (- end first)) (store8 PLAINER 0 (own (* 2 n))) (store8 PLAINER 8 first) (store8 PLAINER 16 n)))
(def (plain-slot n) (+ (load8 PLAINER 0) (<< (- n (load8 PLAINER 8)) 1)))
(def (plainer n) (if (u< (- n (load8 PLAINER 8)) (load8 PLAINER 16)) (load2 (plain-slot n) 0) 0))
(def (form-for k) (rec go (p (form-table)) (if (= (plain-kind (load8 p 0)) k) (load8 p 0) (go (+ p 8)))))
(def (passed-as x k want)
  (if (or (= want k) (= want VAL)) (written-as x k)
    (let (g (form-for want) n (plain x g)) (if n (- n 1) (let (x (written-as x VAL) y (fresh-register want 2)) (do (put (+ g 2) y x 0) y))))))
(def (plain-kind g) (do (ensure-fn-num g) (fact-kind (fn-facts (fn g)))))
;; What function g gives for x, + 1, if no test is open on its way and it calls nothing. ONLY-WORKS: a walk that only asks that; it ends where there is more to do.
(room ONLY-WORKS 8)
(def (applied g x)
  (ensure-fn-num g)
  (let (f (fn g) n (fn-places f) cells (space (* 8 n)) t (space 64) done (load8 ROWS-DONE 0) limit (load8 LIMIT 0) to (load8 WALKS-TO 0) end (load8 WALKS-END 0))
    (clear-bytes cells (* 8 n)) (clear-bytes t 64)
    (store8 cells 0 (+ x 1)) (store8 t 0 f) (store8 t 8 cells)
    (store8 ONLY-WORKS 0 1) (store8 LIMIT 0 HIGHEST)
    (walk t 0 (fn-count f) 0)
    (store8 ONLY-WORKS 0 0) (store8 LIMIT 0 limit) (store8 ROWS-DONE 0 done) (store8 WALKS-TO 0 to) (store8 WALKS-END 0 end)
    (load8 t 16)))
(def (as-form g n)
  (let (w (if (known n) (applied g n) 0) p (equal-place FORMED n g))
    (if (and w (known (- w 1))) (- w 1)
      (load8 p 0) (- (load8 p 0) 1)
      (let (x (made! (register VAL) FORMED n g)) (note! p (+ x 1)) x))))
;; True if x is a non-constant VAL proven to have form g by its range/facts. Who learns it also wishes it (`wish`): the loop then keeps the bare number.
(def (proven-form? x g)
  (and (= (kind x) VAL)
    (let (arrived (load8 ARRIVED-AT 0) mark (trail) before (rows) work (load8 WORK 0) registers (load8 REGISTERS 0) pool (load8 POOL-COUNT 0) at (load8 SPACE-AT 0)
          is (applied (+ g 1) x)
          ok (and is (known (- is 1)) (lo (- is 1))))
      (rewind arrived mark before work registers pool)
      (store8 SPACE-AT 0 at)
      ok)))
;; The same, worked out. Who puts it into form g again gets x.
(def (worked-number x g)
  (let (n (applied (+ g 2) x))
    (do (if n (let (v (as-form g (- n 1))) (if (and (formed v) (not (written-reg v))) (written-reg! v (+ x 1))))) n)))
;; The number in x, + 1, if x has form g for certain.
(def (plain x g)
  (if (formed x) (if (= (made-b x) g) (+ (made-a x) 1) 0)
    (= (being x) (of-form g))
      (let (n (worked-number x g)) (if n n (+ (taken-apart x (+ g 2)) 1)))
    (not (known x)) (if (proven-form? x g) (worked-number x g) 0)
    (let (is (applied (+ g 1) x)) (if (and is (known (- is 1)) (lo (- is 1))) (applied (+ g 2) x) 0))))
;; What it was made of, by the third function G of its form.
(def (taken-apart x g)
  (let (p (equal-place g x 0))
    (if (load8 p 0) (- (load8 p 0) 1)
      (let (y (made! (register (plain-kind (- g 2))) g x 0) work (load8 WORK 0)) (put g y x 0) (store8 WORK 0 work) (note! p (+ y 1)) y))))
(def (form-of x) (form-in (load8 FORMS 0) x))
(def (form-in p x) (rec go (p p) (let (g (if p (load8 p 0) 0)) (if (= g 0) -1 (plain x g) g (go (+ p 8))))))
;; All that is known of memory is over, but for the words that go round in the loop from read I on.
(def (ends-but-round i)
  (let (l (real-loop))
    (if (or (not l) (= i (load8 l 264))) (end-facts 0 0 0 0)
      (let (c (load8 (round-read l i) 0) idx (>> c 32) op (& (>> c 1) 127) x (if (>= idx 0x10000) (simple (- idx 0x10000)) NONE)
            base (if (= x NONE) x (base-of x)) at (if (= x NONE) 0 (+ (added-of x) (& (>> c 8) 0xffffff))) v (if (or (= x NONE) (= op 19)) 0 (recall base at op)))
        (do (ends-but-round (+ i 1)) (if v (remember base at op (- v 1))))))))
;; x as a register that a row has written, of kind k.
(def (written-as x k)
  (if (not (formed x)) x
    (do
      (if (not (written-reg x))
        (let (g (made-b x) n (made-a x) y (applied g n))
          (if y (written-reg! x y)
            (do (if (and (load8 LOOPS 0) (not (changes-nothing? g))) (ends-but-round 0) (end-facts (effect-of g) 0 0 0))   ; a loop would keep registers for all that such a rare way leaves
                (let (y (fresh-register VAL 2) work (load8 WORK 0)) (put g y n 0) (store8 WORK 0 work) (being! (ranged! y (fn-lo (fn g)) (fn-hi (fn g))) (of-form g)) (written-reg! x (+ y 1)))))))
      (moved (- (written-reg x) 1) k))))
;; A value of a loop is asked at its head. Else code that may leave takes x for what its example is: it asks for that form once, and another leaves.
;; The first form stands for them all: a row that was wrong once takes nothing for granted any more.
(def (form-taken t x asked)
  (let (e (if (load8 EXAMPLES 0) (example x) NO-EXAMPLE) g (if (= e NO-EXAMPLE) -1 (form-of (const e VAL))))
    (and (not (wish x (if (> g 0) g asked))) (> g 0) (not (let (is (applied (+ g 1) x)) (and is (known (- is 1))))) (let (why (load8 (load8 FORMS 0) 0)) (and (leaves t why 1) (do (formed-or-leaves t why x g) 1))))))
(def (formed-or-leaves t why x g) (let (is (fresh-register INT 3)) (do (put (+ g 1) is x 0) (one-way t is 0 why) (being! x (of-form g)))))
;; X is an object of kind K from here on, for its whole life: whoever brings anything else leaves. It is asked as `object-word?` asks, so nobody asks again. Above K's byte the word behind its first one, which only that kind has.
(def (kind-or-leaves t why x k)
  (do (one-way t (let (k (int-const (+ (kept-constant) 1))) (make 38 k (make 24 (moved x INT) k))) 0 why)
      (one-way t (let (w (>> k 8)) (if w (make 36 (make-load 19 x 8) (int-const w)) (make 36 (make-load 16 x 0) (int-const k)))) 0 why) (being! x (& k 255))))
;; A call of one of the three: gives the result + 1, or 0.
(def (form-call t g x)
  (case (if (load8 FORMS 0) (form-part g) 3)
    0 (+ (as-form g x) 1)
    1 (if (formed x) (+ (int-const (= (made-b x) (- g 1))) 1)
        (< (being x) SOME-FORM) (+ (if (!= (| (being x) 1) (+ (of-form (- g 1)) 1)) (int-const 0) (& (being x) 1) (do (wish x (- g 1)) (make 36 (make 36 x (const 0 VAL)) (int-const 0))) (int-const 1)) 1)
        (or (known x) (object? x)) 0
        (proven-form? x (- g 1)) (do (wish x (- g 1)) (+ (int-const 1) 1))
        (form-taken t x (- g 1)) (+ (int-const (= (being x) (of-form (- g 1)))) 1)
        0)
    2 (if (or (formed x) (= (being x) (of-form (- g 2)))) (plain x (- g 2)) 0)
    0))

;; A loop first believes that its rounds leave a slot alone; if not, that they keep its form and that a number stays above 0, or that they keep
;; its tag; else nothing. For each slot: does it change 8, its value at the loop's head 8, lo 8, hi 8, the form a test asked for 8, its form 8,
;; the register that goes round 4, its initial source 4, + 1 what object it is 8.
;; What it learns that way is true of the loop at PC in the bound program, however often mix comes by. A record: the one before it 8, PC 8, bytes 8, then the slots.
(room BELIEFS 8)
(def MOST-BELIEVED (<< 1 27))
(def BELIEF-SPACE TURNS-5)
(room BELIEF-AT 8)
(def (belief-space n) (let (a (load8 BELIEF-AT 0)) (if (> (+ a n) (- MOST-BELIEVED 8)) (wrong "a function has too many loops within each other\n")) (store8 BELIEF-AT 0 (+ a (& (+ n 7) -8))) (+ BELIEF-SPACE a)))
(def BELIEF 64)
;; Behind the slots: which words of memory no longer stood there after a round, a bit each, by what they are a word of, as registers are counted anew on each
;; visit. Two of them may share a bit: then the loop reads one more.
(def ENDED-BYTES 512)
(def (origin-path r deep)
  (let (op (made-op r) a (made-a r))
    (if (known r) (lo r) (= op 1) (origin-path a deep) (and (loads (& op 65535)) (> deep 0)) (^ (* (+ (origin-path a (- deep 1)) (made-b r)) GOLDEN-MULTIPLIER) op) (being r))))
(def (ended-key e) (>> (* (+ (* (+ (if (= (load8 e 8) NONE) 0 (origin-path (load8 e 8) 4)) (load8 e 16)) 0x9e3779b1) (load8 e 24)) GOLDEN-MULTIPLIER) 52))
(def (ended-bits l key) (let (q (load8 l 208)) (+ q (load8 q -8) (& (>> key 3) -8))))
(def (no-more? l e) (let (key (ended-key e)) (& (>> (load8 (ended-bits l key) 0) (& key 63)) 1)))
(def (no-more! l e) (let (key (ended-key e) p (ended-bits l key)) (store8 p 0 (| (load8 p 0) (<< 1 (& key 63))))))
(def (believed pc)
  (let (bytes (rec go (f (load8 HELD 0) n 0) (if f (go (load8 f 16) (+ n (* BELIEF (load8 f 8)))) n))
        known (if pc (rec go (b (load8 BELIEFS 0)) (if (and b (or (!= (load8 b 8) pc) (!= (load8 b 16) bytes))) (go (load8 b 0)) b)) 0))
    (if known (+ known 24)
      (let (b (belief-space (+ 24 bytes ENDED-BYTES)))
        (if pc (do (store8 b 0 (load8 BELIEFS 0)) (store8 b 8 pc) (store8 BELIEFS 0 b)))
        (clear-bytes (+ b 24) (+ bytes ENDED-BYTES))
        (store8 b 16 bytes)
        (+ b 24)))))
;; Loops within one that knows more now start from better values: what was believed since UNTIL and has no bound is asked again.
(def (doubt until)
  (rec go (b (load8 BELIEFS 0))
    (if (!= (+ b 24) until) (do (rec each (i 0) (if (< i (load8 b 16)) (let (q (+ b i 24)) (if (or (< (load8 q 40) 0) (= (load8 q 16) LOWEST) (> (load8 q 24) (>> BELOW-TAG 1))) (if (load8 q 0) (store8 q 0 ASKED-AGAIN))) (each (+ i BELIEF))))) (go (load8 b 0))))))
;; Such a slot is still written in each round. If it begins with a form now, its rounds may keep that; if it had one, only its range is open.
(def ASKED-AGAIN 3)
;; What is certain without a walk: a slot that nobody reads at the loop's head before it is written keeps nothing there, and one that each round counts on is a number that
;; grows. Believing that they stay as they are would cost a walk of the whole loop each time. One that stays and whose fields each round reads is asked
;; for its kind once, in front, if it is now an object. The language knows the rows: (call g rows pc slot) says 1, 2, 3, or 0 if it can't tell.
;; For 3 it may say more: the word behind the first that the objects had in all those rows.
(given IN-ROUNDS 8)
(def UNREAD-SLOT 4)
(def COUNTS-UP 5)
(def NOT-BELOW 6)     ; changes, and the guess that it stays below what the loop ends at was wrong: a walk of the loops around it doesn't try that again
(def (kind-at-hand x)
  (let (e (if (or (not (load8 EXAMPLES 0)) (known x) (formed x) (being x)) 0 (example x)))
    (if (and (> e 0) (<= e LAST-OBJECT) (call (load8 EXAMPLES 0) e)) (load1 (pointer e) 0) 0)))
(def (slots-in-rounds t l)
  (let (g (load8 IN-ROUNDS 0) f (load8 l 200) pc (pointer (lo (value-of t 0))) b (bound-to t))
    (if (and g f (= (row-op pc) 5))
      (rec go (i 0 q (load8 l 208))
        (if (< i (load8 f 8))
          (let (how (if (load8 q 0) 0 (call g b pc i)))
            (do (if (or (= how 3) (> how 255)) (let (x (now-in (+ (load8 f 0) (* 8 i))) k (kind-at-hand x))
                                 (if (and k (leaves-head? l)) (store8 q 32 (+ SAME-KIND (+ k (if (and (> how 255) (= (load8 (pointer (example x)) 8) how)) (<< how 8) 0))))))
                  how (store8 q 0 (if (= how 1) UNREAD-SLOT COUNTS-UP))) (go (+ i 1) (+ q BELIEF)))))))))
(def (believed-anew q x)
  (let (g (load8 q 40) f (if (> g 0) g (form-of x)) n (if (> f 0) (plain x f) 0))
    (store8 q 0 1)
    (if n (believe q f (lo (- n 1)) HIGHEST))))
;; Calls g with each slot, what loop l believes of it, and l.
(def (guesses l g)
  (rec go (f (load8 l 200) i 0 q (load8 l 208))
    (if f (if (= i (load8 f 8)) (go (load8 f 16) 0 q) (do (call g (+ (load8 f 0) (* 8 i)) q l) (go f (+ i 1) (+ q BELIEF)))))))
(def (believe q g l h) (do (store8 q 40 g) (store8 q 16 l) (store8 q 24 h)))
(def (slot-what q x) (let (s (what-both (- (load8 q 56) 1) (seen-what x))) (do (store8 q 56 (+ s 1)) s)))
;; Only the end that x lies behind moves: down to 0 first, and up to the last number that is half a tag's words where facts are proven, which has no price.
(def (wider q g x) (believe q g (if (>= (lo x) (load8 q 16)) (load8 q 16) (>= (lo x) 0) 0 LOWEST) (if (<= (hi x) (load8 q 24)) (load8 q 24) (and (load8 PROVING 0) (<= (hi x) (>> BELOW-TAG 1))) (>> BELOW-TAG 1) HIGHEST)))
(def (within q x) (and (>= (lo x) (load8 q 16)) (<= (hi x) (load8 q 24))))
;; Code that may leave asks once whether a slot has the form its rounds wish: before the loop, and behind each round that made it anew. So such a loop
;; stays one, and whoever brings another form goes on in the interpreter from its head.
(def (leaves-head? l) (and (not (load8 l 216)) (>= (load8 l 0) 0) (leaves (load8 l 8) LOOP-HEAD-ROW 1)))
(def LOOP-HEAD-ROW -1)
(def SAME-KIND (<< 1 24))     ; a wish above it: not a form, but an object of that kind
(def (has-form? x g) (or (formed x) (known x) (= (being x) (of-form g))))
;; Afterwards x has form W. If it is known to have another, the wish is over.
(def (granted-or-left c q l)
  (let (w (load8 q 32) x (now-in c))
    (if (> w SAME-KIND) (if (load8 q 0) (store8 q 32 -1) (not (object? x)) (kind-or-leaves (load8 l 8) LOOP-HEAD-ROW x (- w SAME-KIND)))
      (or (<= w 0) (not (leaves-head? l)) (and (has-form? x w) (plain x w))) 0
      (has-form? x w) (store8 q 32 -1)
      (formed-or-leaves (load8 l 8) LOOP-HEAD-ROW x w))
    (if (and (load8 q 0) (> (load8 q 32) 0) (!= (load8 q 40) w) (leaves-head? l)) (believe q w LOWEST HIGHEST))))
(def (not-above? y b)
  (or (<= (hi y) (lo b)) (< (answered-before 37 b y) 0)
      (and (= (made-op y) 24) (is (made-b y) 1) (sums-fit (made-a y) (made-b y)) (> (answered-before 37 (made-a y) b) 0))))
(closed (slot-guessed c q l)
  (if (= (load8 q 0) UNREAD-SLOT) (do (note! c (+ (const 0 VAL) 1)) (store8 q 8 (load8 c 0))) (slot-believed c q l)))
(def (slot-believed c q l)
  (let (counts (= (load8 q 0) COUNTS-UP)) (do (if (or counts (= (load8 q 0) ASKED-AGAIN)) (believed-anew q (now-in c))) (slot-at-head c q l counts))))
(def (slot-at-head c q l counts)
  (granted-or-left c q l)
  (if (not (load8 q 0))
    (let (x (now-in c))
      (do (store8 q 16 (being x))
          ;; Preserve the tagged value when a form wish can keep it live at a side exit.
          (if (and (= (load8 q 32) 0) (not (load8 PROVING 0)) (not (formed x)) (not (known x)) (= (kind x) VAL))
            (let (g (certain (being x)))
              (if g
                (let (n (plain x g))
                  (if n
                    (let (v (as-form g (- n 1)))
                      (do (if (and (formed v) (not (written-reg v))) (written-reg! v (+ x 1)))
                          (note! c (+ v 1)))))))))))
    (let (x (now-in c) g (load8 q 40) n (if (> g 0) (plain x g) 0))
      (if (and (> g 0) (not n)) (believe q -1 LOWEST HIGHEST))
      (let (y (if n (- n 1) (written-as x VAL)) j (fresh-register (if n (plain-kind g) VAL) 4))
        (if (not (within q y)) (believe q (load8 q 40) LOWEST HIGHEST))
        (let (b (let (b (- (load8 LAST-BOUND 0) 1)) (if (and counts (>= b 0) (not-above? y b)) b (load8 l 256))))
          (if (and (not (load8 l 248)) (!= (load8 q 0) NOT-BELOW) (>= b 0) (< (lo b) (load8 q 24)) (if counts (not-above? y b) (and (<= (hi y) (lo b)) (<= (load8 q 24) (hi b)))))
            (do (store8 q 24 (min (load8 q 24) (hi b))) (store8 l 256 b) (store8 l 248 (+ j 1)))))
        (put 1 j y 0) (example-from j y)
        (ranged! j (load8 q 16) (load8 q 24)) (let (s (slot-what q x)) (if (not n) (being! j s)))
        (store4 q 48 j) (store4 q 52 y)
        (note! c (+ (if n (as-form g j) j) 1)))))
  (store8 q 8 (load8 c 0)))
(closed (slot-kept c q l) (if (!= (load8 q 0) UNREAD-SLOT) (slot-stays c q l)))
(def (slot-stays c q l)
  (if (load8 q 0) (granted-or-left c q l))
  (let (x (now-in c) e (- (load8 q 8) 1) broken (load8 l 48))
    (store8 l 48 (| broken 1))
    (if (not (load8 q 0))
          (if (or (= x e) (= (+ x 1) (load8 q 8)))
              ;; What each round asks of a value that stays, the loop asks once in front.
              (if (and (= (load8 q 32) 0) (= (load8 q 16) 0) (u< (- (being x) 1) 255) (leaves-head? l)) (store8 q 32 (+ SAME-KIND (being x)))
                (store8 l 48 broken))
            (let (g (let (g (form-of x)) (if (> g 0) g (form-of e))) n (if (> g 0) (plain x g) 0) m (if (> g 0) (plain e g) 0))
              (store8 q 0 1) (slot-what q e) (slot-what q x)
              (if (and n m) (do (believe q g (lo (- m 1)) (hi (- m 1))) (wider q g (- n 1)))
                (and (= (tag (lo x)) (tag (hi x))) (= (tag (lo x)) (tag (lo e))) (= (tag (lo x)) (tag (hi e))))
                  (believe q -1 (if (and (= (tag (lo x)) 0) (> (lo x) 0) (> (lo e) 0)) 1 (tag (lo x))) (up-to (max (hi x) (hi e))))
                (believe q -1 LOWEST HIGHEST))))
      (let (g (load8 q 40) n (if (> g 0) (plain x g) 0))
        (if (and (> g 0) (not n)) (believe q -1 LOWEST HIGHEST)
          (let (y (if n (- n 1) (written-as x VAL)) what (load8 q 56))
            (if (or (= (+ (slot-what q x) 1) what) n) (if (within q y) (store8 l 48 broken)))   ; a form says all there is to say
            (if (not (within q y)) (wider q g y))
            ;; j < b proves j + 1 fits and stays at most b. A failed edge restarts without the guess.
            (let (j (load4 q 48) b (load8 l 256))
              (if (and (= (load8 l 248) (+ j 1)) (!= y j) (> (hi y) (lo b))
                       (not (and (= (made-op y) 24) (= (made-a y) j) (is (made-b y) 1) (> (answered-before 37 j b) 0))))
                  (do (store8 l 248 -1) (store8 q 0 NOT-BELOW) (store8 l 48 (| (load8 l 48) OPEN-HERE))))
              (goes-round j y))))))))

;; Try tighter bounds once, joining the incoming source with the back edge. The head already includes the wider guess.
(def (slot-nearer c q l)
  (if (or (= (load8 q 0) 1) (= (load8 q 0) NOT-BELOW))
    (let (g (load8 q 40) n (if (> g 0) (plain (now-in c) g) 0) m (load4 q 52))
      (if n
        (let (low (min (lo (- n 1)) (lo m)) high (max (hi (- n 1)) (hi m)))
          (if (and (!= high HIGHEST) (!= low LOWEST) (or (> low (load8 q 16)) (< high (load8 q 24)))) (do (believe q g low high) (store8 q 0 2) (store8 l 48 (| (load8 l 48) BOUNDS-ANEW)))))))))

;; WISHES: a round that asks what form a slot has at a loop's head would rather know it. Such a loop becomes two: the general one, whose
;; rounds start with those tests, and within it, if all hold, one that knows them. A round that breaks a wish goes on in the general one.
(room GENERAL 8)
;; Loops within loops multiply the rounds, and a better version of each doubles them: after so many rows no loop becomes two any more.
(room ROWS-DONE 8)
;; MIX-BUDGET: numeric specialization budgets (0 = live defaults): standing rows, round rows, inline rows.
(given MIX-BUDGET 24)
(def (standing-limit) (let (v (load8 MIX-BUDGET 0)) (if v v MOST-STANDING)))
(def (round-limit) (let (v (load8 MIX-BUDGET 8)) (if v v MOST-ROUND)))
(def (inline-limit) (load8 MIX-BUDGET 16))
(def (full-budgets!) (do (store8 MIX-BUDGET 0 HIGHEST) (store8 MIX-BUDGET 8 HIGHEST) (store8 MIX-BUDGET 16 HIGHEST)))
(def (default-budgets!) (do (store8 MIX-BUDGET 0 0) (store8 MIX-BUDGET 8 0) (store8 MIX-BUDGET 16 0)))
(given MOST-WALKED 8)        ; optional tighter bound: what takes more rows is nothing
(def (walked-out?) (and (load8 MOST-WALKED 0) (> (load8 ROWS-DONE 0) (load8 MOST-WALKED 0))))
(def FEW-DONE (<< 1 18))
(def (most-done) (if (and (> (standing-limit) MOST-STANDING) (= (load8 MOST-WALKED 0) 0)) VISIT-BUDGET FEW-DONE))
(room WISHES 8)
;; A fact shared by every path must hold on the general path too.
;; A guarded copy only pays when there is code to run.
(def (wish r g)
  (and (not (or (load8 PROVING 0) (load8 GENERAL 0)))
    (let (q (rec go (l (load8 LOOPS 0) best 0) (if l (go (load8 l 40) (let (q (wishing l r)) (if q q best))) best)))
      (and q (or (> (load8 q 32) 0) (and (= (load8 q 32) 0) (do (store8 q 32 g) (store8 WISHES 0 (+ (load8 WISHES 0) 1)) 1)))))))
(def (wishing l r)
  (and (load8 l 208) (load8 (load8 l 8) 40)
    (rec go (f (load8 l 200) i 0 q (load8 l 208))
      (if (not f) 0 (= i (load8 f 8)) (go (load8 f 16) 0 q)
        (= (load8 q 8) (+ r 1)) (if (load8 l 216) (+ (- q (load8 l 208)) (load8 (load8 l 216) 208)) q)
        (go f (+ i 1) (+ q BELIEF))))))
(def (wished l) (rec go (f (load8 l 200) i 0 q (load8 l 208)) (and f (if (= i (load8 f 8)) (go (load8 f 16) 0 q) (or (load8 q 32) (go f (+ i 1) (+ q BELIEF)))))))
;; Tests the wishes of general loop G from the values of now: if all hold, YES is what follows, else NO. Says if NO can be reached.
(def (granted g yes no t l) (granted-from g yes no t l (load8 g 200) 0 (load8 g 208)))
(closed (granted-from g yes no t l f i q)
  (if (not f) (do (call yes t l) 0)
    (= i (load8 f 8)) (granted-from g yes no t l (load8 f 16) 0 q)
    (let (c (+ (load8 f 0) (* 8 i)) x (now-in c) w (load8 q 32) next (+ q BELIEF))
      (if (or (= w 0) (plain x w)) (granted-from g yes no t l f (+ i 1) next)
        (or (known x) (formed x)) (do (call no t g) 1)
        ;; A successful form test can bound the number inside it. Keep that fact on this arm only.
        (let (mark (trail) got (applied (+ w 1) x)
              is (if (and got (not (known (- got 1)))) (- got 1)
                   (let (r (fresh-register INT 3)) (put (+ w 1) r x 0) r)))
          (let (q (put-question is) n (do (learn is 1) (worked-number x w)))
            (note! c (+ (as-form w (if n (- n 1) (taken-apart x (+ w 2)))) 1))
            (granted-from g yes no t l f (+ i 1) next)
            (otherwise q)
            (call no t g)
            (undo mark)
            (ways-met q)
            1))))))
(def (nothing t l) 0)
(def (other-width base at op)
  (if (< op 19) (contained base at op 19) (recall base at (if (= op 19) 39 19))))
;; A contained read needs only its own bits. A range whose endpoints
;; share the prefix through this field fixes it, even if lower bits vary.
;; Return the register plus one, or zero to leave the load in place.
(def (contained base at op wide)
  (let (bytes (size wide) offset (& at (- bytes 1)) start (- at offset)
        v (if (<= (+ offset (size op)) bytes)
            (let (w (recall base start wide)) (if (or w (!= wide 19)) w (recall base start 39))) 0)
        field (if v (field-of (- v 1) offset (narrower op)) 0))
    (if (or field (= wide (+ op 1))) field (contained base at op (- wide 1)))))
(def (field-of x offset mask)
  (let (shift (<< offset 3) low (>> (lo x) shift))
    (if (= low (>> (hi x) shift)) (+ (int-const (& low mask)) 1)
        (and (= offset 0) (= (kind x) INT) (range x 0 mask)) (+ x 1) 0)))
(def (at-any-width base at op) (let (v (recall base at op)) (if v v (other-width base at op))))
;; An object that was just made was written by its plain address. What is known of that one, which ends where objects move, is known of the object and of one that lies in it.
(def (by-address base at op)
  (rec go (x base at at)
    (let (v (if (!= x base) (at-any-width x at op) 0))
      (if v v (and (= (made-op x) 1) (!= (kind (made-a x)) NUM)) (go (made-a x) at)
        (and (= (made-op x) 24) (known (made-b x))) (go (made-a x) (+ at (lo (made-b x)))) 0))))
;; An object's first byte says what it is and never changes, so what is known of it outlives every call.
(def READ-WORD 65)       ; a plain number that was read
(def (make-load op a off) (load-with op a off 0))
(closed (load-with op a0 off distinct)
  (let (a (simple (written-as a0 INT)) base (base-of a) at (+ (added-of a) off))
    (if (and (= op 39) (slots base)) (now-in (slot base at))
      ;; A declared function keeps its arity when its code changes.
      (and (= op 17) (!= base NONE) (= (made-op base) 53) (= (& at (- FN 1)) FN-ARITY)
           (>= at (* FIRST-OWN FN)) (< at (* (made) FN)) (do (ensure-fn-num (/ at FN)) (& (fn-notes (fn (/ at FN))) VALUE))) (int-const (fn-params (fn (/ at FN))))
      (and (= base NONE) (or (frozen at) (u< (- at (load8 FIXED-WORDS 0)) (load8 FIXED-WORDS 8)))) (const (loaded at op) (result op))
      (let (x base first (and (= op 16) (= at 0) (!= x NONE) (= (kind x) VAL)) p (if first (equal-place 16 x 0) 0)
            v (if first (load8 p 0) (recall base at op))
            w (if v 0 (let (w (other-width base at op)) (if (or w (= base NONE) (< op 18)) w (by-address base at op)))))
        (if v (- v 1)
          (and w (= op 19)) (written-as (- w 1) INT)
          (and w (= op 39)) (moved (- w 1) VAL)
          w (- w 1)
          (and first (> (being x) 0) (& (being x) 255)) (int-const (& (being x) 255))
          (and (= op 18) (= at 8) (!= x NONE) (& (being x) 255) (u< (- (being x) 256) (<< 65535 8))) (int-const (>> (being x) 8))
          (let (bx (if (!= x NONE) x (if (and (= op 39) (> (being a0) 0)) a0 NONE))
                bo (if (!= x NONE) at off)
                r (if (or first (and (= op 17) (= at 0) (!= x NONE) (= (kind x) VAL))) (made! (register INT) op x 0)
                    (and (= op 39) (!= bx NONE)) (made! (register VAL) (if (or distinct (element-load? bx bo)) ELEMENT-LOAD O-LOADV) bx bo)
                    (made! (register (result op)) READ-WORD x at)))
            (if (< op 19) (ranged! r 0 (narrower op)))
            (if (not first) (read-round x at op))
            (put-memory op r (place-of-base a base) at)
            (example-read r op x at)
            (if (and (load8 WILL-OPEN 0) (= (made-op r) ELEMENT-LOAD)) (put 1 r r DISTINCT-ELEMENT))
            (if first (note! p (+ r 1)) (remember base at op r))
            r))))))
;; The register that holds the address now.
(def (place-of-base a base) (if (= base NONE) NONE (and (= (made-op a) 24) (known (made-b a))) (made-a a) a))
;; Words of the rooms stand together, in every program: those of one page share the address in front of them. How far behind it AT is; 0 for all others, which may move apart.
(def (in-page at) (let (off (- at (int (table)))) (if (and (>= off (+ ROOMS-AT 32768)) (u< off 0x78000000)) (& at 4095) 0)))
(def (put-memory op d base at)
  (if (and (!= base NONE) (u< at 65536)) (put op d (holder base) at)
    (let (off (in-page at) page (int-const (- at off))) (put op d (if (= base NONE) page (make 24 base page)) off))))
(def (same-bits? v stored)
  (and v (or (= v (+ stored 1)) (= (holder (- v 1)) (holder stored)) (and (known stored) (is (- v 1) (lo stored))))))
(def (same-word? base at as stored e)
  (or (and e (same-bits? (load8 e 32) stored))
      (same-bits? (other-width base at as) stored)))
;; What the lower bits of R that MASK names come from: whoever stores only those doesn't need the others put right.
(def (low-of r mask)
  (let (o (made-op r) a (made-a r) b (if (or (= o 30) (= o 35)) (made-b r) 0))
    (if (and (= o 30) (known b) (= (& (lo b) mask) mask) (= (kind a) INT)) (low-of a mask)
      (and (= o 35) (is b 32) (= (made-op a) 33) (is (made-b a) 32) (= (& mask 0xffffffff) mask) (= (kind (made-a a)) INT)) (low-of (made-a a) mask)
      r)))
;; Half a word written: what is known of the other half stays.
(closed (make-store op a0 off w unused)
  (let (a (simple (written-as a0 INT)) base (base-of a) at (+ (added-of a) off) private (and (= op 23) (slots base)) v (if private w (= op 23) (written-as w VAL) (low-of (written-as w INT) (narrower (- op 4))))
        as (if (= op 23) (if (= (kind v) VAL) 39 19) (- op 4)) raw (if (formed w) w v) e (if private 0 (standing base at as))
        ;; Compare and remember exactly what a load would return.
        stored (if (= op 23) raw (make 30 raw (int-const (narrower as)))))
    (if private (let (w (moved v VAL)) (do (example-held w (made-a base) at) (note! (slot base at) (+ w 1))))
      (not (same-word? base at as stored e))
      (do
        (put-memory op v (place-of-base a base) at)
        (if (and unused (!= base NONE) (= (kind base) INT) (or (= (made-op base) READ-WORD) (and (= (made-op base) NONE) (!= (made-b base) 6)))) (kind! base (| INT UNUSED)))
        (let (beside (if (= op 22) (contained base (^ at 4) 18 19) 0))
          (end-facts (| BEHIND IN-PLACE (<< (- op 20) 9)) base at 0)
          (if beside (remember base (^ at 4) 18 (- beside 1))))
        (if e (do (alive! e) (note! (+ e 32) (+ stored 1)) (if (= as 39) (holds! (>> (- e ENTRIES) 6) stored)))
          ;; What a way writes down in a variable of the system is for others: a loop that kept it would hand it from round to round.
          (if (not (and (= base NONE) (known stored))) (remember base at as stored)))))))

;; A word written down for whoever goes on elsewhere, each once: nobody of this walk reads it again, so it ends no fact and makes none.
(def (put-last at v) (put-memory 23 (written-as v VAL) NONE at))

;; JOINS. A place that several ways reach: mark 8 (of the trail), row 8 (where it was opened), its landings 8, bound 8, how many values 8, the row
;; that every way comes by 8; then for each value where mix keeps it 8 and its kind 8. All ways land at one place. In bound code a known number is a
;; step of the bound program, as in an interpreter that says how a part ended: ways that bring different ones land apart, and what follows is walked
;; once for each. Slots that a way has changed are values too.
;; A landing: how many came 8, the last way 8, its join 8, the landing before it 8, its row 8, the last of its items 8.
;; An item: where mix keeps it 8, its kind and arrival count 4 each, the register it lands in 8, the one for its plain number 8, its form 8 (0 none yet, -1 none), the item
;; before it 8, first and last value 8 each. The register right on every way + 1 replaces the last pointer.
;; A way: the way before it 8, how many notes 8, its values 8, how many 8, the landing's last item before it 8, then address and value of each note.
;; A value: its item (later next value) 8, register + 1 8, lo 8, hi 8, plain number + 1 8, lo 8, hi 8, what 8.
;; What is learned before the first ways part, or once they have met again, is known behind the join too: until then it is the one in UNPARTED, and
;; its mark and row move on. Word 48: the join that was there before it, 56: the frames where it was opened, 64: how many entries
;; there were, 72: from which word on SPACE is free once it is done, or 0, 96: how many had arrived anywhere, 104: 1 if row 8 is kept free for it.
(def JOINED 112)
(room UNPARTED 8)
;; Two joins from one row, for the answers yes and no, move on together: word 88 is the other one.
(rare (moves-on now) (let (k (load8 UNPARTED 0)) (do (if k (do (moved-on k) (if (load8 k 88) (moved-on (load8 k 88))))) (store8 UNPARTED 0 now) k)))
(def (moved-on k) (do (store8 k 0 (trail)) (store8 k 40 (rows)) (store8 k 64 (load8 ENTRY-COUNT 0))))
(def (come-to? k) (or (load8 k 16) (and (load8 k 88) (load8 (load8 k 88) 16))))
(def (join t)
  (let (k (space JOINED))
    (store8 k 48 (moves-on k)) (store8 k 56 (load8 HELD 0))
    (store8 k 0 (trail)) (store8 k 8 (rows)) (store8 k 16 0) (store8 k 24 (load8 t 40)) (store8 k 32 0) (store8 k 40 (rows)) (store8 k 64 (load8 ENTRY-COUNT 0)) (store8 k 72 0) (store8 k 80 (load8 LOOPS 0)) (store8 k 88 0) (store8 k 104 0) (store8 k 96 (load8 ARRIVED-AT 0)) k))
(def (join-item k i) (+ k JOINED (* 16 i)))
(def (joins k cell of)
  (let (p (space 16)) (store8 p 0 cell) (store8 p 8 of) (store8 k 32 (+ (load8 k 32) 1))))
;; Registers occupy only the low half. Mark each cell once while listing it, then clear the marks before reading values.
(def (first-change c) (if (load4 c 4) 0 (do (store4 c 4 1) 1)))
(rare (unmark p n stride)
  (rec go (i 0) (if (< i n) (do (store4 (load8 (+ p (* i stride)) 0) 4 0) (go (+ i 1))))))
(def ITEM 72)
(def VALUE-OF 64)
(def WAY 48)
(def (new-item g cell of)
  (let (e (on-ways ITEM))
    (store8 e 0 cell) (store8 e 8 of) (store8 e 16 (fresh-register of 4)) (store8 e 32 0) (store8 e 40 (load8 g 40)) (store8 e 48 0) (store8 e 56 0) (store8 e 64 0) (store8 g 40 e) e))
(def (item-of g cell of)
  (rec go (e (load8 g 40))
    (if (not e) (new-item g cell of) (= (load8 e 0) cell) e (go (load8 e 40)))))
(def (landing k values)
  (let (first (load8 k 16) apart (and (real-loop) (< (load8 REGISTERS 0) 1024)) g (if apart (fitting k values first 1) 0))
    (if g g
      (and first (not (and apart (not (load8 first 24))))) (let (g (fitting k values first 0)) (if g g (new-landing k)))
      (new-landing k))))
;; The landing where the values fit. In a loop the first two ways that bring values of other forms land apart: APART.
(def (fitting k values g apart)
  (rec go (g g) (if (or (not g) (same-step k values (load8 (load8 g 8) 16) 0 (load8 k 24) apart)) g (go (load8 g 24)))))
(def (new-landing k)
  (let (g (on-ways 48))
    (store8 g 0 0) (store8 g 8 0) (store8 g 16 k) (store8 g 24 (load8 k 16)) (store8 g 32 (if (and (load8 k 104) (not (load8 k 16))) (load8 k 8) -1)) (store8 g 40 0) (store8 k 16 g)
    g))
;; A constant of another form than what the other way brings, as undefined or NaN beside a number: together nobody would know either.
;; So it is with a small whole number beside a value of any kind, as the usual and the rare way of a sum bring it: what follows would ask the usual one again.
;; What is only proven makes no code, and its lists have to hear of both.
(def (forms-meet? a b)
  (let (x (- (load8 a 8) 1) y (- (load8 b 8) 1) constant (same-always? a x))
    (if (= constant (same-always? b y)) (or constant (load8 PROVING 0) (not (or (is-lost? a b) (is-lost? b a))))
        (let (f (form-of x) e (load8 b 0) g (load8 e 32)) (or (= f g) (and (< f 1) (< g 1)) (and (load8 ONE-NUMBER 0) (> f 0) (> g 0) (if (load8 e 64) (and (not constant) (= (plain-kind f) NUM)) (and (whole-known x) (= (plain-kind g) NUM)))))))))
(def (is-lost? a b) (and (>= (load8 a 16) (- -1 BELOW-TAG)) (< (load8 a 24) 0) (< (load8 b 16) 0) (> (load8 b 24) BELOW-TAG)))
(def (same-always? v x) (if (formed x) (known (made-a x)) v (= (load8 v 16) (load8 v 24)) (known x)))
(rare (same-step k a b i bound split-val)
  (or (= i (load8 k 32))
    (let (at (* VALUE-OF i) x (load8 (+ a at) 16) y (load8 (+ b at) 16) known-x (= x (load8 (+ a at) 24)) known-y (= y (load8 (+ b at) 24)) of (load8 (join-item k i) 8))
      (and (if (= of INT) (or (not bound) (and (= known-x known-y) (or (not known-x) (= x y))))
               (not (and split-val (= of VAL))) 1
               (and (or (not bound) (not (and known-x known-y)) (= x y)) (forms-meet? (+ a at) (+ b at))))
           (same-step k a b (+ i 1) bound split-val)))))
;; All arrivals in order: a walk that is taken back takes back its own.
;; WAYS: the landings, items, values and ways of all that arrived, one after the other, and with each arrival where its own end. So SPACE holds nothing
;; that outlives the way of a branch that made it. A join that is done has no landing any more that names it, and gives back what stands at the end.
(room ARRIVED-AT 8)
(def WAYS TURNS-3)
(room WAYS-AT 8)
(def (ways-end) (let (top (load8 ARRIVED-AT 0)) (if top top WAYS)))
(def (on-ways n) (let (a (load8 WAYS-AT 0)) (do (store8 WAYS-AT 0 (+ a n)) a)))
(def (join-over k) (do (rec go (g (load8 k 16)) (if g (do (store8 g 16 0) (go (load8 g 24))))) (ways-over (load8 k 96))))
(def (ways-over from)
  (let (top (load8 ARRIVED-AT 0))
    (if (and (> top from) (not (load8 (load8 (- top 16) 0) 16)))
      (do (store8 ARRIVED-AT 0 (load8 (- top 8) 0)) (ways-over from)))))
(closed (depart to)
  (let (top (load8 ARRIVED-AT 0) g (if (> top to) (load8 (- top 16) 0) 0))
    (if g
      (do (store8 ARRIVED-AT 0 (load8 (- top 8) 0))
          (if (load8 g 16)
            (do (store8 g 40 (load8 (load8 g 8) 32))
                (store8 g 0 (- (load8 g 0) 1)) (store8 g 8 (load8 (load8 g 8) 0))
                (if (= (load8 g 0) 0) (store8 (load8 g 16) 16 (load8 g 24)))))
          (depart to)))))
;; Value v is what cell holds.
;; Words that go round in the innermost loop. Every way to a join brings such a word of the object that it has now: what it knows, or it loads it. The word is an item whose cell is no address, but odd: the object's item offset in SPACE << 32, and place and operation as a loop says them.
;; Which object: the value of the join that is of that kind, or the one that stands in memory where the loop has it from.
;; Calls g with a, the object, and demand << 48, value of the join << 32 (IN-MEMORY: none), place and operation.
(def IN-MEMORY 0xffff) (def INV-BASE 0xfffe) (def INV-WORD (<< 1 61))
(def (round-words k g start)
  (let (l (real-loop) n (if (and l (not (load8 l HOLDS-LOOPS)) (> (load8 k 8) (load8 l 16))) (load8 l 264) 0))   ; none for a way that leaves the loop
    (rec go (d 0 i 0 a start)
      (if (= d n) a
        (let (c (load8 (round-read l d) 0))
          (if (>= (>> c 32) 0x10000)
            (let (bx (- (>> c 32) 0x10000))
              (go (+ d 1) 0 (if (and (= (kind bx) VAL) (not (formed bx)) (or (and (& (>> (load8 l ANCHORED) d) 1) (there? bx)) (recall (base-of bx) (+ (added-of bx) (& (>> c 8) 0xffffff)) (& (>> c 1) 127))))
                              (call g a bx (| (<< d 48) (<< INV-BASE 32) (& c 0xffffffff))) a)))
            (let (p (loop-item l (>> c 32)) cell (load8 p 0) mark (| (<< d 48) (& c 0xffffffff)))
              (if (u< (- cell ENTRIES) (<< 1 24)) (go (+ d 1) 0 (if (load8 (- cell 32) 0) (round-word-of (now-in cell) p c mark IN-MEMORY g a) a))
                (= i (load8 k 32)) (go (+ d 1) 0 a)
                (let (w (load8 (load8 (join-item k i) 0) 0) x (if w (simple (- w 1)) 0) s (load8 p 40))
                  (go d (+ i 1) (if (and w (= (kind x) VAL) (not (formed x)) (> s 0) (= (& s 255) (& (seen-what x) 255))) (round-word-of x p c mark i g a) a)))))))))))
(def (round-word-of x p c mark i g a)
  (if (and (= (kind x) VAL) (not (formed x)) (or (recall (base-of x) (+ (added-of x) (& (>> c 8) 0xffffff)) (& (>> c 1) 127)) (or (there? x) (and (= i IN-MEMORY) (not (known x)) (there? (load8 (- (load8 p 0) 24) 0)))))) (call g a x (| mark (<< i 32))) a))
;; A word of x, which may be no object: then the same one of another is loaded, that of the object where CELL finds x, or what the program begins with. Nobody asks for it.
(def (object-at cell) (if (and (u< (- cell ENTRIES) (<< 1 24)) (there? (load8 (- cell 24) 0))) (written-as (load8 (- cell 24) 0) INT) (function-table)))
;; The table address is invariant. Its contents still follow ordinary memory facts.
(def (function-table)
  (let (p (equal-place 53 0 0))
    (if (load8 p 0) (- (load8 p 0) 1)
      (let (r (made! (register INT) 53 0 0)) (note! p (+ r 1)) (put 53 r 0 0) r))))
(def (word-of x c cell)
  (let (op (& (>> c 1) 127) off (& (>> c 8) 0xffffff))
    (if (or (there? x) (recall (base-of x) (+ (added-of x) off) op)) (make-load op x off)
      (let (a (written-as x INT) o (object-at cell) r (make-load op (make 24 o (make 26 (make 25 a o) (let (k (int-const (kept-constant))) (make 38 k (make 24 a k))))) off))
        (do (remember (base-of x) (+ (added-of x) off) op r) r)))))
(def (round-word x c) (word-of x c (memory-cell c)))
(def (round-loaded a x c) (do (round-word x c) a))
(def (round-noted a x c) (do (store8 (on-ways VALUE-OF) 0 c) (+ a 1)))
(def (memory-cell c) (let (l (real-loop) idx (>> (load8 (round-read l (>> c 48)) 0) 32)) (if (>= idx 0x10000) 0 (load8 (loop-item l idx) 0))))
;; What a value was made of may have become known since.
(rare (worked-out r)
  (let (op (made-op r) a (made-a r))
    (if (or (known r) (formed r)) r
      (= op 1) (let (x (worked-out a)) (if (known x) (const (lo x) (kind r)) r))
      (and (u< (- op 24) 15) (known a) (known (made-b r)) (gives? op (lo a) (lo (made-b r)))) (const (calc op (lo a) (lo (made-b r))) (kind r))
      r)))
(def (value! v cell) (value-is! v (load8 cell 0)))
(def (value-is! v w)
  (let (x (if w (simple (worked-out (- w 1))) 0))
    (store8 v 0 0) (store8 v 8 (if w (+ x 1) 0)) (store8 v 16 (if w (lo x) 0)) (store8 v 24 (if w (hi x) 0)) (store8 v 32 0) (store8 v 56 (if w (seen-what x) 0))))
;; Where a language has one kind of number, a whole number that is known is a fraction too: a way that brings it and one that brings a fraction bring
;; the same form. Until a whole number comes that isn't known, such ways put both down, and the fraction in register 64 of the item.
(def (whole-known x) (let (h (if (and (known x) (= (kind x) VAL)) (form-of x) 0) n (if (> h 0) (plain x h) 0)) (if (and n (= (kind (- n 1)) INT) (u< (+ (lo (- n 1)) (<< 1 53)) (<< 1 54))) n 0)))
(def (as-fraction-too n) (if (= (kind (- n 1)) INT) (+ (const (calc 48 (lo (- n 1)) 0) NUM) 1) n))
(rare (fraction-too x e)
  (let (n (whole-known x) first (= (load8 e 32) 0) g (form-for NUM))
    (if n (do (if first (store8 e 64 (fresh-register NUM 4)))
              (if (load8 e 64) (put 1 (load8 e 64) (- (as-fraction-too n) 1) 0)))
        (load8 e 64) (do (if (and (not (same-always? 0 x)) (plain x g)) (do (store8 e 32 g) (store8 e 24 (load8 e 64)))) (store8 e 64 0))
        0)))
;; Brings value v to item e: the value itself, and its plain number as long as all have one. What nobody reads there goes when the function is done.
(def (brought v e)
  (store8 v 0 e)
  (if (load8 v 8)
    (let (x (- (load8 v 8) 1) j (load8 e 16))
      (example-brought j x)
      (brings! j x)
      (if (and (load8 ONE-NUMBER 0) (= (load4 e 8) VAL)) (fraction-too x e))
      (if (and (= (load8 e 32) 0) (= (load4 e 8) VAL))
        (let (g (form-of x)) (store8 e 32 g) (if (> g 0) (store8 e 24 (fresh-register (plain-kind g) 4)))))
      (if (> (load8 e 32) 0)
        (let (p (plain x (load8 e 32)) w (if (or p (not (load8 ONE-NUMBER 0)) (!= (plain-kind (load8 e 32)) NUM)) p (whole-known x)) n (if w (if p p (as-fraction-too w)) 0))
          (if n (do (put 1 (load8 e 24) (- n 1) 0) (example-from (load8 e 24) (- n 1)) (store8 v 32 n) (store8 v 40 (lo (- n 1))) (store8 v 48 (hi (- n 1)))) (store8 e 32 -1))))
      (let (y (if (and (formed x) (written-reg x)) (- (written-reg x) 1) x))
        (if (formed y) (put (made-b y) j (made-a y) 0) (!= y j) (put 1 j y 0))))))
;; A jump to a landing names it by where mix keeps it, until the join is done and it has a row.
(def PENDING (<< 1 31))
;; A join behind many rows keeps one free in front of them: the first landing's block stands there, and nothing has to move.
(def MOST-MOVED 64)
(def (join-behind t next end) (if (> (- end next) MOST-MOVED) (let (at (put GONE 0 0 0) k (join t)) (do (store8 k 8 at) (store8 k 104 1) k)) (join t)))
(def (landing-row g) (if (= (load8 g 32) -1) (+ PENDING (- g WAYS)) (load8 g 32)))
;; Nothing has parted since the join was opened: this way is the only one, and what it knows simply stays.
(def STRAIGHT -1)
(def (arrive k) (if (and (load8 UNPARTED 0) (or (= (load8 UNPARTED 0) k) (= (load8 UNPARTED 0) (load8 k 88))) (not (come-to? k)) (= (load8 LOOPS 0) (load8 k 80))) (do (note! (+ k 16) STRAIGHT) 0) (arrive-parted k)))
(closed (arrive-parted k)
  (let (loaded (round-words k round-loaded 0) items (load8 k 32) values (do (store8 WAYS-AT 0 (ways-end)) (on-ways (* VALUE-OF items))) mark (load8 k 0) at (load8 ARRIVED-AT 0) n (- (trail) mark)
        ;; what was there before anything is brought
        rows (rows) registers (load8 REGISTERS 0)
        ;; how many entries there were when the join was opened
        known (load8 k 64)
        ;; the slots, and values that stand in an object, that it has changed
        changed (rec go (i 0 m items)
            (if (= i n) m
              (let (p (load8 (+ TRAIL (* 16 (+ mark i))) 0))
                (if (and (or (slot-of? p (load8 k 56)) (value-cell? p known)) (first-change p))
                    (do (store8 (on-ways VALUE-OF) 0 (int p)) (go (+ i 1) (+ m 1)))
                  (go (+ i 1) m)))))
        m (do (unmark (+ values (* items VALUE-OF)) (- changed items) VALUE-OF) (leads-noted known (round-words k round-noted changed))))
    (rec go (i 0) (if (< i items) (do (value! (+ values (* VALUE-OF i)) (load8 (join-item k i) 0)) (go (+ i 1)))))
    (let (g (landing k values) before (load8 g 40))
      (rec go (i 0)
        (if (< i m)
          (let (v (+ values (* VALUE-OF i)) c (if (< i items) (load8 (join-item k i) 0) (load8 v 0)))
            (if (& c LED) (do (value-is! v (led-to (^ c LED))) (brought v (item-of g c (result (load8 (entry (- (^ c LED) 1)) 24)))))
              (and (>= i items) (& c 1))
                (let (tag (& (>> c 32) 0xffff) inside (= tag IN-MEMORY) inv (= tag INV-BASE)
                      o (if (or inside inv) 0 (+ values (* VALUE-OF tag)))
                      bx (if inv (- (>> (load8 (round-read (real-loop) (>> c 48)) 0) 32) 0x10000) 0)
                      e (if inside (item-of g (int (memory-cell c)) VAL) inv 0 (load8 o 0)))
                  (value-is! v (+ 1 (round-word (if inside (now-in (memory-cell c)) inv (simple bx) (- (load8 o 8) 1)) c)))
                  (brought v (item-of g (if inv (| INV-WORD (<< bx 32) (& c 0xffffffff)) (| (<< (- e WAYS) 32) (& c 0xffffffff))) (result (& (>> c 1) 127)))))
              ;; Written registers are distinct and in the same order on every way.
              (< i items) (let (w (load8 g 8)) (brought v (if w (load8 (+ (load8 w 16) (* VALUE-OF i)) 0) (new-item g c (load8 (join-item k i) 8)))))
              (do (value! v (pointer c)) (brought v (item-of g c (if (slot? (pointer c)) VAL (result (load8 (pointer (- c 8)) 0)))))))
            (go (+ i 1)))))
      (let (way (on-ways WAY))
        (store8 way 0 (load8 g 8)) (store8 way 16 values) (store8 way 24 m) (store8 way 32 before) (store4 way 40 rows) (store4 way 44 registers) (store8 g 8 way) (store8 g 0 (+ (load8 g 0) 1))
        (let (dead-e (entry known) floor-e (entry (load8 FLOOR 0))
              src-start (+ TRAIL (<< mark 4)) src-end (+ src-start (<< n 4)) way-start (+ way WAY)
              ;; A cell that was noted more than once is there once: until all are, it holds where that is.
              to-end (rec go (src src-start to way-start)
                       (if (= src src-end) to
                         (let (from (load8 src 0) now (load8 from 0))
                           (if (or (if (u< (- from SPACE) (<< 1 28)) (>= from k)
                                     (and (u< (- from ENTRIES) (<< 1 24)) (or (< from floor-e) (and (>= from dead-e) (= (load8 (+ ENTRIES (& (- from ENTRIES) -64)) 0) 0)))))
                                   (and (u< (- now way-start) (- to way-start)) (= (load8 (pointer now) 0) (int from))))
                             (go (+ src 16) to)
                             (do (store8 to 0 from) (store8 to 8 now) (store8 from 0 to) (go (+ src 16) (+ to 16)))))))
              w (>> (- to-end way-start) 4))
          (rec go (p way-start) (if (< p to-end) (do (store8 (load8 p 0) 0 (load8 p 8)) (go (+ p 16)))))
          (store8 way 8 w)
          (store8 to-end 0 g) (store8 to-end 8 at) (store8 ARRIVED-AT 0 (+ to-end 16))))
      (put-place 7 0 (landing-row g))
      0)))
;; Values lie between the start of their array and the way allocated after it.
(def (on-way? w v) (and (>= v (load8 w 16)) (< v w)))
(def (append-value e v)
  (let (tail (load8 e 56))
    (store8 v 0 0) (store8 (if tail tail (+ e 48)) 0 v) (store8 e 56 v)))
;; After the last arrival, thread values by item in arrival-list order.
;; Keep the first value on each way. The item kind shares its word with the count.
(closed (thread-values g)
  (rec ways (w (load8 g 8))
    (if w
      (let (from (load8 w 16) end (+ from (* VALUE-OF (load8 w 24))))
        (rec go (v from)
          (if (< v end)
            (let (e (load8 v 0) tail (load8 e 56))
              (if (not (on-way? w tail))
                (do (append-value e v) (store4 e 12 (+ (load4 e 12) 1))))
              (go (+ v VALUE-OF)))))
        (ways (load8 w 0))))))
;; TOGETHER. `a and b and c` of truth values parts the ways at each question, and the machine guesses each time. Where one way of a join brings the number K and
;; the other a value Y that is K or its neighbour, both come from one sum: K - (P & (K - Y)), where P is 1 on the way of Y. The rules make of it the `&` of the
;; bits that were read. So Y is read on every way: no more than a few words, and P must itself be a truth value from memory, which proves no address.
(def MOST-TOGETHER 10)
(rare (from-memory? c deep)
  (or (loads (& (made-op c) 65535)) (= (made-op c) READ-WORD) (and (known c) (= deep 0))
      (and (> deep 1) (< (made-op c) 37) (from-memory? (made-a c) (- deep 1)) (or (= (made-op c) 1) (known (made-b c)) (from-memory? (made-b c) (- deep 1))))))
;; The value that rows i..end bring to item E, if they do no more than read and reckon, else 0.
(rare (brought-by e i end)
  (let (k (- end 2) m (row k))
    (and (u< (- k i) MOST-TOGETHER) (= (row-op (row (+ k 1))) O-LEAVE) (= (row-op m) O-MOVE) (= (row-d m) (load8 e 16))
         (rec go (i i) (or (= i k) (let (op (row-op (row i))) (and (or (loads op) (< op 2) (u< (- op 24) 2) (u< (- op 30) 9)) (go (+ i 1))))))
         (rec go (v (load8 e 48)) (if (or (= v 0) (= (load8 v 8) (+ (row-a m) 1))) v (go (load8 v 0)))))))
;; The way of K is one of the `if` in the block at row P. The other one leaves the block, behind which stands the way of Y.
(rare (together g p)
  (let (e (load8 g 40) if (row (+ p 1)))
    (and (= (load8 g 0) 2) (= (load8 e 40) 0) (= (load8 e 8) (<< 2 32)) (not (a-word? (load8 e 0))) (= (row-op (row p)) O-LOOP) (= (row-op if) O-IF)
      (let (else (row-place if) shut (- (row-place (row p)) 1) on (= else (+ p 3)) out (row (if on (+ p 2) (+ else 1))) c (row-a if)
            y (brought-by e (+ shut 2) (rows)) k (brought-by e (if on (+ else 1) (+ p 2)) (if on shut else)))
        (and y k (= (row-op out) O-LEAVE) (= (row-place out) p) (range c 0 1) (from-memory? c 4)
          (let (is (load8 k 16) lo (load8 y 16) hi (load8 y 24) up (>= lo is) x (- (load8 y 8) 1))
            (and (= is (load8 k 24)) (if up (u< (- hi is) 2) (and (<= hi is) (u< (- is lo) 2)))
              (do
                (copy8 (row p) (row (+ shut 2)) (- (rows) shut 4))
                (store8 ROW-COUNT 0 (- (+ p (rows)) shut 4))
                ;; How far Y reaches holds on its way only: the sum is made with that, and it is taken back.
                (let (mark (let (mark (trail)) (do (narrow x lo hi) mark)) at (int-const is) way (if on c (make 32 c (int-const 1)))
                      sum (+ 1 (moved (make (if up 24 25) at (make 30 way (if up (make 25 x at) (make 25 at x)))) VAL)))
                  (do (undo mark) sum))))))))))
;; Rows that were moved in front of a question are done on every way: what they read is known, and nobody reads it again.
(rare (reads-stay i end)
  (if (< i end)
    (let (r (row i) op (row-op r))
      (do (if (loads op) (let (base (base-of (row-a r)) at (+ (added-of (row-a r)) (row-b r))) (if (not (recall base at op)) (remember base at op (row-d r)))))
          (reads-stay (+ i 1) end)))))
;; The join is done: each landing gets a block around all that was written since the join was opened, and what follows is walked behind it.
;; First every way brings along those slots that only others have changed.
;; The join that was there before is the one in UNPARTED again, if nobody has come to it yet.
(def (outer-again k) (let (k (load8 k 48)) (store8 UNPARTED 0 (if (and k (come-to? k)) 0 k))))
(rare (go-on k t next to end)
  (if (= (load8 k 16) STRAIGHT) (do (outer-again k) (note! HELD (load8 k 56)) (given-back k) (walk t next to end)) (go-on-parted k t next to end)))
;; The only jump to landing G is the last row: what follows it stands there anyway. It needs no block, and nothing that the jump brought.
(def (falls-to? g) (and (= (load8 g 0) 1) (let (r (row (- (rows) 1))) (and (= (row-op r) O-LEAVE) (= (row-place r) (if (load8 (load8 g 16) 104) (load8 g 32) (+ PENDING (- g WAYS))))))))
(closed (go-on-parted k t next to end)
  (let (at (load8 k 8) from (rows) mark (load8 k 0) n (rec go (g (load8 k 16) n 0) (if g (do (store8 g 32 (+ at n)) (go (load8 g 24) (+ n 1))) n)))
    (if n (undo mark))   ; where nobody arrives, what the others know stays
    (rec go (g (load8 k 16))
      (if g
        (do (if (> (load8 g 0) 1)
              (do (thread-values g)
                  (rec each (e (load8 g 40))
                    (if e
                      (do (if (and (not (a-word? (load8 e 0))) (not (all-bring? g e)))
                            (let (v (space VALUE-OF)) (value! v (load8 e 0)) (brought v e) (append-value e v)))
                          (each (load8 e 40)))))
                  (others-know g)))
            (go (load8 g 24)))))
    (let (falls (and (= n 1) (falls-to? (load8 k 16))) one (if (and (= n 1) (not falls) (load8 (load8 k 16) 40)) (together (load8 k 16) (load8 k 40)) 0))
     (if (or falls one)
      (let (g (load8 k 16) other (load8 k 88))
        (if falls (let (way (load8 g 8)) (do (store8 ROW-COUNT 0 (load4 way 40)) (store8 REGISTERS 0 (load4 way 44)) (if other (store8 other 88 0)))))
        (note! HELD (load8 k 56))
        (landed g)
        (if one (do (reads-stay (load8 k 40) (rows)) (note! (load8 (load8 g 40) 0) one)))
        (outer-again k) (given-back k) (join-over k)
        (walk t next to end))
      (do
    (if n (let (other (load8 k 88) n (- n (load8 k 104)))
      (do (if (or n (< from (rows))) (blocks at n (load8 k 40) from))
          ;; The other join from the same row parted behind these blocks.
          (if other (do (store8 other 88 0) (store8 other 40 (+ (load8 other 40) n)))))))
    ;; After relocation the landing rows are consecutive. Reuse their numbers as links in closing order.
    (rec go (i (- n 1) g (rec reverse (g (load8 k 16) last 0)
                          (if g (do (store8 g 32 last) (reverse (load8 g 24) g)) last)))
      (if g
        (let (close (put O-END 0 0 0) more (load8 g 32))
          (row! (row (+ at i)) O-LOOP close 0 (>> close 16))
          (undo mark)
          (note! HELD (load8 k 56))
          (landed g)
          (if (= n 1) (outer-again k) (store8 UNPARTED 0 0))
          (if (= n 1) (given-back k))
          (if (not more) (join-over k))
          (walk t next to end)
          (go (- i 1) more)))))))))
;; A call that has answered needs nothing any more of what was made for it from word BACK of SPACE on, nor the notes of it. There stand how many notes
;; and arrivals there were before it. The join around it takes its mark anew when ways part; one that a way has come to meanwhile keeps its mark, so all stays.
(def (given-back k)
  (let (back (load8 k 72) base (+ SPACE back) span (- (load8 SPACE-AT 0) back) from (+ TRAIL (<< (load8 base 0) 4)))
    (if (and back (or (load8 UNPARTED 0) (not (load8 k 48))))
      (do
        (rec go (p from to from end (+ TRAIL (<< (trail) 4)))
          (if (= p end) (store8 TRAIL-AT 0 (>> (- to TRAIL) 4))
            (u< (- (load8 p 0) base) span) (go (+ p 16) to end)
            (do (if (!= p to) (do (store8 to 0 (load8 p 0)) (store8 to 8 (load8 p 8)))) (go (+ p 16) (+ to 16) end))))
        (store8 ARRIVED-AT 0 (load8 base 8))
        (store8 SPACE-AT 0 back)))))
;; Make room for N blocks at row AT and move the rows from FROM on to row P.
(closed (blocks-range hi lo shift at n p m)
  (let (end (row lo) delta (<< shift 3))
    (rec go (r (row (- hi 1)))
      (if (>= r end)
        (let (w (load8 r 0) to (+ r delta) op (& w 65535))
          (store8 to 0 w)
          (if (and (< op 8) (& (>> 0xec op) 1))
            (let (q (| (& (>> w 16) 65535) (<< (>> w 48) 16)))
              (if (>= q PENDING) (let (b (load8 (+ WAYS (- q PENDING)) 32)) (if (!= b -1) (place! to b)))
                (>= q at) (place! to (+ q n (if (>= q p) m 0))))))
          (go (- r ROW)))))))
(def (blocks at n p from)
  (let (sp (load8 SPACE-AT 0) m (- (rows) from) mid (max p at) moving (if m (space (* 8 m)) 0))
    (if m (copy8 moving (row from) m))
    (blocks-range from mid (+ n m) at n p m) (blocks-range mid at n at n p m)
    (if m (copy8 (row (+ p n)) moving m))
    (store8 SPACE-AT 0 sp)
    (store8 ROW-COUNT 0 (+ from m n))))
;; What is known at a landing. If only one way came, all it knew still holds.
(def (landed g)
  (if (= (load8 g 0) 1)
      (knows-again (load8 g 8))
    (do
      (rec go (e (load8 g 40)) (if e (do (store8 e 56 (if (or (not (a-word? (load8 e 0))) (all-bring? g e)) (right-on-all g e) 0)) (go (load8 e 40)))))
      (rec ways (way (load8 g 8)) (if way (do (still-dead way (load8 ENTRY-COUNT 0)) (ways (load8 way 0)))))
      (all-know (load8 g 8))
      (rec go (e (load8 g 40)) (if e (do (if (not (a-word? (load8 e 0))) (landed-item e (load8 e 0))) (go (load8 e 40)))))
      (rec go (e (load8 g 40)) (if e (do (if (& (load8 e 0) LED) (landed-lead g (^ (load8 e 0) LED)) (& (load8 e 0) 1) (landed-word g e (load8 e 0))) (go (load8 e 40))))))))
;; What a slot that only others have changed holds on the ways that left it alone: each of them may know more of it than was known in front.
(def (a-word? c) (& c (| LED 1)))
;; What item E is behind the join stands there from now on. Where one way knows nothing of it, nobody does.
(def (remember-landed e base at op) (let (cell (space 8)) (do (landed-item e cell) (if (load8 cell 0) (remember base at op (- (load8 cell 0) 1))))))
(def (landed-lead g j)
  (let (e (entry (- j 1)) up (load8 e 48) item (rec go (i (load8 g 40)) (if (or (not i) (= (load8 i 0) (| LED j))) i (go (load8 i 40)))))
    (if (load8 (entry (- up 1)) 48) (landed-lead g up))
    (let (x (led-to up))
      (if (and x item (all-bring? g item))
        (let (base (base-of (- x 1)) at (+ (added-of (- x 1)) (load8 e 16)) op (load8 e 24))
          (if (and (!= base (load8 e 8)) (not (recall base at op)))
            (remember-landed item base at op)))))))
(def (left-alone? g e) (and (not (a-word? (load8 e 0))) (not (all-bring? g e)) (load8 (load8 e 56) 8)))
(def (brings? way e) (rec go (v (load8 e 48)) (and v (or (on-way? way v) (go (load8 v 0))))))
(closed (others-know g)
  (if (rec go (e (load8 g 40)) (and e (or (left-alone? g e) (go (load8 e 40)))))
    (rec ways (way (load8 g 8) first 1)
      (if way
        (let (mark (trail))
          (knows-again way)
          (rec go (e (load8 g 40))
            (if e
              (do (if (and (left-alone? g e) (or first (not (brings? way e))))
                    (let (v (load8 e 56) x (- (load8 v 8) 1) none (brings? way e))
                      (do (store8 v 16 (min (if first HIGHEST (load8 v 16)) (if none HIGHEST (lo x)))) (store8 v 24 (max (if first LOWEST (load8 v 24)) (if none LOWEST (hi x))))
                          (store8 v 56 (what-both (if first NOT-SEEN (load8 v 56)) (if none NOT-SEEN (seen-what x)))))))
                  (go (load8 e 40)))))
          (undo mark)
          (ways (load8 way 0) 0))))))
(def (all-bring? g e) (= (load4 e 12) (load8 g 0)))
(def (landed-word g e c)
  (if (all-bring? g e)
    (let (inv (& c INV-WORD) x (if inv (simple (& (>> c 32) 65535)) (now-in (load8 (+ WAYS (>> c 32)) 0))) off (& (>> c 8) 0xffffff) op (& (>> c 1) 127))
      (if (and (not (formed x)) (not (known x)) (not (recall (base-of x) (+ (added-of x) off) op)))
        (remember-landed e (base-of x) (+ (added-of x) off) op)))))
;; What every way has learned of a register still holds: the widest of its ranges, what object it is, and the rows that all have made.
;; So does what all say of the memory with the same registers: that was there before they parted.
(def (alive-cell? p) (and (u< (- p ENTRIES) (<< 1 24)) (= (& (- p ENTRIES) 63) 0)))
;; Note E of a way ends what `remember` wrote of an entry: does the way that is known now say the same?
(def (says-same e p first)
  (and (>= p (entry (load8 FLOOR 0))) (>= (- e (* 16 4)) (+ first WAY))
       (rec go (i 1) (or (= i 5) (let (q (+ p (* 8 i)) was (- e (* 16 (- 5 i)))) (and (= (load8 was 0) q) (= (load8 was 8) (load8 q 0)) (go (+ i 1))))))))
(closed (all-know first)
  (let (start (+ first WAY) end (+ start (<< (load8 first 8) 4)))
    (rec ways (way (load8 first 0))
      (if way
        (let (mark (trail))
          (knows-again way)
          (rec go (e start)
            (if (< e end)
              (let (p (load8 e 0) v (load8 e 8) now (if p (load8 p 0) 0))
                (if (= p 0) 0 (alive-cell? p) (if (not (and v now (says-same e p first))) (store8 e 0 0))
                  (!= v now)
                  (if (u< (- p RANGES) (* 65536 16)) (store8 e 8 (if (& (- p RANGES) 8) (max v now) (min v now)))
                    (u< (- p KNOWN-BITS) (* 65536 16)) (store8 e 8 (& v now))
                    (store8 e 0 0)))
                (go (+ e 16)))))
          (undo mark)
          (ways (load8 way 0)))))
    (rec go (e start)
      (if (< e end)
        (let (p (load8 e 0))
          (if (or (u< (- p RANGES) (* 65536 16)) (u< (- p KNOWN-BITS) (* 65536 16)) (u< (- p MADE) (* 65536 32)) (u< (- p EQUAL) EQUAL-BYTES)) (note! p (load8 e 8))
              (and p (alive-cell? p) (>= p (entry (load8 ENTRY-COUNT 0)))) (remember (load8 (- e 64) 8) (load8 (- e 48) 8) (load8 (- e 32) 8) (- (load8 (- e 16) 8) 1)))
          (go (+ e 16)))))))
(def (knows-again way)
  (let (p (+ way WAY) end (+ p (<< (load8 way 8) 4)))
    (rec go (p p) (if (< p end) (do (note! (load8 p 0) (load8 p 8)) (go (+ p 16)))))))
;; The same register from all, a form that all have, or a new register in what all lie in.
(closed (landed-item e cell)
  (let (x (load8 e 56))
    (rec go (v (load8 e 48) none 0 kinds 1 effect NO-EFFECT one -1 what NOT-SEEN lo HIGHEST hi LOWEST plo HIGHEST phi LOWEST kz -1 ko -1)
      (if v
        (let (r (load8 v 8) vl (load8 v 16) vh (load8 v 24) n (load8 v 32)
              bare (if (and (load8 ONE-NUMBER 0) n (!= (kind (- n 1)) (kind (load8 e 24)))) (lo (- (as-fraction-too n) 1)) 0))
          (go (load8 v 0)
              (or none (= r 0))
              (and kinds (load8 v 32) 1)
              (if (and r (formed (- r 1))) (effects effect (effect-of (made-b (- r 1)))) effect)
              (if (or (!= vl vh) (not one)) 0 (or (= vl 0) (= vl one)) one (= one -1) vl 0)
              (what-both what (load8 v 56))
              (min lo vl) (max hi vh)
              (min plo (if bare bare (load8 v 40))) (max phi (if bare bare (load8 v 48)))
              (if r (& kz (known-zeros (- r 1))) 0)
              (if r (& ko (known-ones (- r 1))) 0)))
        (if none (note! cell 0)
          x (note! cell x)
          kinds (note! cell (+ (as-form (load8 e 32) (ranged! (load8 e 24) plo phi)) 1))
          (do (end-facts effect 0 0 0)
              (if (> one 0) (made! (load8 e 16) ONE-OR-NIL one 0))
              (bits! (load8 e 16) kz ko)
              (note! cell (+ (being! (ranged! (load8 e 16) lo hi) what) 1))))))))
;; 1 + the register that is right on every way: it brings that one, or a number that is all this register can be there. 0: none.
(closed (right-on-all g e)
  (let (x (rec go (v (load8 e 48) best -1)
            (if v
              (let (r (load8 v 8))
                (if (or (= r 0) (= best 0)) 0
                  (go (load8 v 0) (if (or (= best -1) (= best r) (known (- best 1))) r (known (- r 1)) best 0))))
              best)))
    (if (= x 0) 0
      (rec go (way (load8 g 8) v (load8 e 48))
        (if (not way) x
          (let (here (on-way? way v) a (if here v (load8 e 56)))
            (if (or (= (load8 a 8) x) (and (!= (kind (- x 1)) NUM) (= (load8 a 16) (load8 a 24)) (known-there way (range-at (- x 1)) (load8 a 16)))) (go (load8 way 0) (if here (load8 v 0) v)) 0)))))))
;; Only a way that has learned it knows it: the register may be made on another one.
(def (known-there way at n)
  (let (l (way-note way at) h (way-note way (+ at 8)))
    (and (or l h) (= (if l (load8 l 0) (load8 at 0)) n) (= (if h (load8 h 0) (load8 at 8)) n))))
(def (way-note way at) (rec go (i 0) (if (= i (load8 way 8)) 0 (= (load8 (+ way WAY (* 16 i)) 0) at) (+ way (+ WAY 8) (* 16 i)) (go (+ i 1)))))
(def (still-dead way n)
  (rec go (i 0)
    (if (< i (load8 way 8))
      (let (at (load8 (+ way WAY (* 16 i)) 0) v (load8 (+ way (+ WAY 8) (* 16 i)) 0))
        (if (= at FLOOR) (note! FLOOR (max (load8 FLOOR 0) (min v n)))
          (and (= v 0) (u< (- at ENTRIES) (<< n 6)) (= (& (- at ENTRIES) 63) 0)) (note! at 0))
        (go (+ i 1))))))

(def K-INT 13)     ; the kind of an object that holds a whole number too long for a word: form int-val makes it
;; What is known of the object, whichever of two values it is; -1: no object at all.
;; What is no object stands below 0: nothing seen yet, nil, any other plain value; and what form g has made, or that or nil.
(def NOT-SEEN -1) (def NIL -2) (def PLAIN-VALUE -3)
;; MIXED-FORM: one that some form has made, and a fraction may be among them. SOME-FORM: so that only whole numbers that grow too long would be fractions.
(def MIXED-FORM -8) (def SOME-FORM -10) (def NO-OBJECT -5)     ; any of these
(def (fractional? s) (let (s (& s -2) g (certain s)) (if g (= (plain-kind g) NUM) (= s MIXED-FORM))))
;; A fraction that was worked out from whole numbers alone, without a division.
(def (from-whole? n deep)
  (and (= (kind n) NUM)
       (case (made-op n) 48 1 42 (from-both? n deep) 40 (from-both? n deep) 41 (from-both? n deep) 0)))
(def (from-both? n deep) (and deep (from-whole? (made-a n) (- deep 1)) (from-whole? (made-b n) (- deep 1))))
(def (of-form g) (- SOME-FORM (* 2 (- g (- FIRST-OWN 1)))))   ; counted from the first function, so that it is a short number
(def (kept-what s) (if (u< (+ s 3) 3) 0 s))
;; What a finished function gives; what it gives when its first argument is KIND.
;; An entry can be a copy with narrower facts. Only forms in the function table have a number.
(def (what-given f)
  (let (notes (fn-notes f) at (- f (fn 0)))
    (if (and (& notes FORM) (u< at (* (made) FN))) (of-form (/ at FN)) (- 0 (>>> (<< notes 32) 48)))))
(def (what-born f kind) (if (and (& (fn-notes f) MAKES) (known kind)) (lo kind) (what-given f)))
(def (number-form? s) (< s NO-OBJECT))
(def (what-both a b) (if (or (= a b) (= b NOT-SEEN)) a (= a NOT-SEEN) b (one-of-two (whole-what a b) (whole-what b a))))
;; Beside another number, an object that holds one is only how a whole number is kept.
(def (whole-what a b) (if (and (= a K-INT) (number-form? b)) SOME-FORM a))
(def (one-of-two a b)
  (if (= a b) a
    (>= b 0) (if (< a 0) (one-of-two b a) (objects-both a b))
    ;; A number that an object holds stands beside other numbers as one of them, so that it may be nil is said at once.
    (and (= a K-INT) (not (kept-what b))) (if (= b NIL) (| SOME-FORM 1) 0)
    (>= a 0) (if (or (not (kept-what b)) (= (| b 1) (| NO-OBJECT 1))) a (objects-both a b))
    (= b NIL) (one-of-two b a)
    (kept-what b) (if (or (= a NIL) (= (| a 1) (| b 1))) (| b 1) (and (< a NO-OBJECT) (< b NO-OBJECT)) (| (if (or (fractional? a) (fractional? b)) MIXED-FORM SOME-FORM) (& (| a b) 1)) NO-OBJECT)
    (kept-what a) NO-OBJECT PLAIN-VALUE))
(def (objects-both a b) (if (load8 EITHER 0) (call (load8 EITHER 0) a b) (< b 0) 0 (= (& a 255) (& b 255)) (& a 255) 0))
(def (seen-what x)
  (if (load8 PLAIN-WORDS 0) 0 (formed x) (if (from-whole? (made-a x) 4) SOME-FORM (of-form (made-b x)))
    (known x)
      (if (or (= (lo x) 0) (= (lo x) BELOW-TAG)) NIL
        (and (> (lo x) 0) (<= (lo x) LAST-OBJECT))
          (if (and (= (what-of x) 0) (= (kind x) VAL) (frozen (lo x)))
            (if (load8 WHOSE-NAME 0) (call (load8 WHOSE-NAME 0) (val (lo x))) (load1 (pointer (lo x)) 0))
            (what-of x))
        ;; A tagged constant may name an object too. Keep it when return paths meet.
        (and (= (kind x) VAL) (> (being x) 0)) (being x)
        (let (g (if (= (kind x) VAL) (form-in (form-table) x) 0)) (if (> g 0) (of-form g) PLAIN-VALUE)))
    (and (= (being x) 0) (or (< (hi x) 1) (> (lo x) BELOW-TAG))) PLAIN-VALUE
    (what-of x)))
;; It holds an object that is known, or 0: no number.
(def (object? x) (and (> (being x) 0) (>= (lo x) 0) (<= (hi x) BELOW-TAG)))
;; TARGETS: where a value goes that a way ends with. The first word says which:
;;   0 the function returns it. JOIN: join 8, where mix keeps it 8, the frames of who asks 8.
;;   TEST: it is only asked whether it is 0, so each way goes on where its answer leads and keeps what it knows:
;;   join if so 8, join if not 8, the frames of who asks 8, row of the `if` 8, turned 8, outer goal 8, act 8, register 8, its row 8,
;;   + 1 the constant that the value is compared with, if it isn't asked whether it is 0 8, what comes behind 8.
;;   APART: the answer, 0 or 1, is in a register too, and each way goes on with its own up to the end of that `if`.
;;   CARRIED: the same for any value: the way that has one goes on with it and what is known of it.
;;   EACH-ON: each way walks by itself all that comes behind the call: act 8, cell of the result 8, the frames of who asks 8, row 8, up to which 8, what
;;   comes behind that 8, loops 8, outer goal 8, limit 8.
(def JOIN 1)
(def TEST 2) (def APART 3) (def CARRIED 4) (def EACH-ON 5)
(def (ahead-of t c next to end)
  (let (g (space 80))
    (store8 g 0 EACH-ON) (store8 g 8 t) (store8 g 16 c) (store8 g 24 (load8 HELD 0)) (store8 g 32 next) (store8 g 40 to) (store8 g 48 end)
    (store8 g 56 (load8 LOOPS 0)) (store8 g 64 (load8 GOAL 0)) (store8 g 72 (load8 LIMIT 0)) g))
(room ASTRAY 8)           ; + 1 the value of no known form that a way brought on (`astray?`)
(def (goes-ahead g x)
  (let (loops (load8 LOOPS 0) goal (load8 GOAL 0) limit (load8 LIMIT 0))
    (store8 LOOPS 0 (load8 g 56)) (store8 GOAL 0 (load8 g 64)) (store8 LIMIT 0 (load8 g 72))
    (if (not (or (formed x) (known x))) (do (note! ASTRAY (+ x 1)) (note! (+ (load8 g 8) 48) 2)))
    (walk (load8 g 8) (load8 g 32) (load8 g 40) (load8 g 48))
    (store8 LOOPS 0 loops) (store8 GOAL 0 goal) (store8 LIMIT 0 limit)))
(def (deliver g x)
  (if (load8 g 0) (note! HELD (load8 g 24)))   ; the frames of those who are left are gone
  (case (load8 g 0)
    JOIN (do (note! (load8 g 16) (+ x 1)) (arrive (load8 g 8)))
    EACH-ON (do (note! (load8 g 16) (+ x 1)) (goes-ahead g x))
    (TEST APART CARRIED) (do (if (= (load8 g 0) CARRIED) (note! (load8 g 64) (+ x 1))) (ask g (if (load8 g 80) (make 36 (written-as x INT) (int-const (- (load8 g 80) 1))) (made-by-form? x) (int-const 1) (tested x)) 0))
    (let (w (written-as x VAL)) (do (put 8 0 w 0) (learn! RESULT-WHAT (what-both (load8 RESULT-WHAT 0) (seen-what x))) (learn! RESULT-LO (min (load8 RESULT-LO 0) (lo w))) (learn! RESULT-HI (max (load8 RESULT-HI 0) (hi w))))))
  0)
(def (ask g x turned)
  (if (answer-of x) (answer g (!= (> (answer-of x) 0) turned))
    (negated? x) (ask g (tested (made-a x)) (not turned))
    (let (q (put-question x))
      (learn x 1)
      (answer g (not turned))
      (otherwise q)
      (answer g turned)
      (ways-met q))))
(def (answer g yes)
  (if (= (load8 g 0) APART) (note! (load8 g 64) (+ (const (!= yes (load8 g 40)) INT) 1)))
  (arrive (load8 g (if (!= yes (load8 g 40)) 8 16))))

;; WHAT LIES AHEAD of a row that decides, in a few words: where a value goes, what the rows that may be passed over write, who is called there at once.
;; It is worked out here and nowhere else: by qx for each of the interpreter's rows, which quench doesn't have, and for those of a program when it is asked.
;; AT: where the words of row i stand, REFS: for each row of the function, how far from AHEAD-WORDS those of an `if` stand, or 0 if nobody keeps them.
;; A function of ours has these in place of its rows, so what reads rows gets only those of a program.
(def (ahead-words f) (fn-constants f))
(def (written-here) (+ SPACE (load8 SPACE-AT 0)))
(def (stays-here at end) (do (space (- end at)) at))
;; A list: how many 4, then a cell 2 and its kind 2 for each register that is written in rows i..stop and read after row BEHIND.
(def (one-listed at f d) (do (store2 at 0 (cell-of f d)) (store2 at 2 (kind-in f d)) (+ at 4)))
(def (behind-list l) (+ l 4 (* 4 (load4 l 0))))
;; ROUGHLY: of the function that is walked, if it is long, for each 64 rows, looking only at what they write that is read behind them: the last row that reads any of it 4,
;; and the first row behind the last one in front that wrote one of them too 4. Who asks what is written and read behind them passes over those that say nothing new.
(room ROUGHLY 8)
(def (rough-made f)
  (let (n (if (from-qx? f) 0 (>> (fn-count f) 6)) at (if (< n 4) 0 (space (* 8 n))) room (load8 SPACE-AT 0) written (if at (space (* 4 (fn-registers f))) 0))
    (store8 ROUGHLY 0 at)
    (if at
      (do
        (clear-bytes written (* 4 (fn-registers f)))
        (rec go (i 0 most 0 first 0xffffffff)
          (let (r (row-at (fn-rows f) i) d (row-d r) b (+ at (* 8 (>> i 6))) writes (and (writes (row-op r)) (!= d NONE)) stays (and writes (> (read-last f d) (| i 63)))
                had (if writes (load4 (+ written (* 4 d)) 0) 0) most (if stays (max most (read-last f d)) most) first (if stays (min first had) first))
            (if writes (store4 (+ written (* 4 d)) 0 (+ i 1)))
            (if (= (& i 63) 63) (do (store4 b 0 most) (store4 b 4 first)))
            (if (< i (- (* 64 n) 1)) (if (= (& i 63) 63) (go (+ i 1) 0 0xffffffff) (go (+ i 1) most first)))))
        (store8 SPACE-AT 0 room)))))
(def (writes-ahead at t i stop behind)
  (let (f (act-fn t) rough (if (and (load8 ROUGHLY 0) (= f (act-fn (root t)))) (load8 ROUGHLY 0) 0) start i)
    (rec go (i i p (+ at 4))
      (if (and rough (not (& i 63)) (<= (+ i 64) stop) (>= behind (+ i 63)) (let (b (+ rough (>> i 3))) (or (<= (load4 b 0) behind) (> (load4 b 4) start)))) (go (+ i 64) p)
        (< i stop)
        (let (r (source t i) d (row-d r)) (go (+ i 1) (if (and (writes (row-op r)) (!= d NONE) (> (source-last t d) behind) (first-change (cell t d))) (one-listed p f d) p)))
        (do (rec each (q (+ at 4)) (if (< q p) (do (store4 (cell-at t (load2 q 0)) 4 0) (each (+ q 4))))) (store4 at 0 (/ (- p at 4) 4)) p)))))
(def (join-all t k l) (rec go (n (load4 l 0) p (+ l 4)) (if n (do (joins k (cell-at t (load2 p 0)) (load2 p 2)) (go (- n 1) (+ p 4))))))
;; A WAY: where register d goes from row i on, if nothing else needs it. Its steps 2, how it ends 2; if it leads somewhere, its last row 4, the constant that
;; it is compared with there, + 1, or 0: 8; if that is an `if`, the words of that 4 and for each step its row 2, turned around 1, compared 1, register 4: a question
;; may already be open for one of these.
(def NO-WAY 0) (def GIVEN-BACK 2) (def ASKED 4)   ; + 1: turned around
(def WAY-STEPS 20)
(def (behind-way w) (+ w (case (& (load2 w 2) 6) NO-WAY 4 GIVEN-BACK 16 (+ WAY-STEPS (* 8 (load2 w 0))))))
(def (way-ahead at t i d refs)
  (let (f (act-fn t))
    (rec go (i i d d turned 0 against 0 p (+ at WAY-STEPS))
      (let (r (source t i) op (row-op r) w (row-d r) r2 (+ r ROW) n (+ p 8) end (do (store2 p 0 (goes-on-at f i)) (store1 p 2 turned) (store1 p 3 (!= against 0)) (store4 p 4 d) NO-WAY))
        (if (and (= op 0) (!= d NONE) (= (row-op r2) 36) (= (row-a r2) d) (= (row-b r2) w) (= (source-last t w) (+ i 1)) (= (source-last t d) (+ i 1))
                 (not (and (!= (pool-word f r) 0) (or turned against (< (pool-word f r) 0)))))
            ;; a constant that only the next row reads, which compares d with it
            (if (pool-word f r) (go (+ i 2) (row-d r2) 0 (+ (pool-word f r) 1) n) (go (+ i 2) (row-d r2) (not turned) against n))
          (and (= op 1) (!= d NONE) (= (source-last t d) i) (= (source-kind t w) (source-kind t d))) (go (+ i 1) w turned against n)
          (let (asks (and (= op 2) (= (row-a r) d)) end (if (or (= op 0) (= d NONE) (!= (source-last t d) i)) NO-WAY asks (+ ASKED turned) (= op 8) (+ GIVEN-BACK turned) NO-WAY))
            (do (store2 at 0 (/ (- n at WAY-STEPS) 8)) (store2 at 2 end) (store4 at 4 i) (store8 at 8 against) (store4 at 16 (if (and asks refs) (load4 refs (* 4 i)) 0)) (behind-way at))))))))
(def (pool-word f r) (load8 (+ (fn-constants f) (* 8 (pool-place r))) 0))
;; Row i, or the one where it goes on from there if it only ends something.
(def (goes-on-at f i) (if (= i (fn-count f)) i (let (r (row-at (fn-rows f) i)) (case (row-op r) 3 (goes-on-at f (row-place r)) 4 (goes-on-at f (+ i 1)) i))))
;; BEHIND rows i..stop: the register that they write and that alone is read there 4, its cell 2 and kind 2, all that is read there; where that
;; register goes, if it is a plain number; and what of these is still read behind the `if` that asks for it.
(def (after-ahead at t i stop refs)
  (let (f (act-fn t) d (asked-behind t i stop) a (writes-ahead (do (store4 at 0 d) (one-listed (+ at 4) f d)) t i stop stop)
        w (way-ahead a t (+ stop 1) (if (and (!= d NONE) (= (source-kind t d) INT)) d NONE) refs))
    (if (>= (load2 a 2) ASKED) (writes-ahead w t i (+ stop 1) (load4 a 4)) w)))
(def (after-all a) (+ a 8)) (def (after-way a) (behind-list (after-all a))) (def (after-rest a) (behind-way (after-way a)))
;; Of an `if`: where its other way begins - 1 2, where both end 2, who is called before anything else on one way 2, and on the other 2, what comes behind it.
(def (if-ahead at t i refs)
  (let (f (act-fn t) e (row-place (source t i)) stop (else-end f e))
    (do (store2 at 0 e) (store2 at 2 stop) (store2 at 4 (first-called f (+ i 1) e)) (store2 at 6 (first-called f (if (= e stop) e (+ e 1)) stop)) (after-ahead (if-behind at) t i stop refs))))
(def (if-behind w) (+ w 8))
(def (if-words t i at) (if at at (let (at (written-here)) (stays-here at (if-ahead at t i 0)))))
;; Of a call: what its LEADS are 8, where its result goes; if that is tested later, what comes behind what stands in front of that.
(def (call-ahead at t i refs)
  (let (f (act-fn t) l (call-leads f (source t i) i 1) next (& l 0xffff) stop (& (>> l 16) 0xffff) end (do (store8 at 0 l) (way-ahead (+ at 8) t next (>> l 32) refs)))
    (if stop (after-ahead end t next (- stop 1) refs) end)))
;; Of a loop: if it goes round 2, if none does in it 2, the cells that its first question compares 2 2 or NONE, what it writes that is read behind it, and, if it goes round, what is read in it.
(def (loop-ahead at t place to)
  (let (f (act-fn t) r (rec go (i (+ place 1)) (let (r (source t i)) (if (< (row-op r) 2) (go (+ i 1)) r))) asks (= (row-op r) 37) again (repeats f place to))
    (do (store2 at 0 again) (store2 at 2 (and again (inmost? f place to))) (store2 at 4 (if asks (cell-of f (row-a r)) NONE)) (store2 at 6 (if asks (cell-of f (row-b r)) NONE))
        (let (within (writes-ahead (+ at 8) t (+ place 1) to to)) (if again (writes-ahead within t (+ place 1) to place) (do (store4 within 0 0) (+ within 4)))))))
(def (loop-words t i to at) (if at at (let (at (written-here)) (stays-here at (loop-ahead at t i to)))))
(def (loop-behind a) (+ a 8)) (def (loop-within a) (behind-list (loop-behind a)))
;; Of a function: 1 if it calls itself last, 2 if what it calls asks a language 4, which function does what its rows say 4; what it changes 8 (EFFECTS);
;; which parameters change when it calls itself.
(def LOOPS-ITSELF 1) (def ASKS-BELOW 2)
(def (self-ahead at t)
  (let (f (act-fn t))
    (rec go (i 0 any 0 p (+ at 20))
      (if (= i (fn-count f)) (do (store8 at 0 any) (store8 at 8 0) (store4 at 16 (/ (- p at 20) 4)) p)
        (self-call? f i) (go (+ i 1) LOOPS-ITSELF (rec each (k 0 p p) (if (< k (fn-params f)) (each (+ k 1) (if (!= (row-arg (source t i) k) k) (one-listed p f k) p)) p)))
        (go (+ i 1) any p)))))
(def (self-words t) (if (from-qx? (act-fn t)) (ahead-words (act-fn t)) (let (at (written-here)) (stays-here at (self-ahead at t)))))

;; Does the way W lead to a question? 0: its register needs a value here. 1: to the target FLOWS. 2: to an `if` that asks it, and nobody has opened that question yet.
(room FLOWS 8)
(def (flow t w)
  (let (end (load2 w 2) g (load8 GOAL 0) g (if (and g (>= end ASKED) (= (load8 g 56) t)) g 0))
    (rec go (n (if g (load2 w 0) 0) p (+ w WAY-STEPS))
      (if n (if (and (= (load2 p 0) (load8 g 72)) (= (load4 p 4) (load8 g 64))) (flows-to g (load1 p 2) (if (load1 p 3) (load8 w 8) 0)) (go (- n 1) (+ p 8)))
        (case (& end 6)
          ASKED 2
          GIVEN-BACK (let (g (load8 t 16) turned (& end 1) against (load8 w 8))
            (if (= (load8 g 0) TEST) (flows-to g turned against)
              (or turned against) 0
              (do (store8 FLOWS 0 g) 1)))
          0)))))
(def (flows-to g turned against)
  (if (and (load8 g 80) (or turned against)) 0
    (do (store8 FLOWS 0 (if (or turned against) (let (h (space SPLIT)) (do (copy8 h g (/ SPLIT 8)) (if turned (store8 h 40 (not (load8 g 40)))) (if against (store8 h 80 against)) h)) g)) 1)))
;; The active question of this act.
(room GOAL 8)
;; Opens the question that way W leads to, about register d, which stands at row UNTIL. REST: what is written until there and still read behind it.
(def (question t w d until rest to end)
  (let (i (load4 w 4) words (if-words t i (if (load4 w 16) (+ (ahead-words (act-fn t)) (load4 w 16)) 0)) behind (after t (if-behind words) i (+ (load2 words 2) 1) to end) yes (join t))
    (if rest (join-all t yes rest))
    (let (no (join t))
      (if rest (join-all t no rest))
      (let (g (split-by TEST yes no behind i t d until))
        (store8 g 40 (& (load2 w 2) 1)) (store8 g 80 (load8 w 8)) (store8 g 96 (load4 words 0))
        (store8 GOAL 0 g)
        g))))
(def SPLIT 104)
(def (split-by how yes no behind i t d until)
  (let (g (space SPLIT))
    (store8 g 0 how) (store8 g 8 yes) (store8 g 16 no) (store8 g 24 (load8 HELD 0)) (store8 g 88 behind) (store8 g 32 i) (store8 g 40 0) (store8 g 48 (load8 GOAL 0))
    (store8 g 56 t) (store8 g 64 d) (store8 g 72 until) (store8 g 80 0)
    (store8 yes 88 no) (store8 no 88 yes)
    g))
;; A value that is 0 or 1 and is told on or stored before it is tested, in rows next..: where what follows that test begins, or 0.
;; Such a call gets a way for 0 and one for 1, and each of them decides the test by itself.
(def (tested-later (f place) next first)
  (rec go (i next d first stop 0)
    (if (= i (fn-count f)) 0
      (let (r (row-at (fn-rows f) i) op (row-op r) g (callee r))
        (if (= op 2) (let (stop (if stop stop (+ (else-end f (row-place r)) 1))) (if (!= (row-a r) d) (go (+ i 1) d stop) (>= (read-last f first) stop) 0 stop))
          (and g (& (fn-notes (fn g)) TOLD-OF)) (go (behind i r) (if (and (> (arity r) 2) (= (row-arg r 1) d)) (row-d r) d) stop)
          (or (< op 2) (u< (- op 16) (- FIRST-OWN 16))) (go (+ i 1) (if (and (= op 1) (= (row-a r) d)) (row-d r) (and (writes op) (= (row-d r) d)) NONE d) stop)
          0)))))
(def (apart how t c stop to end)
  (let (behind (after t (call-after t c stop) stop stop to end) cell (cell-at t (call-d c)) yes (join t))
    (joins yes cell (call-kind c))
    (let (no (join t))
      (joins no cell (call-kind c))
      (split-by how yes no behind (call-next c) t cell stop))))
;; All ways have answered: walks what follows each answer, then what is behind both.
(def (answered g)
  (let (t (load8 g 56) i (load8 g 32) behind (load8 g 88) until (load8 g 72))
    (store8 GOAL 0 (load8 g 48))
    ;; what is behind both comes after one of them alone only if nobody goes the other way
    (let (yes (load8 g 8) no (load8 g 16) before-it (if (and (load8 yes 16) (load8 no 16)) 0 (load8 yes 48))) (do (store8 yes 48 before-it) (store8 no 48 before-it)))
    (if (= (load8 g 0) CARRIED) (do (go-on (load8 g 16) t i until behind) (go-on (load8 g 8) t i until behind))
      (= (load8 g 0) APART) (do (go-on (load8 g 8) t i until behind) (go-on (load8 g 16) t i until behind))
      (let (e (load2 g 96) stop (load2 g 98))
        (go-on (load8 g 8) t (+ i 1) e behind)
        (go-on (load8 g 16) t (if (= e stop) e (+ e 1)) stop behind)))
    (closed-ways behind)))
(def (else-end (f place) e) (let (r (row-at (fn-rows f) e)) (if (= (row-op r) 3) (row-place r) e)))

;; What comes behind rows i..stop: 0 and a join, 1 and the target that takes register d, 2 and a question about register d, or 3 if only one way
;; leads there: 1 byte, and in the same word the row and, 4 bytes, up to which it is walked; act 8, what comes behind that 8; then, but for 3,
;; the join, target or question 8 and the register's cell 8.
;; Forward integer conditions only. A tagged value must survive the join intact.
(def (after t a from next to end)
  (let (w (after-way a) how (flow t w) flows (load8 FLOWS 0))
    (rest how (case how 0 (let (k (join-behind t from next)) (do (join-all t k (after-all a)) k)) 1 flows (question t w (load4 a 0) (load2 (+ w WAY-STEPS) 0) (after-rest a) to end)) (cell-at t (load2 a 4)) t next to end)))
(def (rest how where cell t next to end)
  (let (c (space (if (= how 3) 24 40))) (do (store8 c 0 (| how (<< next 8) (<< to 32))) (store8 c 8 t) (store8 c 16 end) (if (!= how 3) (do (store8 c 24 where) (store8 c 32 cell))) c)))
;; A way has reached what comes behind it; all ways have.
(def (ended c)
  (if c (case (load1 c 0) 0 (arrive (load8 c 24)) 3 (rested c) (deliver (load8 c 24) (in-short (load8 (load8 c 32) 0)))) 0))
(def (rested c) (walk (load8 c 8) (rest-next c) (load4 c 4) (load8 c 16)))
(def (rest-next c) (& (>> (load8 c 0) 8) 0xffffff))
(def (closed-ways c)
  (case (load1 c 0) 0 (go-on (load8 c 24) (load8 c 8) (rest-next c) (load4 c 4) (load8 c 16)) 2 (answered (load8 c 24)) 0))

;; AN ACT is one walk through a function: function 8, where its registers' values stand 8 (1 + the new register, 0 = none yet), the target of
;; its `ret`s 8, outer act 8, its loop if it calls itself last 8.
(def (act-fn t) (load8 t 0))
;; CELL-OF: which cell of an act through function F holds register R. NONE stays NONE.
(def (cell-of (f place) r) (if (u< (- r 1) (- NONE 1)) (let (k (fact-place-in (+ (fn-facts f) (* r FACT)))) (if k (- k 1) r)) r))
(def (cell-at t k) (+ (load8 t 8) (* 8 k)))
(def (cell t r) (cell-at t (cell-of (act-fn t) r)))
(def (in-cell t k) (if (= k NONE) 0 (load8 (cell-at t k) 0)))
(def (in-short v) (if v (simple (- v 1)) (int-const 0)))
(def (now-at t k) (in-short (in-cell t k)))
(def (value-of t r) (now-at t (cell-of (act-fn t) r)))
(def (put-in-cell t k new) (note! (cell-at t k) (+ new 1)))
(def (set-value t r new) (put-in-cell t (cell-of (act-fn t) r) new))
(def (kind-in (f place) r) (if (= r NONE) INT (fact-kind (+ (fn-facts f) (* r FACT)))))
(def (source t i) (row-at (fn-rows (act-fn t)) i))
(def (source-kind t r) (kind-in (act-fn t) r))
(def (read-last (f place) r) (fact-last (+ (fn-facts f) (* r FACT))))
(def (source-last t r) (read-last (act-fn t) r))
(def (function-number? n) (and (>= n FIRST-OWN) (u< n MOST-FUNCTIONS) (or (u< n (made)) (!= (int (fn-rows (fn n))) 0) (!= (fn-code (fn n)) 0))))

(room LIMIT 8)
(room TOO-MANY 8)
(room LOOPS 8)
;; Walks rows i up to `to`, then what comes behind them.
;; Up to where, and what comes behind it, stand in rooms while the rows are done that decide nothing: what qx has mixed for these has nothing to keep.
(room WALKS-TO 8) (room WALKS-END 8)
(closed (walk t i to end)
  (let (f (act-fn t))
    (store8 WALKS-TO 0 to) (store8 WALKS-END 0 end)
    (if (or (>= i to) (over-limit?)) (walk-over t i)
      (from-qx? f) (let (n (load4 (ahead-words f) 4)) (do (ensure-fn-num n) (call n t i)))
      (block (row-at (fn-rows f) i) f t i 0))))
;; Where a block of rows ends: the row that decides, and from bit 16 on how many were done before it. Counts them, and says if the way ends in front of it.
(def (block-at (r place) i (f place)) (let (at (/ (- r (fn-rows f)) ROW)) (| at (<< (- at i) 16))))
(def (at-row w) (& w 0xffff))
(rare (stops? w)
  (let (at (at-row w) seen (+ (load8 ROWS-DONE 0) (>> w 16) 1))
    (if (> seen VISIT-BUDGET) (over-budget "mix row, visits, limit\n" at seen VISIT-BUDGET))
    (store8 ROWS-DONE 0 seen)
    (or (>= at (load8 WALKS-TO 0)) (over-limit?))))
(rare (walk-over t w) (if (stops? w) (stopped w) 0))
(def (stopped w) (if (>= (at-row w) (load8 WALKS-TO 0)) (ended (load8 WALKS-END 0)) (do (store8 TOO-MANY 0 1) 0)))
(def (over-limit?) (or (load8 TOO-MANY 0) (> (load8 WORK 0) (load8 LIMIT 0)) (walked-out?)))
(given BY-PLACE 8)   ; 1: an act is opened for the places that it gets, and for no number
;; What ends a row's way, or asks where it goes on. All others do something, and then comes the next.
(def (steps-on? op) (and (< op FIRST-OWN) (or (< op 2) (= op 11) (> op 12)) (!= op 15)))
;; Mix comes to a row from elsewhere only if the one in front decides where it goes on, or says what such a one passes on; to a loop also for its next round.
(def (block-begins? (r place) (f place))
  (or (= r (fn-rows f)) (= (row-op r) 5) (let (op (row-op (- r ROW))) (or (= op 11) (not (steps-on? op))))))
(def (next-block (r place) (end place) (f place)) place
  (if (or (>= r end) (and (block-begins? r f) (!= (row-op r) 11) (not (u< (- (row-op r) 3) 2)))) r (next-block (+ r ROW) end f)))
;; What the rows from i on do, up to one that decides where it goes on, and what that decides. Nobody reads the interpreter's rows for it: qx has mixed
;; this with each of its functions, and the number of that code stands in the words.
(def (steps-within (f place) t i)
  (let (last (row-at (fn-rows f) (fn-count f)) r (next-block (fn-rows f) last f))
    (if (< r last) (blocks-between r last f t i) 0)))
;; I is known only when this runs: half of the places where it may be, and half of these, down to one.
(def (blocks-between (from place) (last place) (f place) t i)
  (let (half (next-block (row-at from (/ (+ (/ (- last from) ROW) 1) 2)) last f) at (if (< half last) half (next-block (+ from ROW) last f)))
    (if (>= at last) (block from f t (/ (- from (fn-rows f)) ROW) 1)
      (< i (/ (- at (fn-rows f)) ROW)) (blocks-between from at f t i)
      (blocks-between at last f t i))))
;; OURS: these are the interpreter's rows, which qx knows: all that is asked of them is worked out before anybody asks.
(def (block (r place) (f place) t i ours) (if (steps-at? r f) (block (+ r ROW) f (row-step r f t) i ours) (turn r f t (block-at r i f) ours)))
(def (steps-at? (r place) (f place)) (and (< r (row-at (fn-rows f) (fn-count f))) (steps-on? (row-op r))))
(def (row-step (r place) (f place) t) (if (= (row-op r) 11) t (item-step t f r (row-op r) (row-a r) (row-b r))))
(def (turn (r place) (f place) t w ours)
  (let (op (if (< r (row-at (fn-rows f) (fn-count f))) (row-op r) 4) a (cell-of f (row-a r)) at (if (and ours (!= op 4)) (words-ahead f (at-row w)) 0))
    (case op
      2 (let (e (row-place r)) (branch t w (| e (<< (else-end f e) 16) (<< a 32)) at))
      (3 4) (walk-over t w)
      8 (given-over t w a)
      (if (or (callee r) (= op 10) (= op 12))
          (let (i (at-row w) n (arity r) how (call-how f r i) g (if (= op 10) a (callee r)))
            (if (not ours) (call-read t w g how (call-leads f r i 0))
              (call-said t w g how at (args-said f r 0) (args-said f r 3) (args-said f r 6))))
        (way-ends t w op (if (= op 15) a (row-place r)) at)))))
;; WHAT A CALL'S ROWS SAY, in words. HOW: cell of the result 16, its kind 2, if that is given back at once 1, 1 a computed call and 2 one of the system 2, how many
;; arguments. LEADS: row behind it 16, where what follows a later test of the result begins 16 (ASK: not looked for yet), register of the result.
;; Each argument 19: cell 16, kind 2, and 1 if there is none.
(def ASK 0xffff)
(def (call-how (f place) (r place) i) (| (cell-of f (row-d r)) (<< (kind-in f (row-d r)) 16) (<< (last-call f i) 18) (<< (case (row-op r) 10 1 12 2 0) 19) (<< (arity r) 21)))
(def (call-leads (f place) (r place) i look) (let (next (behind i r)) (| next (<< (if look (tested-later f next (row-d r)) ASK) 16) (<< (row-d r) 32))))
;; How far from AHEAD-WORDS the words of row i stand. While qx mixes they stand in front of the rows, and in front of them for each row how far that is.
(def (words-ahead (f place) i) (load4 (pointer (- (+ (int (fn-rows f)) (* 4 i)) 8 (load8 (fn-rows f) -8) (align8 (* 4 (fn-count f))))) 0))
(def (arg-said (f place) (r place) k) (if (< k (arity r)) (let (a (row-arg r k)) (| (cell-of f a) (<< (if (= a NONE) 4 (kind-in f a)) 16))) 0))
(def (args-said (f place) (r place) k) (| (arg-said f r k) (<< (arg-said f r (+ k 1)) 19) (<< (arg-said f r (+ k 2)) 38)))
;; C, the call that is done now: HOW 8, LEADS 8, words on what lies ahead 8 or 0, and for each argument what stands in its cell 4 and its kind 4.
(room CALL-NOW 8)
(def (call-n c) (>> (load8 c 0) 21)) (def (call-d c) (& (load8 c 0) 0xffff)) (def (call-kind c) (& (load2 c 2) 3))
(def (call-last c) (& (>> (load8 c 0) 18) 1)) (def (call-op c) (& (>> (load8 c 0) 19) 3))
(def (call-next c) (load2 c 8)) (def (call-reg c) (load4 c 12))
(def (call-stop t c) (let (stop (load2 c 10)) (if (= stop ASK) (tested-later (act-fn t) (call-next c) (call-reg c)) stop)))
;; Where the result goes, and what comes behind its test, which ends in front of row STOP.
(def (call-way t c)
  (if (load8 c 16) (+ (load8 c 16) 8) (let (at (written-here)) (stays-here at (way-ahead at t (call-next c) (call-reg c) 0)))))
(def (call-after t c stop)
  (if (load8 c 16) (behind-way (+ (load8 c 16) 8)) (let (at (written-here)) (stays-here at (after-ahead at t (call-next c) (- stop 1) 0)))))
(def (given-at c k) (+ c 24 (* 8 k)))
(def (given-in c k) (in-short (load4 (given-at c k) 0)))
(def (argument t i n) (given-in (load8 CALL-NOW 0) n))
(def (call-opens how leads at) (let (c (space (+ 24 (* 8 (>> how 21))))) (do (store8 c 0 how) (store8 c 8 leads) (store8 c 16 at) (store8 CALL-NOW 0 c) c)))
(def (takes-in t c k said)
  (rec go (k k said said m 3)
    (if (and m (< k (call-n c))) (do (store4 (given-at c k) 0 (in-cell t (& said 0xffff))) (store4 (given-at c k) 4 (& (>> said 16) 7)) (go (+ k 1) (>> said 19) (- m 1))) 0)))
(rare (call-said t w g how at a b d)
  (let (to (load8 WALKS-TO 0) end (load8 WALKS-END 0))
    (if (stops? w) (stopped w) (load8 ONLY-WORKS 0) 0 (let (at (+ (ahead-words (act-fn t)) at) c (call-opens how (load8 at 0) at)) (do (takes-in t c 0 a) (takes-in t c 3 b) (takes-in t c 6 d) (call-done t (at-row w) g c to end))))))
(rare (call-read t w g how leads)
  (let (to (load8 WALKS-TO 0) end (load8 WALKS-END 0) r (source t (at-row w)))
    (if (stops? w) (stopped w) (load8 ONLY-WORKS 0) 0
      (let (c (call-opens how leads 0)) (do (rec go (k 0) (if (< k (call-n c)) (do (takes-in t c k (args-said (act-fn t) r k)) (go (+ k 3))))) (call-done t (at-row w) g c to end))))))
(closed (call-done t i g c to end)
  (case (call-op c)
    0 (called t i g c to end)
    1 (let (f (written-as (now-at t g) INT) k (known f) g (lo f))
        (if (and k (not (function-number? g))) (wrong "call outside the function table\n"))
        (if (and (< (load8 t 40) 0) k) (ensure-fn-num g))
        (if (and (< (load8 t 40) 0) (not (and k (member? g)))) (check-target t f))
        (if k (called t i g c to end)
          (do (put-call t c 10 f) (end-facts 0 0 0 0) (walk t (call-next c) to end))))
    (do (put-call t c 12 0) (end-facts 0 0 0 0) (walk t (call-next c) to end))))
(rare (given-over t w a)
  (if (load8 ONLY-WORKS 0) (do (store8 t 16 (+ (now-at t a) 1)) 0) (stops? w) (stopped w)
    ;; Its rows may have been mixed before, so what was known in them then is said again: which object it is, and that there is one only if it never gives 0.
    (let (x (now-at t a)) (let (s (what-born (act-fn t) (value-of t 0))) (deliver (load8 t 16) (holding x s (and (> s 0) (or (& (fn-notes (act-fn t)) MAKES) (> (fn-lo (act-fn t)) 0)))))))))
(rare (way-ends t w op x at)
  (let (i (at-row w) to (load8 WALKS-TO 0) end (load8 WALKS-END 0))
    (if (stops? w) (stopped w)
      (case op
        5 (cycle t i (+ i 1) x (loop-words t i x (if at (+ (ahead-words (act-fn t)) at) 0)) to end)
        6 (again t (open-loop t x))
        7 (arrive (load8 (left-loop t x) 24))
        (do (put 15 0 (written-as (now-at t x) INT) 0) 0)))))
;; It is there, so its first two words can be loaded.
(def (there? x) (and (object? x) (> (lo x) 0) (<= (hi x) LAST-OBJECT)))
;; Register x holds object s, if s says one. Rows that will be mixed again say so, once where a program is bound: it moves to itself, with s behind it.
(def IS-THERE 32)       ; said with the kind, which is below it: it isn't nil
;; Who it is goes behind these as a number of TOLD-WHO, where objects are known one by one (APART-OBJ). Those that find no number are said without it.
(def WHO-FROM 64) (def MOST-WHO 1024)
(room TOLD-WHO (* 8 MOST-WHO))
(def (who-said s)
  (if (or (< s 256) (not (load8 APART-OBJ 0))) 0
    (rec go (k 1)
      (let (p (+ TOLD-WHO (* 8 k)))
        (if (= k MOST-WHO) 0
          (not (load8 p 0)) (do (store8 p 0 s) (* WHO-FROM k))
          (= (load8 p 0) s) (* WHO-FROM k) (go (+ k 1)))))))
(def (who-is b) (let (kind (& b (- IS-THERE 1)) s (load8 (+ TOLD-WHO (* 8 (/ b WHO-FROM))) 0)) (if (and kind (>= b WHO-FROM) (load8 APART-OBJ 0)) s kind)))
(def (holding x s there)
  (if (or (not s) (formed x) (known x)) x
    (let (new (and (>= (being x) 0) (or (= (& (being x) 255) 0) (and (> s 255) (= (being x) (& s 255))))))
      (do (if there (narrow x 1 LAST-OBJECT))
          (if new (being! x s))
          (if (if new (or (load8 FORMS 0) (not (load8 OPENING 0))) (and (load8 FORMS 0) (not (load8 BOUND 0)))) (said x))
          x))))
(def (said x) (if (& (max (being x) 0) 255) (put 1 x x (+ (& (being x) 255) (if (there? x) IS-THERE 0) (who-said (being x)))) 0))
;; It has become known which one x is: the rows say that too.
(def (told! x s) (if (!= (being x) s) (do (being! x s) (if (and (load8 FORMS 0) (> s 255) (not (known x)) (not (formed x))) (said x)))))
;; What a row does, once it is known which cells it reads and writes: all in one word, W: operation 8, kind of the result 2, if the element is distinct 1,
;; and from bit 16 on 16 each: cell that is written or stored, first cell, and the second one or what else the row says. Each gives the act back, so that one
;; that follows another needs nothing kept beside it.
(def (w-cell w at) (& (>> w at) 0xffff)) (def (w-now t w at) (now-at t (w-cell w at))) (def (w-kind w) (& (>> w 8) 3))
(def (w-gives t w x) (put-in-cell t (w-cell w 16) x) t)
(rare (const-step t w v) (w-gives t w (const v (w-kind w))))
(rare (move-step t w) (w-gives t w (let (b (>> w 48)) (holding (moved (w-now t w 32) (w-kind w)) (who-is b) (& b IS-THERE)))))
(rare (new-step t w) (let (x (moved (w-now t w 32) VAL)) (w-gives t w (if (= (made-op x) 1) (kind! x (| VAL UNUSED)) x))))
(rare (load-step t w) (w-gives t w (load-with (& w 255) (w-now t w 32) (>> w 48) (& (>> w 10) 1))))
(rare (store-step t w) (make-store (& w 255) (w-now t w 32) (>> w 48) (w-now t w 16) (& (>> w 10) 1)) t)
(def (w-op w) (| (& w 255) (& (>> w 2) 0x3f00)))   ; packed operations have numbers above 255
;; Four of five have two constants: where a program is bound, most of what the interpreter asks is known. So those are worked out first.
(rare (two-step t w)
  (let (op (w-op w) a (w-now t w 32) b (w-now t w 48))
    (w-gives t w (if (and (known a) (known b) (gives? op (lo a) (lo b))) (const (calc op (lo a) (lo b)) (w-kind w)) (moved (make op a b) (w-kind w))))))
(rare (twin-step t w) (let (v (lo (w-now t w 48))) (do (narrow (w-now t w 32) (& v -2) (| v 1)) (two-step t w))))
(rare (one-step t w) (w-gives t w (moved (make (& w 255) (w-now t w 32) 0) (w-kind w))))
(def (item-step t (f place) (r place) op a b)
  (let (d (row-d r) k (kind-in f d) w (| (& op 255) (<< (& op 0x3f00) 2) (<< k 8) (<< (cell-of f d) 16)))
    (if (= op 0) (const-step t w (load8 (+ (fn-constants f) (* 8 (pool-place r))) 0))
      (let (w (| w (<< (cell-of f a) 32)) plain (| w (<< b 48)))
        (if (= op 1) (if (and (= k VAL) (or (unused? (+ (fn-facts f) (* d FACT))) (and (& (fn-notes f) MAKES) (= (kind-in f a) INT)))) (new-step t plain) (move-step t plain))
          (loads op)
            ;; The proof belongs only to this definition. A folded load leaves earlier values alone.
            (let (next (+ r ROW) distinct (and (= op O-LOADV) (load8 OPENING 0)
                  (< next (row-at (fn-rows f) (fn-count f)))
                  (= (row-op next) O-MOVE) (= (row-b next) DISTINCT-ELEMENT) (= (row-a next) d) (= (row-d next) d)))
              (load-step t (| plain (<< distinct 10))))
          (stores op) (store-step t (| plain (if (or (and (& (fn-notes f) MAKES) (>= a (fn-params f))) (unused? (+ (fn-facts f) (* a FACT)))) 1024 0)))
          (two op) (let (w (| w (<< (cell-of f b) 48))) (if (and (= op 36) (twins? (+ (fn-facts f) (* d FACT)))) (twin-step t w) (two-step t w)))
          (one op) (one-step t w)
          (few-step t (if (= op 13) (| (& w 0xffffffff) (<< a 32) (<< b 48)) (| w (<< (cell-of f b) 48)))))))))
;; The others, which are few.
(rare (few-step t w)
  (let (op (& w 255) x (if (or (= op 13) (= op 53)) 0 (w-now t w 32)))
    (if (or (= op 56) (= op 59)) (put op 0 x 0)
      (or (= op 60) (= op O-HAPPENS)) (if (known x) 0 (put op 0 (written-as x INT) 0))
      (= op 53) (w-gives t w (function-table))
      (let (new (fresh-register (w-kind w) 5))
        (if (= op 13) (do (made! new 13 (w-cell w 32) (w-cell w 48)) (ranged! new 4096 (<< 1 47)) (put op new (w-cell w 32) (w-cell w 48)))
          (= op 14) (let (x (written-as (w-now t w 48) VAL)) (put op new (w-now t w 32) x) (end-facts 0 0 0 0))
          (= op 52) (if (and (load8 t 40) (known x)) (do (if (load8 BOUND 0) (note! (+ t 40) (| LOWEST (load8 t 40)))) (local-frame new (lo x)))
                        (load8 t 40) (wrong "dynamic frame in static function\n")
                        (put op new x 0))
          (put op new 0 0))
        (w-gives t w new)))
    t))
;; The collector may move an object, so its address as a plain number is good only as long as what is known of the memory. An address is above 0 and
;; has nothing in its upper 16 bits.
(def (float-bits? x) (and (= (made-op x) 1) (= (kind (made-a x)) NUM)))
(def (boxed-float? x)
  (let (y (if (and (= (made-op x) 1) (= (kind x) VAL)) (made-a x) x))
    (and (= (made-op y) 24) (known (made-b y)) (= (lo (made-b y)) (<< 1 48)) (float-bits? (made-a y)))))
(def (movable x) (and (= (kind x) VAL) (not (boxed-float? x)) (or (and (> (hi x) 0) (<= (lo x) LAST-OBJECT)) (and (< (lo x) (<< (+ T-MANY 1) 48)) (>= (hi x) (<< T-MANY 48))))))
(def (copied x k) (let (r (made! (register k) 1 x k)) (put 1 r x 0) (if (!= k NUM) (bits! r (known-zeros x) (known-ones x))) (being! (ranged! r (lo x) (hi x)) (being x))))
;; The copy and its source agree until a collection can move either one.
(def (stable-copy? x k) (and (= (made-op x) 1) (= (kind (made-a x)) k) (not (movable x)) (not (movable (made-a x)))))
(def (moved x k)
  (if (or (= (kind x) k) (slots x)) x
    (formed x) (if (= k NUM) (written-as x k) x)
    (known x) (const (lo x) k)
    (stable-copy? x k) (made-a x)
    (movable x) (let (v (recall x 0 k)) (if v (- v 1) (let (r (copied x k)) (do (remember x 0 k r) r))))
    (let (p (equal-place 1 x k))
      (if (load8 p 0) (- (load8 p 0) 1)
        (let (r (copied x k)) (note! p (+ r 1)) r)))))

;; IF
;; Was v made by a form? Then it isn't nil.
(def (made-by-form? v) (or (formed v) (and (< (being v) PLAIN-VALUE) (= (& (being v) 1) 0))))
;; What is 0 exactly when v is: what a copy was made from, or the answer, if it is known.
(rare (tested v)
  (let (c (rec go (c (written-as v INT)) (if (= (made-op c) 1) (go (made-a c)) c)) p (equal-place 36 c (int-const 0)) none (- (load8 p 0) 1))
    (if (and (load8 p 0) (known none)) (int-const (- 1 (lo none))) c)))
;; Why question C stays open: the first value it comes from that isn't worked out from others. --blocks tells how that was made, of
;; what object it was read and where, or the WHY of it, and who ended what was known of that place.
(rare (lacked c n)
  (let (op (made-op c) a (made-a c) b (made-b c) from (and (< n 40) (or (= op 1) (one op) (two op))))
    (if (and from (not (known a))) (lacked a (+ n 1))
      (and from (two op) (not (known b))) (lacked b (+ n 1))
      (record-cost 11 op (if (or (loads op) (= op ELEMENT-LOAD) (= op READ-WORD)) (& (what-of a) 255) 0) b (ended-before a b (if (= op READ-WORD) 19 (= op ELEMENT-LOAD) O-LOADV op) (+ c 1))))))
(def (ended-before base off op v)
  (rec go (n (load8 (mem-slot base off op) 0))
    (if n (let (e (entry (- n 1)) by (load8 (nth ENDED-BY (- n 1)) 0)) (if (and (= (load8 e 8) base) (= (load8 e 16) off) (= (load8 e 24) op) (!= (load8 e 32) v) (= (>> by 32) (load8 e 32))) (& by 65535) (go (load8 e 40)))) 0)))
;; THE ONE THAT ASKS. What is known answers question C by itself: 1 yes, -1 no, 0 nobody knows. Then PUT-QUESTION makes the row that asks it, and what follows is the
;; way where C holds. OTHERWISE: here begins the other one, with what was known before. WAYS-MET: here both are over. Q: the row that waits for its place, C, the
;; trail, the space and the join that was in UNPARTED.
(def (answer-of c) (if (or (> (lo c) 0) (< (hi c) 0)) 1 (known c) -1 0))
(def (negated? c) (and (= (made-op c) 36) (known (made-b c)) (= (lo (made-b c)) 0)))
(only (put 2) put-question read-ways joined)   ; the last two: the parser
(only (put 3) otherwise other)
(def (put-question c)
  (let (q (space 40))
    (store8 q 32 (moves-on 0)) (if (load8 WITH-BLOCKS 0) (lacked c 0))
    (store8 q 0 (put 2 0 c 0)) (store8 q 8 c) (store8 q 16 (trail)) (store8 q 24 (load8 SPACE-AT 0)) q))
(def (otherwise q)
  (let (else (put 3 0 0 0))
    (place! (row (load8 q 0)) else) (store8 q 0 else)
    (undo (load8 q 16)) (store8 SPACE-AT 0 (load8 q 24)) (store8 UNPARTED 0 0) (off-example (load8 q 8) 0) (learn (load8 q 8) 0)))
(def (ways-met q) (place! (row (load8 q 0)) (put 4 0 0 0)))
;; The way where C holds leaves for YES, or the other one for NO: behind them only one is left. Those who left don't come to the joins that were open.
(rare (one-way t c yes no)
  (let (q (put-question c) was (load8 q 32))
    (if yes (goes-away t yes))
    (otherwise q)
    (if no (goes-away t no))
    (ways-met q)
    (undo (load8 q 16)) (learn c no) (store8 UNPARTED 0 (if (and was (come-to? was)) 0 was)) (moves-on (load8 UNPARTED 0))))
(rare (branch t w how at)
  (if (stops? w) (stopped w)
  (let (i (at-row w) to (load8 WALKS-TO 0) end (load8 WALKS-END 0) e (& how 0xffff) stop (& (>> how 16) 0xffff) v (now-at t (>> how 32)) c (if (or (made-by-form? v) (boxed-float? v)) (int-const 1) (tested v)))
    (if (answer-of c) (way-on t (> (answer-of c) 0) i e stop (rest 3 0 0 t (+ stop 1) to end))
      (load8 ONLY-WORKS 0) 0
      (let (at (if-words t i (if at (+ (ahead-words (act-fn t)) at) 0)) yes (goes-away-by t (load2 at 4)) no (if yes 0 (goes-away-by t (load2 at 6))))
      (if (or yes no) (do (one-way t c yes no) (way-on t no i e stop (rest 3 0 0 t (+ stop 1) to end)))
      (let (turned (negated? c)
            c (if turned (tested (made-a c)) c)
            behind (after t (if-behind at) i (+ stop 1) to end)
            q (put-question c) work (load8 WORK 0))
        (off-example c 1)
        (learn c 1)
        (way-on t (not turned) i e stop behind)
        (if (= (load8 ASKED-FORM 0) (+ v 1)) (store8 WORK 0 work))
        (otherwise q)
        (way-on t turned i e stop behind)
        (ways-met q)
        (closed-ways behind))))))))
(def (way-on t yes i e stop behind) (if yes (walk t (+ i 1) e behind) (walk t (if (= e stop) e (+ e 1)) stop behind)))
;; The register that rows i..end write and that alone is read behind them, or NONE.
(def (asked-behind t i end)
  (rec go (k i d NONE)
    (if (= k end) d
      (let (r (source t k) w (row-d r))
        (if (or (not (writes (row-op r))) (= w NONE) (= w d) (<= (source-last t w) end)) (go (+ k 1) d)
          (= d NONE) (go (+ k 1) w)
          NONE)))))
;; LOOPS: a function calls itself last, or a `loop` row, which is the same in place. Its values start with what they are outside and a guess: they
;; stay in the range that the guess says. If a round breaks it, the walk starts again with a wider one.
;; Place 8, act 8, new row 8, join of those who leave 8, values 8, outer loop 8, broken 8, entries 8, floor 8, dead entries 128, frames 8, what it believes of their slots 8,
;; the general loop it is in 8, from 8, to 8, entry values 8, index + 1 (0 none, -1 disproved) 8, limit 8, read count 8, four control words and MOST-READS words. Then for each value:
;; where mix keeps it 8, register 8, lo 8, hi 8, kind 8, what object it is 8, steady 8.
;; Each read records the object index << 32, place << 8 and operation.
;; Why a round has to be walked again (at 48): 1 a slot changes, which its record keeps, and what only this visit knows. With tighter bounds the whole loop
;; begins anew: what wide ones cost it, words of memory that no longer stood there or went round, stays.
(def OPEN-HERE 2)
(def BOUNDS-ANEW 4)
(def MOST-READS 8)
(def LOOP-WORDS 304)
(def ROUNDS-KNOWN 312)       ; 0 nobody looked, 1 it goes by steps, as guessed, -1 it doesn't
(def READS-AT 320)
(def ANCHORED (+ READS-AT (* 8 MOST-READS)))     ; a bit for each read whose object no round has changed: a way that lost the word loads it again
(def HEAD-TRAIL (+ ANCHORED 8))     ; how long the trail was where its rounds begin
(def LOOP-HEAD (+ HEAD-TRAIL 8))
(def (round-read l i) (+ l READS-AT (* 8 i)))
(def BEFORE-REGS 296)
(def WERE-THERE 288)     ; how many entries there were in front of it: only what one of these holds may go round, the others are made anew in each round
;; ONE THAT KNOWS MORE isn't walked in rounds that will be walked again: what it does is part of what the general one may do. Once the guesses of a
;; loop and of all around it have held without it, its word SETTLED says so, and those that were SKIPPED in it are walked too.
(def SETTLED 280)
(room SKIPPED 8)
(def (skipped t g) (store8 SKIPPED 0 1))
(def (settled-around) (let (l (load8 LOOPS 0)) (if l (load8 l SETTLED) 1)))
(def HOLDS-LOOPS 272)     ; then none go round: a loop within is walked once more for each of its own rounds, and that would add up
;; WHAT GOES ROUND IN MEMORY. A round begins with an object that is a value of the loop and loads a word of it, though the round before knew that word.
;; Then the word is a value of the loop too, whose cell says which one instead: a round that doesn't know it loads it at its end.
(def (item-now l p)
  (let (c (load8 p 0))
    (if (& c 1)
      (let (idx (>> c 32))
        (if (>= idx 0x10000) (word-of (- idx 0x10000) c 0)
          (let (cell (load8 (loop-item l idx) 0)) (word-of (written-as (now-in cell) VAL) c cell))))
      (now-in (pointer c)))))
(def (real-loop) (rec go (l (load8 LOOPS 0)) (if (and l (< (load8 l 264) 0)) (go (load8 l 40)) l)))
(def (at-loop-head? l)
  (let (head (load8 l 16) start (+ head 1) end (rows))
    (and (= (row-op (row head)) 5) (<= (- end start) 16)
         (rec go (k start)
           (or (= k end)
               (let (r (row k) op (row-op r))
                 (and (!= op 2) (!= op 5) (!= op 9) (!= op 10) (!= op 12) (!= op 14) (!= op 15) (not (callee r)) (go (+ k 1)))))))))
(rare (record-round l c)
  (let (n (load8 l 264))
    (if (not (rec has (k 0) (and (< k n) (or (= (load8 (round-read l k) 0) c) (has (+ k 1))))))
      (do (store8 (round-read l n) 0 c) (store8 l 264 (+ n 1))))))
;; Nothing was learned of what object x is since the loop's rounds began: so it can be read in front of them.
(rare (known-at-head? l x)
  (let (end (trail))
    (rec go (i (load8 l HEAD-TRAIL))
      (or (>= i end)
          (let (p (load8 (+ TRAIL (<< i 4)) 0)) (and (!= p (int (range-at x))) (!= p (int (+ (made-entry x) 24))) (go (+ i 1))))))))
(def (read-round x off op)
  (let (l (real-loop))
    (if (and l (not (load8 l HOLDS-LOOPS)) (u< off 96) (>= op 16) (= (kind x) VAL) (there? x) (< (load8 l 264) MOST-READS))
      (rec go (i 0)
        (if (< i (load8 l 32))
          (if (and (= (load8 (loop-item l i) 8) x) (not (& (load8 (loop-item l i) 0) 1)))
            (record-round l (| (<< i 32) (<< off 8) (<< op 1) 1))
            (go (+ i 1)))
          ;; What no round changes is worth another walk when unhurried, when the loop is small, or when it runs already and was seen to go on: then no whole function is mixed.
          (if (and (< x (load8 l BEFORE-REGS)) (or (at-loop-head? l) (and (load8 BOUND 0) (known-at-head? l x))))
            (record-round l (| (<< (+ x 0x10000) 32) (<< off 8) (<< op 1) 1))))))))
;; A value that no round has changed is the one from before the loop: then every way knows whose word it is.
(def (read-of-same l i)
  (let (at (round-read l i) c (load8 at 0) p (loop-item l (>> c 32)))
    (if (and (< (>> c 32) 0x10000) (load8 p 48)) (do (store8 at 0 (| (<< (+ (load8 p 8) 0x10000) 32) (& c 0xffffffff))) (store8 l ANCHORED (| (load8 l ANCHORED) (<< 1 i)))))
    (load8 at 0)))
(def (reads-carried l)
  (rec go (i 0)
    (if (and (< i (load8 l 264)) (not (load8 l HOLDS-LOOPS)))
      (let (c (read-of-same l i) op (& (>> c 1) 127) idx (>> c 32)
            x (if (>= idx 0x10000) (- idx 0x10000) (written-as (now-in (load8 (loop-item l idx) 0)) VAL)))
        (if (and (or (< idx 0x10000) (<= (- (rows) (load8 l 16)) (round-limit)) (and (load8 BOUND 0) (!= (act-fn (root (load8 l 8))) (fn (load8 RUNS-BOUND 0)))))
                 (recall (base-of x) (+ (added-of x) (& (>> c 8) 0xffffff)) op)
                 (not (rec has (k 0) (and (< k (load8 l 32)) (or (= (load8 (loop-item l k) 0) c) (has (+ k 1)))))))
          (let (n (load8 l 32) p (loop-item l n))
            (do (clear-bytes p ROUND-ITEM) (store8 p 0 c) (store8 p 16 (if (<= op 18) 0 LOWEST)) (store8 p 24 (narrower op)) (store8 p 32 (result op)) (store8 p 40 NOT-SEEN)
                (store8 l 32 (+ n 1)) (store8 l 48 (| (load8 l 48) OPEN-HERE)))))
        (go (+ i 1))))))
;; STEADY 8, behind these: no round has changed it yet, so it is the one from before the loop.
(def ROUND-ITEM 72)
(def STEP-OF 56)          ; what each round adds to it, if the loop counts
(def STARTS-AS 64)
(def (loop-item l i) (+ l LOOP-HEAD (* ROUND-ITEM i)))
(def (open-loop t place) (rec go (l (load8 LOOPS 0)) (if (and (= (load8 l 0) place) (= (load8 l 8) t)) l (go (load8 l 40)))))
(def (left-loop t end) (rec go (l (load8 LOOPS 0)) (if (and (= (load8 l 8) t) (>= (load8 l 0) 0) (= (load8 l 232) end)) l (go (load8 l 40)))))
(def (loop-value l c k)
  (let (n (load8 l 32) p (do (space ROUND-ITEM) (loop-item l n)) x (- (load4 c 0) 1) open (load8 OPENING 0))
    (store8 p 48 (and (= (kind x) VAL) (= k VAL) (not (formed x)) (not (known x))))
    (store8 p 0 c) (store8 p 32 k) (store8 p STEP-OF 0) (store8 p STARTS-AS x)
    (store8 p 16 (if (and open (!= k VAL)) LOWEST (lo x)))
    ;; First try the known value itself. A different back edge widens it again.
    (store8 p 24 (if (and (not open) (known x)) (hi x) (and (= k VAL) (= (tag (lo x)) (tag (hi x)))) (up-to (hi x)) HIGHEST))
    (store8 l 32 (+ n 1))))
(def (loop-register l c k)
  (if (and (load4 c 0) (first-change c)) (loop-value l c k)))
(def BELOW-TAG (- (<< 1 48) 1))
;; The highest word of no tag names no object: a language may have its own use for it.
(def LAST-OBJECT (- BELOW-TAG 1))
(def (up-to h) (if (u< h LAST-OBJECT) LAST-OBJECT (= h LAST-OBJECT) h (| h BELOW-TAG)))
(def (tag v) (& v (^ BELOW-TAG -1)))
(def (cycle t place from to at until end) (looped t place from to until end 0 at))
(def (known-loop t g) (looped t (load8 g 0) (load8 g 224) (load8 g 232) 0 0 g (load8 g LOOP-WORDS)))
;; ALL ROUNDS AT ONCE. A loop of a bound program that is known to end after a few rounds is walked round by round, and no loop is left: what its
;; counter reaches is a constant in each. It stays a loop where there would be too many rounds or too much work.
;; While the program waits only a loop of our own is, whose first row asks something that is known.
(def (counts-known? t at) (and (!= (load2 at 4) NONE) (or (known (now-at t (load2 at 4))) (known (now-at t (load2 at 6))))))
(def UNROLLED-ROUNDS 10)
;; What reads the terms of a rule is static: its loops go on as long as there are terms.
(def TERMS HIGHEST)
(def (reads-terms? t) (= (load8 t 40) TERMS))
(def ALL-ROUNDS -2)
(def ROUNDS-LIMIT 256)           ; of ALL-ROUNDS: what its surroundings have left
(def BEFORE-ROUNDS BEFORE-REGS)  ; ALL-ROUNDS has no loop registers. real-loop skips it.
(def (all-rounds t place from to until end at)
  ;; One that fails is remembered with the room that it had, in powers of two: what was too much for the rest that a loop around it had left may fit elsewhere. Registers are room too, but of their own: a loop
  ;; takes many more of them than it leaves work. Where they end nothing is opened, so what fails there says nothing about a place that has enough.
  (let (most (if (and (load8 t 40) (load8 WITNESS 0)) MOST-LOOP-ROWS MOST-ROUND) room (min (- (load8 LIMIT 0) (load8 WORK 0)) most) registers (- MOST-INLINE-REGISTERS (load8 REGISTERS 0))
        key (call-key t (+ place 1) (+ (bits-of (max room 0)) (<< (bits-of (max registers 0)) 5))))
    (and (has-room t) (!= (load8 (closed-at key) 0) key) (rounds-from t place to until end key most at))))
(closed (rounds-from t place to until end key most at)
  (let (room (load8 SPACE-AT 0) l (space LOOP-HEAD) outer (load8 LOOPS 0) unparted (moves-on 0) k (join t) mark (trail) learned (load8 SAID-AT 0) before (rows) work (load8 WORK 0) registers (load8 REGISTERS 0)
        pool (load8 POOL-COUNT 0) arrived (load8 ARRIVED-AT 0) limit (load8 LIMIT 0) beliefs (load8 BELIEFS 0) belief-at (load8 BELIEF-AT 0) goal (load8 GOAL 0))
    (clear-bytes l LOOP-HEAD)
    (store8 l 0 place) (store8 l 8 t) (store8 l 24 k) (store8 l 40 outer) (store8 l 224 (+ place 1)) (store8 l 232 to) (store8 l 264 ALL-ROUNDS) (store8 l SETTLED (settled-around))
    (store8 l BEFORE-ROUNDS before)
    (store8 l LOOP-WORDS at) (join-all t k (loop-behind at))
    (store8 l ROUNDS-LIMIT limit) (store8 LIMIT 0 (if (reads-terms? t) limit (min limit (+ work most))))
    (store8 LOOPS 0 l)
    (next-round t l)
    (store8 LIMIT 0 limit) (store8 LOOPS 0 outer)
    (if (load8 TOO-MANY 0)
        (do (store8 TOO-MANY 0 0) (store8 (closed-at key) 0 key) (rewind arrived mark before work registers pool) (undo-in SAID SAID-AT learned) (store8 SPACE-AT 0 room)
            (store8 BELIEFS 0 beliefs) (store8 BELIEF-AT 0 belief-at) (store8 GOAL 0 goal) (store8 UNPARTED 0 unparted) (moves-on unparted) 0)
      (do (go-on k t (+ to 1) until end) 1))))
(def (next-round t l)
  (let (n (+ (load8 l 240) 1) from (load8 l 224) to (load8 l 232) k (join t))
    (store8 l 240 n) (store8 l 16 k)
    (join-all t k (loop-within (load8 l LOOP-WORDS)))   ; the next round reads it
    (if (and (load8 BOUND 0) (> n 1) (= (rows) (load8 l BEFORE-ROUNDS))) (store8 LIMIT 0 (min (load8 l ROUNDS-LIMIT) (+ (load8 WORK 0) MOST-LOOP-ROWS))))   ; nothing is left of it so far: each round has room of its own
    (walk t from to (rest 0 (load8 l 24) 0 t 0 0 0))
    (if (load8 TOO-MANY 0) 0
      ;; All that a round saves is its counter: beside more than MOST-ROUND-ROWS rows that is nothing, and each would be there as often as there are rounds.
      (and (load8 k 16) (not (reads-terms? t)) (or (and (>= n UNROLLED-ROUNDS) (or (not (load8 BOUND 0)) (> (rows) (load8 l BEFORE-ROUNDS))))      ; rounds that leave nothing are only work for mix
                           (> (- (rows) (load8 l BEFORE-ROUNDS)) (* n MOST-ROUND-ROWS))))
        (do (store8 TOO-MANY 0 1) 0)
      (go-on k t (load8 l 0) (+ to 1) 0))))
;; THE FIRST ROUND BY ITSELF. What it finds out and no round changes is known when the loop begins: what a value is, where its words lie, how many there are.
;; That goes for loops that hold no other one, and not again within such a round. BEGUN: the row of the one that begins now, + 1.
(room BEGUN 8)
(def (inmost? f place to) (rec go (i (+ place 1)) (or (>= i to) (let (r (row-at (fn-rows f) i)) (and (or (!= (row-op r) 6) (<= (row-place r) place)) (go (+ i 1)))))))
(def (by-itself? place at)
  (and (!= (load8 BEGUN 0) (+ place 1)) (rec go (l (load8 LOOPS 0)) (or (not l) (and (!= (load8 l 264) ALL-ROUNDS) (go (load8 l 40))))) (load2 at 2)))
(def (first-round t place from to until end at)
  (let (l (space LOOP-HEAD) k (do (clear-bytes l LOOP-HEAD) (join t)) behind (do (join-all t k (loop-behind at)) (rest 0 k 0 t 0 0 0)) next (join t) outer (load8 LOOPS 0))
    (store8 l 0 place) (store8 l 8 t) (store8 l 16 next) (store8 l 24 k) (store8 l 40 outer) (store8 l 232 to) (store8 l 264 ALL-ROUNDS) (store8 l SETTLED (settled-around))
    (join-all t next (loop-within at))
    (store8 LOOPS 0 l) (walk t from to behind) (store8 LOOPS 0 outer)
    (store8 BEGUN 0 (+ place 1)) (go-on next t place (+ to 1) behind) (store8 BEGUN 0 0)
    (go-on k t (+ to 1) until end)))
(closed (looped t place from to until end g at)
  (if (and (>= place 0) (not (load2 at 0)))
    (let (l (space LOOP-HEAD) k (join-behind t from to) next (+ to 1))
      (store8 l 248 0) (store8 l 264 -1) (store8 l SETTLED (settled-around)) (store8 l 0 place) (store8 l 8 t) (store8 l 16 0) (store8 l 24 k) (store8 l 208 0) (store8 l 40 (load8 LOOPS 0)) (store8 l 232 to) (store8 LOOPS 0 l)
      (join-all t k (loop-behind at))
      (walk t from to (rest 0 k 0 t next until end))
      (store8 LOOPS 0 (load8 l 40))
      (go-on k t next until end))
    (let (l (load8 LOOPS 0)) (and l (= (load8 l 264) ALL-ROUNDS) (= (load8 l 0) place) (= (load8 l 8) t))) (next-round t (load8 LOOPS 0))
    ;; A fact walk has no code to unroll. Join the rounds once here.
    (and (not g) (>= place 0) (or (reads-terms? t) (> (round-limit) MOST-ROUND) (and (not (load8 t 40)) (load8 BOUND 0) (counts-known? t at))) (not (load8 PROVING 0)) (all-rounds t place from to until end at)) 0
    (and (not g) (>= place 0) (load8 WITNESS 0) (not (load8 t 40)) (has-room t) (by-itself? place at)) (first-round t place from to until end at)
    (let (around-it (settled-around) was (load8 SKIPPED 0) held (load8 BELIEF-AT 0) beliefs (believed (if (load8 t 40) (+ (pointer (lo (value-of t 0))) (if g 1 0) (rec go (l (load8 LOOPS 0)) (if (not l) 0 (and (load8 l 208) (load8 l 216)) 2 (go (load8 l 40))))) 0)) l (space LOOP-HEAD) outer (load8 LOOPS 0) before-it (moves-on 0) mark (trail) learned (load8 SAID-AT 0) before (rows) work (load8 WORK 0) registers (load8 REGISTERS 0) pool (load8 POOL-COUNT 0) arrived (load8 ARRIVED-AT 0))
      (store8 l 248 0) (store8 l 264 0) (store8 l ANCHORED 0) (store8 l BEFORE-REGS registers) (store8 l SETTLED (if (= (load8 BELIEF-AT 0) held) around-it 0)) (store8 l HOLDS-LOOPS 0) (if (real-loop) (store8 (real-loop) HOLDS-LOOPS 1)) (store8 l 256 (- (load8 LAST-LIMIT 0) 1))
      (store8 l 0 place) (store8 l 8 t) (store8 l 32 0) (store8 l 40 outer)
      (clear-bytes (+ l 48) (* 19 8)) (store8 l ROUNDS-KNOWN 0)
      (store8 l 200 (load8 HELD 0)) (store8 l 208 beliefs) (store8 l 216 g) (store8 l 224 from) (store8 l 232 to) (store8 l LOOP-WORDS at)
      (if (< place 0) (store8 t 32 l))
      (let (list (if (< place 0) (+ at 16) (loop-within at))) (rec go (i 0) (if (< i (load4 list 0)) (let (p (+ list 4 (* 4 i))) (do (loop-register l (cell-at t (load2 p 0)) (load2 p 2)) (go (+ i 1)))))))
      (rec go (i 0)
        (if (< i (load8 l 32))
          (let (p (loop-item l i) c (load8 p 0)) (store4 c 4 0) (store8 p 40 (seen-what (now-in c))) (go (+ i 1)))))
      ;; what stands in objects when it begins, and room for as many values more
      (let (at (do (rec go (i (first-entry)) (if (< i (+ (load8 ENTRY-COUNT 0) MOST-READS)) (do (space ROUND-ITEM) (go (+ i 1))))) (space (* 8 128))))
        (store8 l 240 at) (store8 l WERE-THERE (load8 ENTRY-COUNT 0))
        (rec go (i (first-entry)) (if (< i (load8 ENTRY-COUNT 0)) (do (store8 (+ at (* 8 (& i 127))) 0 (load8 (entry i) 32)) (go (+ i 1))))))
      ;; A movable value can survive a round at a different address.
      ;; Recreate its plain address on demand instead of retrying the
      ;; entire loop when a call invalidates that conversion.
      (rec go (i (first-entry) lost (and (load8 PLAIN-WORDS 0) (>= place 0) (not (from-qx? (act-fn t))) (writes-memory? (act-fn t) from to)))
        (if (< i (load8 ENTRY-COUNT 0))
          (let (e (entry i))
            (if (or lost (not (load8 e 0))) (store1 (+ l 72 (& i 127)) 0 1))
            (go (+ i 1) lost))))
      (if (load8 t 40) (slots-in-rounds t l))
      (let (round-space (load8 SPACE-AT 0))
      ;; The first general round prices a guarded copy. Once it is too
      ;; large, widening the same loop cannot buy another attempt.
      (rec round (can-split 1)
        (rec go (i 0)
          (if (< i (load8 l 32))
            (let (p (loop-item l i) steady (load8 p 48) j (if steady (now-in (load8 p 0)) (fresh-register (load8 p 32) 6)))
              (if (not steady)
                (let (x (written-as (item-now l p) (load8 p 32)))
                  (goes-in p x (what-both (load8 p 40) (seen-what x))) (put 1 j x 0) (example-from j x) (being! (ranged! j (load8 p 16) (load8 p 24)) (load8 p 40))))
              (store8 p 8 j)
              (go (+ i 1)))))
        (rec go (i 0) (if (< i (load8 l 32)) (let (p (loop-item l i)) (if (not (& (load8 p 0) 1)) (note! (load8 p 0) (+ (load8 p 8) 1))) (go (+ i 1)))))
        (if (> (load8 l 248) 0) (store8 l 248 0))
        (store8 l HEAD-TRAIL (trail))
        (store8 SKIPPED 0 0)
        (guesses l slot-guessed)
        (rec go (i (first-entry)) (if (< i (load8 ENTRY-COUNT 0)) (let (e (entry i)) (if (or (load1 (+ l 72 (& i 127)) 0) (= (load8 e 24) INT) (>= i (load8 l WERE-THERE)) (and (load8 e 0) (no-more? l e))) (do (store1 (+ l 72 (& i 127)) 0 1) (note! e 0))) (go (+ i 1)))))
        (let (k (if g (load8 g 24) (join-behind t from to)) wishes (load8 WISHES 0) general (load8 GENERAL 0) two (and can-split (not g) (not general) (load8 t 40) (not (leaves-head? l)) (< (load8 ROWS-DONE 0) (most-done)) (has-room t) (wished l)))
          (store8 l 24 k) (store8 l 48 0) (store8 l 56 (load8 ENTRY-COUNT 0)) (store8 l 64 (first-entry))
          (rec go (i 0) (if (< i (load8 l 32)) (let (p (loop-item l i) c (load8 p 0)) (if (& c 1) (let (idx (>> c 32)) (remember (if (>= idx 0x10000) (- idx 0x10000) (load8 (loop-item l idx) 8)) (& (>> c 8) 0xffffff) (& (>> c 1) 127) (load8 p 8)))) (go (+ i 1)))))
          (if (and (not g) (>= place 0)) (join-all t k (loop-behind at)))
          (store8 LOOPS 0 l)
          (store8 l 16 (put 5 0 0 0))
          (if (not g) (do (store8 k 0 (trail)) (store8 k 40 (rows)) (store8 k 48 before-it) (store8 k 64 (load8 ENTRY-COUNT 0))))
          (if (or (not two) (granted l (if (load8 l SETTLED) known-loop skipped) nothing t l))
              (do (if two (store8 GENERAL 0 1))
                  (walk t from to (if (>= place 0) (rest 0 k 0 t 0 0 0) 0))
                  (store8 GENERAL 0 general)))
          (store8 LOOPS 0 outer)
          (if (and (not (load8 l 48)) (load8 SKIPPED 0) around-it (not (load8 l SETTLED))) (do (store8 l SETTLED 1) (store8 l 48 OPEN-HERE)))
          ;; ONE LOOP GOES ROUND FOR ALL. Within a loop that is walked again anyway this one goes on after each round: what it learnt is in its record, and
          ;; the next round of the outer one starts from that. So loops within loops add their rounds in place of multiplying them.
          (if (and (& (load8 l 48) 1) (not g) outer (= (real-loop) outer) (load8 t 40) (not (load8 GENERAL 0))) (do (store8 outer 48 (| (load8 outer 48) (| 1 (& (load8 l 48) BOUNDS-ANEW)))) (store8 l 48 0)))
          (if (and (or (load8 l 48) (and (not g) (load8 t 40) (> (load8 WISHES 0) wishes) (wished l))) (not (load8 TOO-MANY 0)))
              (let (room (and can-split (or two (<= (- (rows) before) MOST-SPLIT))))
                  (if (and (load8 t 40) (> (load8 WISHES 0) wishes)) (doubt (+ (load8 beliefs -24) 24)))
                  (rewind arrived mark before work registers pool) (undo-in SAID SAID-AT learned) (store8 UNPARTED 0 0) (store8 SPACE-AT 0 round-space)
                  (if (& (load8 l 48) BOUNDS-ANEW) (looped t place from to until end g at) (round room)))
            (do (store8 SKIPPED 0 (| (load8 SKIPPED 0) was))
                (place! (row (load8 l 16)) (put 4 0 0 0))
                (if (not g) (go-on k t (+ to 1) until end))))))))))
;; Where words are only numbers, any write may be to any word that is known: the rounds begin without them, and no walk has to find that out.
(def (writes-memory? f i to)
  (and (< i to)
       (or (let (r (row-at (fn-rows f) i) op (row-op r) g (callee r)) (if g (not (changes-nothing? g)) (or (stores op) (case op (10 12 14 15) 1 0))))
           (writes-memory? f (+ i 1) to))))
(def (repeats f place to) (rec go (i place) (and (< i to) (or (let (r (row-at (fn-rows f) i)) (and (= (row-op r) 6) (= (row-place r) place))) (go (+ i 1))))))
;; Once an entry goes round, its original value is no longer needed. Mark it with -1.
(def (brings-along l i)
  (let (n (load8 l 32) c (+ (entry i) 32) old (+ (load8 l 240) (* 8 (& i 127))))
    (if (and (load8 c 0) (!= (load8 old 0) -1) (!= (load8 c 0) (load8 old 0)))
      (do (store8 old 0 -1) (loop-value l c (result (load8 (- c 8) 0)))
          (store8 (loop-item l n) 48 0) (store8 (loop-item l n) 40 (seen-what (now-in c))) (store8 l 48 (| (load8 l 48) OPEN-HERE))))))
;; What is said of loop item p has to hold for x too, which is WHAT: where the rounds begin, one found in a round before has another value than there.
;; Says if it did not.
(def (goes-in p x what)
  (let (l (load8 p 16) h (load8 p 24) same (and (= what (load8 p 40)) (>= (lo x) l) (<= (hi x) h)))
    (store8 p 40 what)
    (if (< (lo x) l) (store8 p 16 (if (>= (lo x) (tag l)) (tag l) LOWEST)))
    (if (> (hi x) h) (store8 p 24 (if (> (hi x) (| h BELOW-TAG)) HIGHEST (= (load8 p 32) VAL) (up-to (max (hi x) h)) (| h BELOW-TAG))))
    (not same)))
;; What goes round: broken guesses are widened for the next walk.
(def (again t l) (if (= (load8 l 264) ALL-ROUNDS) (arrive (load8 l 16)) (load8 l 216) (granted (load8 l 216) around around t l) (around t l)))
;; One pair of register numbers per loop destination. The memory index stays live throughout.
(def ROUND TURNS-8)
(room ROUND-COUNT 8)
(def (goes-round j x) (let (n (load8 ROUND-COUNT 0) p (+ ROUND (* 4 n))) (store2 p 0 j) (store2 p 2 x) (store8 ROUND-COUNT 0 (+ n 1))))
;; A LOOP THAT COUNTS: in each round a value takes the same step, from a constant up or down to another. That says how many rounds there are, and so how far
;; everything else comes that takes a step in each. The first walk only sees the steps; the next one is told these ranges and proves them: still each takes its
;; step, and what counts isn't at the end.
(def (taken-step p x)
  (rec go (x x add 0 cut 0)
    (if (= x (load8 p 8)) (if cut (- (^ (& add 0xffffffff) (<< 1 31)) (<< 1 31)) add)
      (or (known x) (formed x)) 0
      (let (op (made-op x))
        (if (= op 1) (go (made-a x) add cut)
          (and (= op 24) (known (made-b x))) (go (made-a x) (+ add (lo (made-b x))) cut)
          (and (= op 30) (known (made-b x)) (= (lo (made-b x)) 0xffffffff)) (go (made-a x) add 1)
          0)))))
;; How many steps item p takes that is X now, or 0. What was asked of x may be known of what it was made from instead.
(def (steps-taken p x step)
  (let (from (load8 p STARTS-AS) end (load8 LAST-OTHER 0) way (- end (lo from)) plain (= (made-op x) 24)
        h (if plain (min (hi x) (+ (hi (made-a x)) step)) (hi x)) l (if plain (max (lo x) (+ (lo (made-a x)) step)) (lo x)))
    (if (or (= step 0) (not (known from))) 0
      (and (= (% way step) 0) (> (/ way step) 0) (= (equal-before x (int-const end)) -1)) (/ way step)
      (and (> step 0) (>= h (lo from)) (< h (<< 1 32))) (+ (/ (- h (lo from)) step) 1)
      (and (< step 0) (<= l (lo from)) (>= l 0)) (+ (/ (- (lo from) l) (- 0 step)) 1)
      0)))
;; It pays where a step is cut to 32 bits.
(rare (counts-rounds l)
  (let (rounds (rec go (i 0 least (<< 1 31) cut 0)
          (if (= i (load8 l 32)) (if cut least (<< 1 31))
            (let (p (loop-item l i) x (if (= (load8 p 32) INT) (written-as (item-now l p) INT) NONE) step (if (= x NONE) 0 (taken-step p x)) n (if step (steps-taken p x step) 0))
              (go (+ i 1) (if n (min n least) least) (or cut (and (!= step 0) (= (made-op x) 30))))))))
    (store8 l ROUNDS-KNOWN -1)
    (if (< rounds (<< 1 31))
      (rec go (i 0)
        (if (< i (load8 l 32))
          (let (p (loop-item l i) step (if (and (= (load8 p 32) INT) (not (load8 p 48))) (taken-step p (written-as (item-now l p) INT)) 0) from (load8 p STARTS-AS) far (* step (- rounds 1)))
            (if (and (!= step 0) (>= (+ (lo from) (min far 0)) 0) (< (+ (hi from) (max far 0)) (<< 1 32)) (<= (lo from) (hi from)) (>= (lo from) 0))
              (do (store8 p STEP-OF step) (store8 p 16 (+ (lo from) (min far 0))) (store8 p 24 (+ (hi from) (max far 0))) (store8 l ROUNDS-KNOWN rounds) (store8 l 48 (| (load8 l 48) OPEN-HERE))))
            (go (+ i 1))))))))
(rare (counted-wrong l)
  (if (not (and (rec go (i 0) (and (< i (load8 l 32)) (or (let (p (loop-item l i) step (load8 p STEP-OF) x (if step (written-as (item-now l p) INT) 0)) (and step (let (n (steps-taken p x step)) (and n (<= n (load8 l ROUNDS-KNOWN)))))) (go (+ i 1)))))
                (rec go (i 0) (or (= i (load8 l 32)) (let (p (loop-item l i) step (load8 p STEP-OF)) (and (or (= step 0) (= (taken-step p (written-as (item-now l p) INT)) step)) (go (+ i 1))))))))
    (do (store8 l ROUNDS-KNOWN -1) (store8 l 48 (| (load8 l 48) OPEN-HERE))
        (rec go (i 0) (if (< i (load8 l 32)) (let (p (loop-item l i)) (do (if (load8 p STEP-OF) (do (store8 p STEP-OF 0) (store8 p 16 LOWEST) (store8 p 24 HIGHEST))) (go (+ i 1)))))))))
(closed (around t l)
  (store8 ROUND-COUNT 0 0)
  (guesses l slot-kept)
  (if (> (load8 l ROUNDS-KNOWN) 0) (counted-wrong l)
    (and (= (load8 l ROUNDS-KNOWN) 0) (load8 OPENING 0) (not (load8 l HOLDS-LOOPS)) (>= (load8 l 0) 0) (not (load8 t 40))) (counts-rounds l))
  (rec go (i 0)
    (if (< i (load8 l 32))
      (let (p (loop-item l i) x (written-as (item-now l p) (load8 p 32)) what (what-both (load8 p 40) (seen-what x)))
        (if (and (not (load8 p STEP-OF)) (goes-in p x what)) (store8 l 48 (| (load8 l 48) OPEN-HERE)))
        (if (not (load8 p 48)) (goes-round (load8 p 8) x) (!= (now-in (load8 p 0)) (load8 p 8)) (do (store8 p 48 0) (store8 l 48 (| (load8 l 48) OPEN-HERE))))
        (go (+ i 1)))))
  (rec go (i (max (load8 l 64) (load8 FLOOR 0)))
    (if (< i (min (load8 l 56) (load8 l WERE-THERE)))
      (do (if (load8 (entry i) 0) (brings-along l i)) (go (+ i 1)))))
  ;; What no longer stands there is left out from now on. A walk with a wrong guess tells it too: its rounds knew more, so they lost less. Only where a
  ;; word of memory becomes a value of the loop the next round knows more.
  (rec go (i (load8 l 64) less 0)
    (if (= i (max (load8 l 56) (load8 l 64))) (store8 l 48 (| (load8 l 48) (* OPEN-HERE less)))
      (or (and (>= i (load8 FLOOR 0)) (load8 (entry i) 0)) (load1 (+ l 72 (& i 127)) 0)) (go (+ i 1) less)
      (do (store1 (+ l 72 (& i 127)) 0 1) (no-more! l (entry i)) (go (+ i 1) 1))))
  ;; A round that is walked again anyway tries them for nothing, but not for ever: loops within loops could send each other back.
  (if (and (load8 t 40) (<= (- (rows) (load8 l 16)) (if (not (load8 l 48)) (round-limit) (< (load8 ROWS-DONE 0) FEW-DONE) (* 8 (round-limit)) -1))) (do (guesses l slot-nearer) (if (& (load8 l 48) BOUNDS-ANEW) (doubt (load8 l 208)))))
  ;; Only a round that held says which reads go on into the next.
  (if (not (load8 l 48)) (reads-carried l))
  ;; A failed guess restarts the walk. Its new destinations have no registers yet.
  (if (load8 l 48) (store8 ROUND-COUNT 0 0))
  ;; Save sources that an earlier move will overwrite. The spare byte of each
  ;; destination's fact is set while planning the moves and cleared as they are emitted.
  (let (end (+ ROUND (* 4 (load8 ROUND-COUNT 0))))
    (rec go (p ROUND)
      (if (< p end)
        (let (x (load2 p 2))
          (if (load1 (fact x) 7) (let (s (fresh-register (kind x) 5)) (put 1 s x 0) (store2 p 2 s)))
          (store1 (fact (load2 p 0)) 7 1)
          (go (+ p 4)))))
    (rec go (p ROUND)
      (if (< p end)
        (let (d (load2 p 0) x (load2 p 2))
          (store1 (fact d) 7 0) (if (!= d x) (put 1 d x 0)) (go (+ p 4))))))
  (put-place 6 0 (load8 l 16)))

;; CALLS
;; WITNESS: a language's own knowledge of the program that is bound. It is asked before each call that the program makes, and by `told` afterwards.
(given WITNESS 8)
(given HEARD 8)
(given WHOSE-NAME 8)   ; which object a constant is, for whoever knows objects one by one
(given EITHER 8)            ; what object it is if it is one of two
(given ONE-NUMBER 8)        ; whether a whole number and the fraction of the same size are one value
(given OF-KIND 8)           ; and if it is of this kind
(def NEVER -2)             ; no way leads behind that row
(room RESULT-WHAT 8)
;; Use the callee's existing facts. For raw rows mark all reads once in the argument slots.
(def (asked-for r p) (if (< r (load8 p 0)) (store8 (nth p r) 8 1)))
(def (arguments-read f p n)
  (if (or (not f) (not (fn-rows f)) (& (fn-notes f) TOLD-OF)) 0
    (do (if (and n (not (fn-facts f)))
          (do (store8 p 0 (min n (fn-params f))) (clear-bytes (+ p 8) (* 8 n))
              (rec go (i 0) (if (< i (fn-count f)) (do (reads (row-at (fn-rows f) i) asked-for (int p)) (go (+ i 1))))))) f)))
(def (read-by f k slot)
  (or (not f) (and (< k (fn-params f))
    (if (fn-facts f) (let (p (+ (fn-facts f) (* k FACT))) (or (fact-uses p) (fact-last p))) (load8 slot 0)))))
(def (rewind arrived mark before work registers pool)
  (do (depart arrived) (undo mark) (store8 ROW-COUNT 0 before) (store8 WORK 0 work) (store8 REGISTERS 0 registers) (store8 POOL-COUNT 0 pool)))
(def (put-call t c op f)
  (if (= op 9) (ensure-fn-num f))
  (let (n (call-n c) m (if (= op 9) (plainer f) 0) p (space (* 8 (+ n 1))) args (+ p 8)
        ;; one that is only code says how many values it takes, and who gets code only later wants all
        takes (if (and (= op 9) (not (fn-rows (fn f)))) (fn-params (fn f)) 0)
        body (arguments-read (if (and (= op 9) (not (gets-code? (fn f)))) (fn f) 0) p n) d (fresh-register (call-kind c) 7))
    (rec go (k 0)
      (if (< k n)
        (let (slot (nth args k) is (load4 (given-at c k) 4))
          (store8 slot 0 (if (or (= is 4) (not (read-by body k slot)) (and takes (>= k takes))) NONE
            (passed-as (given-in c k) is (if m (do (ensure-fn-num m) (fact-kind (+ (fn-facts (fn m)) (* k FACT)))) is))))
          (go (+ k 1)))))
    (put op d (if m m f) n)
    (put-args args n)
    (put-in-cell t (call-d c) d)
    d))
(def (root t) (if (load8 t 24) (root (load8 t 24)) t))
;; A function open several times in a row, as an interpreter is, or in turn with another, as the reader of a row and the operation are,
;; doesn't stand here for each time: only the nearest is ever asked for, and the way through N rows would grow to N.
(def (member? g) (= (& (fn-notes (fn g)) MEMBER) MEMBER))
(def (one-kin? f g bound) (or (= f g) (and bound (= (& (& (fn-notes f) (fn-notes g)) MEMBER) MEMBER))))
(def (open-behind t f bound)
  (let (up (load8 t 24))
    (do (if (and up (one-kin? (act-fn up) f bound) (= (load8 up 40) bound) (load8 up 24)) (store8 t 24 (load8 up 24))) t)))
(def (on-the-way t f) (if (or (not t) (= (act-fn t) (fn (load8 RUNS-BOUND 0)))) 0 (one-kin? (act-fn t) f (load8 t 40)) t (on-the-way (load8 t 24) f)))
;; A computed call in a virtual frame must come from its current instruction.
;; The cursor is the same static argument that justifies recursive unfolding.
(def (check-target t target)
  (let (p (bound-to t) pc (value-of t 0) r (pointer (lo pc)))
    (ensure-fn-ptr p)
    (if (not (and (u< (- p (fn FIRST-OWN)) (- (fn (made)) (fn FIRST-OWN))) (= (& p (- FN 1)) 0)
                  (known pc) (= (& r (- ROW 1)) 0) (u< (- r (fn-rows p)) (* ROW (fn-count p)))
                  (or (= (row-op r) 10) (and (callee r) (is target (callee r))))))
      (wrong "call outside the bound program\n"))))
;; Word 40 holds the bound register plus one. Its sign marks a virtual frame.
;; 0 leaves a call, 1 allows inlining, 2 requires it.
(def (call-facts t c f)
  (let (bound (load8 t 40) direct (not (call-op c)) n (min (call-n c) (fn-params f)))
    (rec go (k 0 better 0)
      (if (and direct (or (< bound 0) (and (load8 BOUND 0) (& (fn-notes f) AT-PLACE)))) 2
        (or (= k n) (and better (not bound))) better
        (let (v (given-in c k) p (+ (fn-facts f) (* k FACT)) b (param-range f k))
          (if (and bound (or (= (+ v 1) bound) (slots v) (and direct (known v) (frozen (lo v)) (or (load8 BOUND 0) (not (& (fn-notes f) RARE)))))) 2
            (go (+ k 1) (or better (and (fn-rows f) (fact-uses p) (or (formed v) (< (being v) 0) (> (lo v) (fact-lo b)) (< (hi v) (fact-hi b))))))))))))
;; What takes a place in the bound program is static whatever is known: too large, it gives up what is open around it, and never becomes a call (qx/build.qc).
;; A recursive call can unfold while its static cursor advances inside
;; the immutable program. Stop on a repeated or backwards cursor.
(def (advances previous x)
  (let (v (value-of previous 0))
    (and (known x) (known v) (frozen (lo x)) (> (lo x) (lo v)))))
;; One that isn't static goes on as long as it gets another object that is known, or a known number that comes nearer to 0.
(def (another? previous k x)
  (let (v (value-of previous k) s (being v)) (or (and (known x) (known v) (u< (lo x) (lo v))) (and (= k 0) (> s 0) (> (being x) 0) (!= s (being x))))))
(def (tells any k x) (known x))
(def (untold? any k x) (or (not (known x)) (= (kind x) VAL)))
(def (some-argument c p previous) (rec go (k 0) (and (< k (call-n c)) (or (call p previous k (given-in c k)) (go (+ k 1))))))
;; OPENING. Charge the operations left by nested calls. Only a call opened with better facts
;; counts as at most one operation in its caller. Mandatory unfolding keeps its full cost.
;; A small function that neither loops nor calls is less work opened than called: with time enough it needs no room.
;; RUNS-BOUND: what a bound program's functions are run by. One of them is called by opening that, bound to it, if it isn't on its way.
(given RUNS-BOUND 8)
;; Even a discounted call needs 16-bit register names.
(def MOST-INLINE-REGISTERS 24576)
;; A function that has used a quarter of its rows opens no more by choice: what is left has to do for the rest of it.
;; Near the end of a bound program less is left: it goes on while three quarters of all hold what there is and a closed call for each row to come.
(def ROWS-OF-CLOSED 8)
(def (has-room t)
  (let (rows (rows) names (load8 REGISTERS 0))
    (or (and (< rows (>> ROW-BUDGET 2)) (< names MOST-INLINE-REGISTERS))
        (let (rest (* ROWS-OF-CLOSED (rows-to-come t)))
          (and (< (+ rows rest) (- ROW-BUDGET (>> ROW-BUDGET 2))) (< (+ names rest) (- REGISTER-BUDGET (>> REGISTER-BUDGET 2))))))))
;; How many rows of the outermost program around act T stand behind the one that is run.
(rare (rows-to-come t)
  (rec go (t t left REGISTER-BUDGET)
    (if (not t) left
      (let (f (bound-to t) at (if (and f (& (fn-notes (act-fn t)) AT-PLACE)) (row-around t) 0) i (if (and at (known at)) (/ (- (lo at) (int (fn-rows f))) ROW) -1))
        (go (load8 t 24) (if (and (>= i 0) (< i (fn-count f))) (- (fn-count f) i) left))))))
;; Mix walks about a hundred rows for each row of a bound function that it opens. While the program waits for its code only a small one is worth that, and
;; within a loop one a little larger.
(def (most-bound) (let (v (inline-limit)) (if v v (bound-rows (load8 LOOPS 0)))))
(room ENTERED 8)         ; exclusive row limit for nested calls, zero outside a bound call
;; `rare` is never opened. `ahead`: qx leaves the call, a finished program opens it, and so does code made while one runs, unless it leaves there.
(def (stays-closed? t g f) (and (& (fn-notes f) RARE) (not (and (& (fn-notes f) LATE) (or (load8 WITNESS 0) (and (load8 HEARD 0) (not (leaves t g 1))))))))
;; One that loops and calls stays a function: opened, it would take the room that its own calls need.
(def (loop-row? f i) (= (row-op (row-at (fn-rows f) i)) 5))
(def (family-call? f i) (let (g (callee (row-at (fn-rows f) i))) (and g (& (fn-notes (fn g)) FAMILY))))
(def (made-function? any k x) (and k (not (known x)) (> (being x) 65535) (= (& (being x) 255) 11)))
(given OFTEN 24) ; asks per callee up to which size it is opened; behind it how often the caller was called, and how many rows may be walked for it
;; Reserve half the visit budget for completing the open calls and their continuations.
(def (enters-bound? t c g)
  (let (f (fn g) most (load8 MOST-WALKED 0))
    (and (< (load8 ROWS-DONE 0) (if most (min most (>> VISIT-BUDGET 1)) (>> VISIT-BUDGET 1))) (load8 RUNS-BOUND 0) (load8 BOUND 0) (has-room t)
         (fn-rows f) (not (fn-facts f)) (not (stays-closed? t g f))
         (let (lam (some-argument c made-function? 0)
               in-lim (inline-limit) for-num (& (load4 f 32) FOR-NUMBER) cnt (fn-count f))
           (and (or in-lim (not for-num))
                (let (loops (if (and in-lim (or lam for-num)) 0 (some-row f 0 loop-row?))
                      fams (if (and in-lim (or lam for-num (not loops))) 0 (some-row f 0 family-call?)))
                  (and (<= cnt (if in-lim in-lim (not fams) (leaf-rows loops) (load8 OFTEN 0) (call (load8 OFTEN 0) f) (most-bound)))
                       (or lam for-num (not (and loops fams)))))
                (or lam (and (or (not (load8 ENTERED 0)) (< (rows) (load8 ENTERED 0)) (and (<= cnt MOST-LEAF) (not (some-row f 0 loop-row?)) (not (some-row f 0 family-call?)))) (< (rows) (standing-limit))))))
         (rec go (t t) (or (not t) (and (!= (bound-to t) f) (go (load8 t 24))))))))
(def (bound-to t) (if (load8 t 40) (pointer (lo (- (& (load8 t 40) HIGHEST) 1))) 0))
(given PROVING 8)          ; 1 while nothing is printed and only what is known counts
;; A family member binds one number. Word 48 starts at 1. After an unknown result without a form it becomes 2 on that path.
;; Split only short calls while results stay known or keep their form. Reserve the full step budget for these and mandatory calls.
;; The code of a function that asks what a language knows was made before that knew the program.
(def (asks-more f)
  (or (& (load4 f 32) ASKS) (and (load8 HEARD 0) (& (fn-notes f) FAMILY) (if (from-qx? f) (& (load8 (ahead-words f) 0) ASKS-BELOW) (some-row f 0 asks-through)))))
(def (asks-through f i)
  (let (g (callee (row-at (fn-rows f) i)))
    (and g (not (rare g)) (& (load4 (fn g) 32) ASKS))))
;; A call that was opened and turned out too large isn't opened again when the loop around it, or the function around that, is walked once more: what is
;; known there only gets less. Identify the path by row number, callee and binding. Addresses vary between runs and change which entries collide.
(def MANY-CLOSED 512)
(room KEPT-CLOSED (* MANY-CLOSED 8))
(def (mingled a b) (let (x (* (^ a b) GOLDEN-MULTIPLIER)) (^ x (>> x 32))))
(def (call-key t i g) (mingled (+ (load8 t 56) (<< (load8 GENERAL 0) 24)) (+ (<< g 32) i)))
;; One that is forgotten is tried again, with all that it tries in turn: a small program took 25 s to build when two shared a place. So each has eight places.
(def (closed-at key)
  (rec go (n 0) (let (at (+ KEPT-CLOSED (<< (& (+ key n) (- MANY-CLOSED 1)) 3)) k (load8 at 0)) (if (or (= k 0) (= k key) (= n 7)) at (go (+ n 1))))))
;; NEEDED: the witness gives 1 for an operation that the facts say more of than the one in the runtime can know. That one, and what it calls until the
;; language has been asked for it, has to be opened: if there is no room left for it, then there is none for what is open around it.
(given NEEDED 8)
;; Beside that it gives twice the register with the result, + 2, where all that the operation does is to give one object: then nothing is left to open.
;; Which form does an object have (core/run.qc)? Only a finished program can tell; for all others there is one. What stands behind that question costs
;; nothing, so that the others get the same code as without it.
(room ASKED-FORM 8)       ; the last answer that is still open, + 1
(def ASKED-LATER -3)
(def ASKED-IN-STEPS -5)
;; The row that the innermost function around this one that got a place is at, or 0.
(def (row-around t)
  (let (f (if t (act-fn t) t) k (if (and t (fn-facts f) (& (fn-notes f) AT-PLACE)) (rec go (k 0) (if (or (= k (fn-params f)) (= (said-kind (+ (fn-facts f) (* k FACT))) TO-PLACE)) k (go (+ k 1)))) 0))
    (if (not t) (int-const 0) (and (fn-facts f) (& (fn-notes f) AT-PLACE)) (value-of t k) (row-around (load8 t 24)))))
(def (form-answer t what x)
  (if (= what OF-ROW) (let (r (row-around t)) (if (not (known r)) (do (narrow r 1 HIGHEST) r) (and (lo r) (known x) (lo x)) (int-const 0) (load8 HEARD 0) (call (load8 HEARD 0) what r 0) (or (load8 BOUND 0) (load8 OPENING 0)) (int-const 0) ASKED-LATER))
    (or (= what OF-ASTRAY) (= what OF-FORMLESS))
      (if (or (load8 BOUND 0) (formed x) (known x) (being x)) (int-const 0)   ; a program that is known has more use for what each test teaches
        (load8 FORMS 0) (int-const (or (= what OF-FORMLESS) (= (load8 ASTRAY 0) (+ x 1))))
        (load8 OPENING 0) (int-const 0) ASKED-IN-STEPS)
    (load8 HEARD 0) (call (load8 HEARD 0) what 0 0)
    (or (load8 BOUND 0) (load8 OPENING 0)) (const (default-blocks what) INT)
    ASKED-LATER))
;; A language that is asked and knows nothing leaves what such a function gives by itself: what it gets, or its one answer. Nothing has to be opened for that.
(def (untold f v) (if (= (fn-lo f) (fn-hi f)) (const (fn-lo f) (fn-result f)) (moved v (fn-result f))))
(def (called t i g c to end)
  (ensure-fn-num g)
  (let (said (if (and (load8 WITNESS 0) (load8 t 40) (call-op c) (not (member? g))) (call (load8 WITNESS 0) t i c g) -1)
        v (if (< said 0) -1 (do (note! NEEDED (& said 1)) (- (>> said 1) 1)))
        v (if (>= v 0) v (= (call-n c) 1) (- (form-call t g (argument t i 0)) 1) (and (= (call-n c) 2) (& (fn-notes (fn g)) TOLD-OF)) (form-answer t (if (known (argument t i 0)) (lo (argument t i 0)) CHOSEN) (argument t i 1)) (and (load8 HEARD 0) (& (fn-notes (fn g)) TOLD-OF))
            (let (v (call (load8 HEARD 0) (if (known (argument t i 0)) (lo (argument t i 0)) -1) (argument t i 1) (argument t i 2))) (if (and (= v -1) (load8 BOUND 0)) (untold (fn g) (argument t i 1)) v)) -1))
    (if (= v NEVER) (do (put 15 0 (const 0 INT) 0) 0)
      (= v ASKED-IN-STEPS) (closed t i g c to end 0)
      (= v ASKED-LATER) (let (work (load8 WORK 0) d (put-call t c 9 g)) (do (store8 WORK 0 work) (note! ASKED-FORM (+ d 1)) (put-in-cell t (call-d c) d) (walk t (call-next c) to end)))
      (!= v -1) (do (put-in-cell t (call-d c) v) (walk t (call-next c) to end)) (call-made t i g c to end))))
(closed (call-made t i g c to end)
  (let (entered (enters-bound? t c g) shift (!= entered 0) f (fn (if entered (load8 RUNS-BOUND 0) g)) last (call-last c)
        ;; What only works with numbers that are all known has an answer, be it seldom called or long: it is worked out here, or it stays a call.
        sum (and (not entered) (works-out? g) (call-n c) (not (& (fn-notes f) TOLD-OF)) (load8 BOUND 0) (= (some-argument c untold? 0) 0))
        key (+ (call-key t i g) sum) seldom (and (not sum) (stays-closed? t g f))
        ;; The facts of one that stays closed are not even read: they lie far from those that are opened.
        facts (if entered 1 (or (not (fn-facts f)) (and seldom (not (load8 t 40)))) 0 (call-facts t c f)) static (= facts 2) needed (load8 NEEDED 0) must (and (load8 t 48) (if (load8 BY-PLACE 0) (& (fn-notes f) AT-PLACE) (some-argument c tells 0))))
    (if (and last (= f (act-fn t)) (load8 t 32)) (do (self-again t c) 0)
      (or (not (fn-rows f)) (not (fn-facts f)) (leaves t g 2) seldom (and (load8 BY-PLACE 0) (not (& (fn-notes f) AT-PLACE)))
          (and (not entered) (not (load8 BOUND 0)) (if (load8 OPENING 0) (not (or (part? g) (and (& (load4 f 32) ASKS) (or (not (& (load4 f 32) ASKS-FORM)) (& (fn-notes (act-fn (root t))) FAMILY) (& (load4 (act-fn (root t)) 32) ASKS-FORM))))) (part? g)))
          (and (not static) (not needed) (or (= (load8 (closed-at key) 0) key) (and (load8 OPENING 0) (not (part? g)) (not (has-room t)))))
          (and (not entered) (not needed) (not (and must (load8 BY-PLACE 0)))
               (let (previous (on-the-way t f))
                 (and previous (not (if static (and (call-n c) (advances previous (given-in c 0))) (some-argument c another? previous))))))
          (and (not entered) (& (fn-notes f) OWNS) (or (& (load4 f 32) FRAMES) (& (fn-notes (act-fn (root t))) LASTS)))
          ;; Initial mixing must not depend on which callees qx has already printed.
          (and (not static) (not needed) (not must) (not sum) (or (& (fn-notes f) NONTAIL-SELF)
               (and (load8 BOUND 0) (fn-code f) (not (has-room t)))
               (and (or (load8 OPENING 0) (load8 BOUND 0)) (fn-code f) (not facts) (not (asks-more f))
                    (not (part? g)) (not (and (load8 t 40) (in-round)))
                    (or (not (load8 BOUND 0)) (> (fn-count f) (if (and (>= (fn-lo f) 0) (<= (fn-hi f) 1)) 16 10))))))) (closed t i g c to end static)
      (let (mark (trail) before (rows) work (load8 WORK 0) registers (load8 REGISTERS 0) pool (load8 POOL-COUNT 0) at (load8 SPACE-AT 0) loops (load8 LOOPS 0)
            limit (load8 LIMIT 0) unparted (moves-on (load8 UNPARTED 0)) outer (load8 ENTERED 0) arrived (load8 ARRIVED-AT 0) goal (load8 GOAL 0) beliefs (load8 BELIEFS 0) belief-at (load8 BELIEF-AT 0)
            next (call-next c) n (fn-places f) bound (if entered (+ (const (int (fn g)) (fact-kind (fn-facts f))) 1) static (load8 t 40) 0)
            w (if (or sum (and static (not last))) 0 (call-way t c)) asks (if w (flow t w) 0) flows (load8 FLOWS 0)
            truth (and (>= (fn-lo f) 0) (<= (fn-hi f) 1)) stop (if (or asks static sum (> (fn-lo f) 0) (< (fn-hi f) 0)) 0 (call-stop t c)))
        (let (parts (and (not sum) (= (load8 t 48) 1) (not asks) (not stop) (not (real-loop)) (<= (fn-count f) MOST-ROUND) (ahead-of t (cell-at t (call-d c)) next to end)))
        (if (not static) (store8 LIMIT 0 (+ work (if (or needed must parts sum) MOST-ENTERED (and (load8 OPENING 0) (not (part? g))) MOST-ANSWERED (or (load8 t 48) (load8 GENERAL 0)) MOST-ASKING (and entered (& (load4 (fn g) 32) FOR-NUMBER) (some-row (fn g) 0 family-call?)) MOST-FOR-NUMBER entered MOST-ENTERED (and (load8 BOUND 0) (or (not (in-round)) (asks-more f) (& (fn-notes f) LATE))) MOST-ASKING (if (and (not facts) (> (fn-params f) 1) (load8 BOUND 0)) MOST-PASSED MOST-OPEN)))))
        (let (target (if (= asks 1) flows
                       parts parts
                       asks (question t w (call-reg c) -1 0 to end)
                       stop (apart (if truth APART CARRIED) t c stop to end)
                       (let (first (space 16) g (space 32) k (join t)) (store8 first 0 mark) (store8 first 8 arrived) (store8 k 72 (- first SPACE)) (joins k (cell-at t (call-d c)) (if (= (fn-result f) VAL) VAL (call-kind c))) (store8 g 0 JOIN) (store8 g 8 k) (store8 g 16 (cell-at t (call-d c))) (store8 g 24 (load8 HELD 0)) g))
              inner (space 64) cells (space (* 8 n)))
          (rec go (k 0) (if (< k n) (do (store8 (+ cells (* 8 k)) 0 (if (and entered (= k 0)) bound (and (< (- k shift) (call-n c)) (< k (fn-params f))) (+ (given-in c (- k shift)) 1) 0)) (go (+ k 1)))))
          (store8 inner 0 f) (store8 inner 8 cells) (store8 inner 24 (open-behind t f bound)) (store8 inner 40 bound) (store8 inner 48 (if must (load8 t 48) 0)) (store8 inner 56 (mingled key bound))
          (store8 inner 16 target)
          (if (and entered (not outer)) (store8 ENTERED 0 (+ before MOST-ROWS)))
          (enter inner)
          (if (and (load8 OPENING 0) (not (part? g)))
            (do (if (& (load4 f 32) ASKS-FORM) (store8 HELD-FORM 0 HOLDS-FORM)) (if (> (- (rows) before) ROWS-ANSWERED) (store8 TOO-MANY 0 1))))
          (if (and sum (> (rows) before)) (store8 TOO-MANY 0 1))
          (store8 LIMIT 0 limit)
          (if entered (store8 ENTERED 0 outer))
          (if (= facts 1) (store8 WORK 0 (min (load8 WORK 0) (+ work 1))))
          (if (and needed (not (load8 TOO-MANY 0))) (note! NEEDED 0))
          (if (and (or static needed) (load8 TOO-MANY 0)) 0
              (load8 TOO-MANY 0)
              (do (store8 TOO-MANY 0 0) (store8 GOAL 0 goal) (store8 (closed-at key) 0 key) (rewind arrived mark before work registers pool)
                  (store8 LOOPS 0 loops) (store8 BELIEFS 0 beliefs) (store8 BELIEF-AT 0 belief-at) (store8 SPACE-AT 0 at) (store8 UNPARTED 0 unparted) (moves-on unparted)
                  (closed t i g c to end static))
            (or parts (= asks 1)) 0
            (or asks stop) (answered target)
            (go-on (load8 target 8) t next to end))))))))
(def (in-round) (if (load8 GENERAL 0) 0 (rec go (l (load8 LOOPS 0)) (and l (or (load8 l 16) (go (load8 l 40)))))))
(def (restores? g) (and (rare g) (not (load8 OPENING 0))))   ; once: then they are values of the rows
;; LEAVER: code made while the program runs keeps only the usual way of an operation. The language may take what a rare call stands for elsewhere: then
;; it writes what is needed there, gives the register with the function's result, and this way is over. Asked 1: does it, where G is called? 2: also where G would be opened?
(given LEAVER 16)  ; callback and its facts for this walk
(rare (leaves t g asked) (let (l (load8 LEAVER 0)) (and l (call l t g asked))))
(def (closed t i g c to end static)
  (if (leaves t g 1) (goes-away t g) (closed-call t i g c to end static)))
(def (goes-away t g) (deliver (load8 (root t) 16) (leaves t g 0)))
;; Do rows i..to do nothing but leave? Then the other way is the only one behind them.
(def (goes-away-by t g) (and g (leaves t g 1) g))
(def (first-called f i to)
  (if (>= i to) 0
    (let (r (row-at (fn-rows f) i) op (row-op r) g (callee r))
      (if g (if (rare g) g 0) (or (< op 2) (loads op) (one op) (two op) (= op 60) (= op O-HAPPENS)) (first-called f (+ i 1) to) 0))))
;; What the interpreter walks today has code of its own tomorrow: such a function is called through the word that holds its code.
;; The one whose code is made now has it once that runs.
(def (compiling-entry t) (let (r (root t) rb (load8 RUNS-BOUND 0)) (if (and rb (= (act-fn r) (fn rb))) (bound-to r) 0)))
(def (gets-code? f) (and (load8 LEAVER 0) (fn-rows f) (not (fn-facts f))))
(def (waits-for-code? t f) (and (gets-code? f) (!= f (compiling-entry t))))
(def (closed-call t i g c to end static)
  (store8 CALL-NOW 0 c)
  (ensure-fn-num g)
  (if static (wrong "static call escaped specialization\n") (and (load8 NEEDED 0) (& (fn-notes (fn g)) TOLD-OF)) (wrong "a call passed the version made for it\n"))
  (let (f (fn g))
    (if (and (changes-nothing? g) (= (fn-lo f) (fn-hi f)) (or (load8 BOUND 0) (load8 OPENING 0) (load8 (root t) 48) (not (part? g))))
      (do (put-in-cell t (call-d c) (const (fn-lo f) (fn-result f))) (walk t (call-next c) to end))
      (let (cse (and (works-out? g) (<= (call-n c) 2) (= (fn-params f) (call-n c)) (not (& (fn-notes f) TOLD-OF)))
            a0 (if (and cse (>= (call-n c) 1)) (argument t i 0) 0)
            a1 (if (and cse (= (call-n c) 2)) (argument t i 1) 0)
            cp (if cse (equal-place g a0 a1) 0))
        (if (and cse (load8 cp 0))
          (do (put-in-cell t (call-d c) (- (load8 cp 0) 1)) (walk t (call-next c) to end))
          (do
            (let (what (if (call-n c) (what-born f (argument t i 0)) (what-given f)) d (if (or (waits-for-code? t f) (not (indexed-function? g))) (put-call t c 10 (const g INT)) (put-call t c 9 g)))
                (if cse (do (made! d g a0 a1) (note! cp (+ d 1))))
                (ended-by-call (effect-of g) t i (restores? g))
                (if (not (& (fn-notes f) TOLD-OF)) (being! (ranged! d (fn-lo f) (fn-hi f)) what))   ; a language may say more of it later
                (if (> (lo d) (hi d)) (do (put 15 0 (const 0 INT) 0) 0) (walk t (call-next c) to end)))))))))
(room RESULT-LO 8)
(room RESULT-HI 8)
;; A function that calls itself last is a loop whose values are the parameters that change.
(def (self-call? f i) (let (g (callee (row-at (fn-rows f) i))) (and g (= (fn g) f) (last-call f i))))
;; One of ours that goes through the interpreter's rows: qx knows these, so it is opened once for each and is no loop.
(def (own-walk? f) (and (& (load4 f 32) INWARD) (& (fn-notes f) AT-PLACE)))
(def (enter t)
  (let (f (act-fn t) n (fn-count f) at
         ;; Opening for print leaves the rows intact, so even branching recursion can loop on its tail calls.
         (if (and (not (fn-code f)) (or (load8 OPENING 0) (not (or (load8 t 48) (& (fn-notes f) NONTAIL-SELF) (own-walk? f)))) (not (& (fn-notes f) OWNS))) (self-words t) 0))
    (if (and at (& (load8 at 0) LOOPS-ITSELF)) (cycle t -1 0 n at 0 0)
      (do (store8 t 32 0) (walk t 0 n 0)))))
(def (self-again t c)
  (rec go (k 0) (if (< k (call-n c)) (do (set-value t k (given-in c k)) (go (+ k 1)))))
  (again t (load8 t 32)))

;; A family member may select any earlier function when bound. Each earlier
;; body needs this walk once, even if it leads to another member.
(room MIXED-TO 8)
(def (mix-before n)
  (rec go ()
    (let (k (max FIRST-OWN (load8 MIXED-TO 0)))
      (if (< k n) (do (store8 MIXED-TO 0 (+ k 1)) (if (fn-count (fn k)) (mixed k)) (go))))))
;; MIXED: function n is mixed after all that it calls. What a function calls that makes a new object can only be there to make room for it.
;; ROWS-DONE starts over on every projection. One request can bind and open several bodies.
(room MIX-VISITS 8)
(def (mix-cost event n f)
  (store8 MIX-VISITS 0 (+ (load8 MIX-VISITS 0) (load8 ROWS-DONE 0)))
  (let (rows (fn-count f) regs (fn-registers f))
    (if (> rows ROW-BUDGET) (over-budget "mix function, rows, limit\n" n rows ROW-BUDGET))
    (if (> regs REGISTER-BUDGET) (over-budget "mix function, registers, limit\n" n regs REGISTER-BUDGET))
    (if (load8 COST-FD 0) (record-cost event n (load8 ROWS-DONE 0) rows regs))))
(given MIX-CYCLE 65536)
;; What the terms of a rule name is called where they are read, so it is mixed first.
(def (terms-mixed at end)
  (if (< at end)
    (let (w (load8 at 0) g (term-number w))
      (do (if (and (= (term-kind w) TERM-FUNCTION) (= (load1 (+ MIX-CYCLE g) 0) 0)) (mixed g))
          (terms-mixed (+ at 8) end)))))
(def (mixed n)
  (let (f (fn n))
    (if (= (load1 (+ MIX-CYCLE n) 0) 0)
      (do
        (store1 (+ MIX-CYCLE n) 0 1)
        (if (member? n) (mix-before n))
        (if (& (fn-notes f) MAKES) (effect! n MOVING))
        (let (cyc (rec go (i 0 cyc 0)
                    (if (>= i (fn-count f)) cyc
                      (let (r (row-at (fn-rows f) i) g (callee r))
                        (if g
                          (do (if (& (fn-notes f) MAKES) (effect! g MOVING))
                              (if (= (load1 (+ MIX-CYCLE g) 0) 1) (go (+ i 1) 1)
                                (do (mixed g) (go (+ i 1) (or cyc (if (>= (load1 (+ MIX-CYCLE g) 0) 3) 2 0))))))
                          (go (+ i 1) cyc))))))
          (if (rule? f) (let (at (pointer (load8 (fn-constants f) 0))) (terms-mixed (+ at 8) (behind-term at))))
          (residual f f 0 0)
          (store4 f 44 0)
          (store1 (+ MIX-CYCLE n) 0 (case cyc 0 2 1 3 4))
          (if (and (= (fn-result f) VAL) (not (what-given f))) (gives-opened n))
          (mix-cost 1 n f))))))

(rare (clear-givens)
  (store8 BARE 0 0)
  (clear-bytes GIVEN 64)
  (clear-bytes GIVEN-LAYOUT 64)
  (store8 GIVEN-RANGES 0 0))

;; What function n is printed from: X gets its rows with the forms opened.
(def (forms-opened n x) result
  (clear-givens)
  (store8 WILL-OPEN 0 0)
  (copy8 x (fn n) (/ FN 8))
  (store8 OPENING 0 1) (let (opened (residual (fn n) x 0 0)) (store8 OPENING 0 0) (mix-cost 2 n x) opened))
;; What function n gives shows often only with the forms opened, and who calls it is mixed next.
(def (gives-opened n)
  (let (f (fn n) mark (load8 OWN-AT 0) x (own FN))
    (store8 HELD-FORM 0 0) (forms-opened n x)
    (if (not (or (asks-form? f) (load8 HELD-FORM 0))) (gives-what f (fn-notes x)))
    (store8 HELD-FORM 0 0) (store8 OWN-AT 0 mark)))

;; Bind the first argument, leaving a callable function of the remaining ones.
;; The source stays intact, including when it is mix itself.
(given WILL-OPEN 8)
;; What code asks at its door holds until something writes there. Nobody reads this register, but a word behind it is known from the start: as long as that
;; stands, no call and no write came in between that could have reached the first word of an object.
(room AT-DOOR 8)
(def (as-at-door?) (let (x (load8 AT-DOOR 0)) (= (recall x 8 39) (+ x 1))))   ; itself: what a rare call ended and was read again is another one
(def (mix f value)
  (ensure-fn-ptr f)
  (if (or (not (fn-rows f)) (not (fn-params f))) (wrong "no open parameter to bind\n"))
  (let (n (function) out (fn n))
    (store2 out FN-ARITY (- (fn-params f) 1))
    (store4 out 40 (& (fn-notes f) 0x300))
    (residual f out 1 value)
    (mix-cost 3 n out) n))
;; With no destination the walk ends at its result facts.
(given REPLACED 8)       ; where the rows lie that nobody needs once this walk is over: its own take their place
(given UNREAD-ARGS 65536)
(def (strip-unread-in rows count self-n self-alt own-mask)
  (rec go (i 0)
    (if (< i count)
      (let (r (row-at rows i))
        (if (and (= (row-op r) 9) (not (gets-code? (fn (row-a r)))))
          (let (mask (if (and self-n (or (= (row-a r) self-n) (= (row-a r) self-alt))) own-mask (load1 UNREAD-ARGS (row-a r))))
            (if mask
              (rec each (k 0)
                (if (< k (min (row-b r) 8))
                  (do (if (& mask (<< 1 k)) (store2 (row-at rows (+ i 1 (/ k 3))) (case (% k 3) 0 2 1 4 6) NONE)) (each (+ k 1))))))))
        (go (+ i (row-width r)))))))
(def (strip-unread-args) (strip-unread-in (row 0) (rows) 0 0 0))
;; The walk is over, or given up (GIVES-UP): nothing that it kept is asked again.
(def (walk-ended) (do (undo 0) (store8 SPACE-AT 0 0) (store8 ROUGHLY 0 0)))
(def (mix-given-up) (do (walk-ended) (store8 OPENING 0 0) (store8 WILL-OPEN 0 0)))
(def (walked-through f out bound value)
  (store8 LEAVER 8 0)
  (clear-bytes CONSTANTS (<< 2 CONSTANT-BITS)) (store8 EQUAL-START 0 (min 32768 (>> (most-done) 4)))
  (start)
  (store8 LAST-LIMIT 0 0) (store8 LAST-BOUND 0 0) (store8 HELD 0 0) (store8 BOUND 0 bound) (store8 FORMS 0 (if (or bound (and (= f out) (= (& (fn-notes f) MEMBER) MEMBER))) (form-table) 0)) (store8 BELIEFS 0 0) (store8 BELIEF-AT 0 0) (store8 GENERAL 0 0) (store8 WISHES 0 0)
  (store8 ROWS-DONE 0 0) (store8 UNPARTED 0 0) (store8 SAID-AT 0 0) (store8 SPACE-AT 0 0) (store8 LOOPS 0 0) (store8 GOAL 0 0) (store8 ARRIVED-AT 0 0) (store8 LIMIT 0 60000) (store8 TOO-MANY 0 0) (store8 RESULT-LO 0 HIGHEST) (store8 RESULT-HI 0 LOWEST) (store8 RESULT-WHAT 0 -1)
  (let (t (do (clear-bytes KEPT-CLOSED (* 8 MANY-CLOSED)) (space 64)) registers (fn-places f) cells (space (* 8 registers)))
    ;; The residual arguments must precede the static constant.
    (rec go (i bound)
      (if (< i registers)
        (let (x (if (< i (fn-params f))
                  (let (g (+ (fn-facts f) (* i FACT)) b (given-range f i) s (load8 (+ GIVEN (<< i 3)) 0))
                    (+ (if (and (load8 BARE 0) (certain s)) (let (r (fresh-register (plain-kind (certain s)) 8)) (if (= (fact-lo b) (fact-hi b)) r (ranged! r (fact-lo b) (fact-hi b)))) (being! (ranged! (fresh-register (said-kind g) 8) (fact-lo b) (fact-hi b)) s)) 1)) 0))
          (store8 (+ cells (* 8 i)) 0 x)
          (if (and x (< i 8) (load8 EXAMPLES 0)) (store8 (example-at (- x 1)) 0 (load8 (+ GIVEN-EXAMPLES (<< i 3)) 0)))
          (go (+ i 1)))))
    (rec go (i bound)
      (if (and (< i 8) (< i (fn-params f)))
        (let (raw (load8 (+ GIVEN-LAYOUT (<< i 3)) 0) lay (& raw -2) x (load8 (+ cells (* 8 i)) 0))
          ;; An argument that may be nil has no memory that could be loaded again.
          (if (and x (> (lo (- x 1)) 0)) (do (if lay (remember (- x 1) 8 19 (const lay INT)))
                    (if (& raw 1) (do (remember (- x 1) 24 39 (const 0 VAL)) (remember (- x 1) 6 17 (const 0 INT))))))
          (go (+ i 1)))))
    (if (load8 HEARD 0) (let (x (fresh-register VAL 8)) (do (store8 AT-DOOR 0 x) (remember x 8 39 x))))
    (rec go (i 0) (if (< i 8) (do (if (and (load8 BARE 0) (certain (load8 (+ GIVEN (<< i 3)) 0))) (store8 (+ cells (* 8 i)) 0 (let (s (certain (load8 (+ GIVEN (<< i 3)) 0)) b (given-range f i)) (+ (as-form s (if (= (fact-lo b) (fact-hi b)) (const (fact-lo b) (plain-kind s)) (- (load8 (+ cells (* 8 i)) 0) 1))) 1)))) (go (+ i 1)))))
    (if bound (store8 cells 0 (+ (const value (fact-kind (fn-facts f))) 1)))
    (store8 t 0 f) (store8 t 8 cells) (store8 t 16 (space 8)) (store8 t 24 0)
    (store8 (load8 t 16) 0 0)
    (store8 t 56 0) (store8 t 40 (if bound (load8 cells 0) (rule? f) TERMS 0)) (store8 t 48 (= (& (fn-notes f) MEMBER) MEMBER))
    (if (load8 FORMS 0) (rec go (i 0) (if (< i (fn-params f)) (let (x (load8 (+ cells (* 8 i)) 0)) (do (if (and x (not (formed (- x 1))) (not (known (- x 1)))) (said (- x 1))) (go (+ i 1)))))))
    (rough-made f)
    (enter t))
  (walk-ended)
  (if (load8 BOUND 0) (constants-first))
  (let (skip (load8 WILL-OPEN 0) out (if (walked-out?) 0 out))
    (store8 WILL-OPEN 0 0)
    (if (and out (not skip)) (do (overwritten-first) (undo 0)))
    (if (and (load8 TOO-MANY 0) (not (walked-out?))) (no-room-for-one "specialization exceeded the row limit\n"))
    (if out
      (let (n (if (= f out) (number-of-fn f) 0))   ; the rows that made an object say more of it than those that they become
        (if n (effect! n (effect-in f)))
        (if (not skip)
          (let (mark (load8 OWN-AT 0))   ; what these passes need for themselves lies where the walk had its notes
            (do (store8 OWN-AT 0 (- SPACE OWN)) (nested) (alone-here) (if (load8 REPLACED 0) (strip-unread-args)) (only-needed out) (float-moves (fn-params out)) (offsets-moved (fn-params out)) (if (load8 REPLACED 0) (do (idle-masks (fn-params out)) (copies-joined))) (store8 OWN-AT 0 mark))))
        (if (load8 REPLACED 0) (store8 OWN-AT 0 (- (load8 REPLACED 0) OWN)))
        (finish out (not (or skip (load8 OPENING 0))))
        (store8 out 48 (load8 RESULT-LO 0)) (store8 out 56 (load8 RESULT-HI 0))   ; the first above the second: it never comes back
        (if n (effect! n (effect-in f)))
        (note out (let (s (load8 RESULT-WHAT 0)) (if (or (= s NOT-SEEN) (> s 255)) 0 (<< (& (- 0 s) 0xffff) 16))))))
    out))
;; A function that long isn't walked through by who may give up: that would take longer than it saves. Its rows are printed as they are.
(def (residual f out bound value) result
  (if (and (load8 GIVES-UP 0) (> (fn-count f) MOST-MIXED)) (do (copy8 out f (/ FN 8)) out) (walked-through f out bound value)))
;; A WRITE THAT NOBODY READS goes: whatever way goes on from it writes the same place again first. Walks the rows backward with the places that are
;; written on every way from here before anything may read them, each like an entry of what is known of memory.
(def MOST-WRITES 32)
(def WRITES TURNS-8)
(def (wrote-at s i) (+ s 8 (* 40 i)))
(def (places-kept) (let (n (+ 8 (* 40 (load8 WRITES 0))) s (space n)) (do (copy s WRITES n) s)))
(def (places-back s) (copy WRITES s (+ 8 (* 40 (load8 s 0)))))
;; Only the places for which IS says so stay.
(def (places-where is x)
  (rec go (i 0 n 0)
    (if (= i (load8 WRITES 0)) (store8 WRITES 0 n)
      (go (+ i 1) (if (call is (wrote-at WRITES i) x) (do (if (!= i n) (copy (wrote-at WRITES n) (wrote-at WRITES i) 40)) (+ n 1)) n)))))
(def (written-in? e s) (rec go (i 0) (and (< i (load8 s 0)) (let (o (wrote-at s i)) (or (and (= (load8 o 8) (load8 e 8)) (= (load8 o 16) (load8 e 16)) (>= (load8 o 24) (load8 e 24))) (go (+ i 1)))))))
;; The rows are final here, so an address may be followed through a copy into the sum it was made by.
(def (sum-behind r) (if (and (= (made-op r) 1) (= (made-op (made-a r)) 24)) (made-a r) r))
(def (not-read? e r) (let (x (sum-behind (row-a r)) base (base-of x) off (+ (added-of x) (row-b r)) in (nested? base))
  (not (meets (if in (root-of base) base) (if in (+ off (behind-root base)) off) (size (row-op r)) e))))
(def (not-on? e d) (!= (load8 e 8) d))
(closed (overwritten-first)
  (let (n (rows) mark (load8 SPACE-AT 0) behind (space (* 8 (+ n 1))) e (space 40))
    (store8 WRITES 0 0)
    (rec go (i (- n 1))
      (if (>= i 0)
        (let (r (row i) op (row-op r) d (row-d r))
          (do
            (case op
              4 (store8 (nth behind i) 0 (int (places-kept)))
              3 (let (s (places-kept)) (do (places-back (pointer (load8 (nth behind (row-place r)) 0))) (store8 (nth behind i) 0 (int s))))
              2 (places-where written-in? (load8 (nth behind (row-place r)) 0))
              7 (let (o (row (row-place r)) s (load8 (nth behind (if (= (row-op o) 5) (row-place o) (row-place r))) 0)) (if s (places-back (pointer s)) (store8 WRITES 0 0)))
              (0 5 11 13 51 53 60 O-HAPPENS GONE) 0
              (if (stores op)
                    (do (store8 e 0 1) (store8 e 8 (base-of (row-a r))) (store8 e 16 (+ (added-of (row-a r)) (row-b r))) (store8 e 24 (- op 4))
                        (if (written-in? e WRITES) (store2 r 0 GONE)
                          (< (load8 WRITES 0) MOST-WRITES) (do (copy (wrote-at WRITES (load8 WRITES 0)) e 40) (store8 WRITES 0 (+ (load8 WRITES 0) 1)))))
                (loads op) (places-where not-read? (int r))
                (and (callee r) (works-out? (callee r))) 0
                (not (or (= op 1) (two op) (one op))) (store8 WRITES 0 0)))
            (if (writes op)
              (if (= op 1) (rec on (k 0) (if (< k (load8 WRITES 0)) (let (e (wrote-at WRITES k)) (do (if (= (load8 e 8) d) (do (store8 e 8 (base-of (row-a r))) (store8 e 16 (+ (load8 e 16) (added-of (row-a r)))))) (on (+ k 1))))))
                (places-where not-on? d)))
            (go (- i 1))))))
    (store8 SPACE-AT 0 mark)))
;; AN OBJECT THAT NOBODY ELSE GETS needs no memory, as a struct of C that lies in registers: each of its words is a register then. Where a new object is
;; made shows in the rows as a question for room, with a call of the collector if there is none. All that is done with the object must be reads and writes of
;; its words. What only another such object holds may go too, once that is gone.
(def ALONE-SIZE 56)
(room ALONE ALONE-SIZE)         ; of each register how often it is written, 1 + the object it stands for, 1 + the object whose making gives it; the objects; how many; the one being made; one past last read
(def MOST-WORDS 32)
(def OBJECT (+ 40 (* 8 MOST-WORDS)))   ; its first row, 1 if somebody else gets it, the last row of its making, parent object id (0 = root), written-mask, from 40 on of each word: 1 read, 2 a value, 4 a number, 8 not only floats, + 256 * (1 + register)
(def (alone-writes d) (nth (load8 ALONE 0) d))
(def (alone-owner d) (load8 (nth (load8 ALONE 8) d) 0))
(def (alone-made d) (load8 (nth (load8 ALONE 16) d) 0))
(def (alone-reads d) (load8 (nth (load8 ALONE 48) d) 0))
(closed (alone-read d i) (store8 (nth (load8 ALONE 48) d) 0 (+ i 1)))
(closed (dead-before? j1 j2 d)
  (rec go (k (+ j1 1) depth 0)
    (if (= k j2) (= depth 0)
      (let (r (row k) op (row-op r))
        (if (= op GONE) (go (+ k 1) depth)
          (or (= op 14) (reads-reg? r d)) 0
          (or (= op 2) (= op 5)) (go (+ k 1) (+ depth 1))
          (= op 3) (and (> depth 0) (go (+ k 1) depth))
          (= op 4) (and (> depth 0) (go (+ k 1) (- depth 1)))
          (or (= op 6) (= op 7)) (and (> depth 0) (> (row-place r) j1) (< (row-place r) j2) (go (+ k 1) depth))
          (go (+ k 1) depth))))))
(def (alone-object c) (+ (load8 ALONE 24) (* (- c 1) OBJECT)))
(def (alone-word c r) (+ (alone-object c) 40 (row-b r)))
(def (alone-root c) (if (= c 0) 0 (let (p (load8 (alone-object c) 24)) (if p p c))))
(def (alone-not c) (if c (let (r (alone-root c)) (do (store8 (alone-object c) 8 1) (store8 (alone-object r) 8 1)))))
(def (alone-leaks r x) (let (c (alone-root (alone-owner r))) (do (alone-not c) (if (and (alone-made r) (!= (alone-made r) (load8 ALONE 40)) (not (known r))) (alone-not (alone-made r))))))
;; Straight-line path from end of allocation (exclusive) to merge move mv-i (exclusive) without touching p or looping/throwing.
(closed (alone-straight? c mv-i p)
  (rec go (k (+ (load8 (alone-object c) 16) 1) depth 0)
    (if (= k mv-i) (= depth 0)
      (> k mv-i) 0
      (let (r (row k) op (row-op r))
        (if (= op GONE) (go (+ k 1) depth)
          (or (and (callee r) (not (rare (callee r)))) (= op 8) (= op 10) (= op 12) (= op 14) (= op 15) (reads-reg? r p)) 0
          (or (= op 2) (= op 5)) (go (+ k 1) (+ depth 1))
          (= op 3) (and (> depth 0) (go (+ k 1) depth))
          (= op 4) (and (> depth 0) (go (+ k 1) (- depth 1)))
          (= op O-AGAIN) 0
          (= op O-LEAVE) (and (> depth 0) (> (row-place r) (load8 (alone-object c) 16)) (< (row-place r) mv-i) (go (+ k 1) depth))
          ;; A conditional store cannot prove that every new object initializes the word.
          (and (= depth 0) (= op O-STORE8) (= (alone-owner (row-a r)) c))
            (let (o (alone-object c)) (store8 o 32 (| (load8 o 32) (<< 1 (>> (row-b r) 3)))) (go (+ k 1) depth))
          (go (+ k 1) depth))))))
;; Propagate alone-owner across single-write O-MOVE copies.
(closed (alone-prop n)
  (rec go (i 0 changed 0)
    (if (>= i n) changed
      (let (r (row i) op (row-op r))
        (if (and (= op 1) (alone-owner (row-a r)) (= (load8 (alone-writes (row-d r)) 0) 1) (= (alone-owner (row-d r)) 0))
          (do (store8 (nth (load8 ALONE 8) (row-d r)) 0 (alone-owner (row-a r))) (go (+ i 1) 1))
          (go (+ i 1) changed))))))
;; A fresh allocation and all its copies must end at the move into the loop register.
;; Thus two live loop registers can never share an allocation.
(closed (alone-merges n last)
  (do
    (rec prop (k 0) (if (and (< k 4) (alone-prop n)) (prop (+ k 1))))
    (let (nregs (+ (load8 REGISTERS 0) 1) bytes (* 8 (+ (load8 REGISTERS 0) 1)) cand (space bytes))
      (do
        (clear-bytes cand bytes)
        (clear-bytes last bytes)
        (rec uses (d 0)
          (if (< d nregs)
            (let (c (alone-owner d) at (nth last c))
              (if c (store8 at 0 (max (load8 at 0) (alone-reads d))))
              (uses (+ d 1)))))
        (rec scan (i 0)
          (if (< i n)
            (let (r (row i) op (row-op r))
              (do
                (if (and (!= op GONE) (writes op))
                  (let (p (row-d r) cur (load8 (nth cand p) 0))
                    (if (and (alone-reads p) (> (load8 (alone-writes p) 0) 1) (= (alone-owner p) 0) (!= cur -1))
                      (if (!= op 1) (store8 (nth cand p) 0 -1)
                        (= (row-a r) p) 0
                        (let (c (alone-owner (row-a r)))
                          (if (and c (= (+ i 1) (load8 (nth last c) 0))
                                   (or (= cur 0) (<= (load8 (nth last cur) 0) (load8 (alone-object c) 0)))
                                   (alone-straight? c i p))
                            (store8 (nth cand p) 0 c)
                            (store8 (nth cand p) 0 -1)))))))
                (scan (+ i 1))))))
        ;; Only a fully checked register can join its disjoint objects.
        (rec apply (i 0)
          (if (< i n)
            (let (r (row i) p (row-d r))
              (if (and (= (row-op r) O-MOVE) (!= (row-a r) p) (> (load8 (nth cand p) 0) 0))
                (let (root (load8 (nth cand p) 0) c (alone-owner (row-a r)))
                  (if (!= c root) (store8 (alone-object c) 24 root))
                  (store8 (nth (load8 ALONE 8) p) 0 root)))
              (apply (+ i 1)))))))))
;; The block at row i asks if there is room: one way is a rare call that makes some, the other moves the end of what is in use, and both give register d. The first
;; write behind it goes through d and writes a header, so what d holds is a new object. Gives d, or -1.
(def (makes-one i)
  (if (!= (row-op (row i)) 5) -1
    (let (end (row-place (row i)))
      (rec go (k (+ i 1) room -1 d -1)
        (if (>= k end) (if (and (>= d 0) (gets-header d (+ end 1))) d -1)
          (let (r (row k) op (row-op r) g (callee r))
            (if g (if (and (< room 0) (rare g)) (go (behind k r) (row-d r) d) -1)
              (and (= op 1) (or (= (row-a r) room) (= (row-a r) d))) (go (+ k 1) room (row-d r))
              (stores op) (if (known (row-a r)) (go (+ k 1) room d) -1)
              (or (= op 5) (= op 6) (= op 8) (= op 10) (= op 12) (= op 15) (and (= op 7) (!= (row-place r) i))) -1
              (go (+ k 1) room d))))))))
(def (gets-header d k)
  (rec go (k k)
    (and (< k (rows))
      (let (r (row k) op (row-op r))
        (if (stores op) (and (= op 23) (= (row-a r) d) (= (row-b r) 0))
          (and (not (callee r)) (not (u< (- op 2) 7)) (not (= op 10)) (not (= op 12)) (not (= op 15)) (go (+ k 1))))))))
(def (alone-here) (let (mark (load8 SPACE-AT 0) again (alone-round)) (do (store8 SPACE-AT 0 mark) (if again (alone-here)))))
(closed (alone-round)
  (let (n (rows) first (rec any (i 0) (if (>= i n) -1 (>= (makes-one i) 0) i (any (+ i 1)))))
    (if (< first 0) 0
      (let (bytes (* 8 (+ (load8 REGISTERS 0) 1)) at (space (* 5 bytes)) used (+ at (* 3 bytes)) last (+ at (* 4 bytes)))
        (do
          (clear-bytes at (* 5 bytes))
          (store8 ALONE 0 at) (store8 ALONE 8 (+ at bytes)) (store8 ALONE 16 (+ at (* 2 bytes))) (store8 ALONE 32 0) (store8 ALONE 40 0) (store8 ALONE 48 used)
          (rec go (i 0)
            (if (< i n)
              (let (r (row i) op (row-op r))
                (do
                  (if (!= op GONE) (reads r alone-read i))
                  (if (and (!= op GONE) (writes op))
                    (let (d (row-d r) prev (load8 (nth last d) 0))
                      (do
                        (if (and prev (= op 1) (!= (row-a r) d) (dead-before? (- prev 1) i d))
                          (store2 (row (- prev 1)) 0 GONE)
                          (store8 (alone-writes d) 0 (+ (load8 (alone-writes d) 0) 1)))
                        (store8 (nth last d) 0 (if (or (= op 0) (= op 1)) (+ i 1) 0)))))
                  (go (+ i 1))))))
          ;; Ignore copies with no readers when taking last uses.
          (clear-bytes last bytes)
          (store8 ALONE 48 last)
          (rec rd (i 0)
            (if (< i n)
              (let (r (row i))
                (do (if (and (!= (row-op r) GONE) (or (!= (row-op r) O-MOVE) (load8 (nth used (row-d r)) 0))) (reads r alone-read i))
                    (rd (+ i 1))))))
          (store8 ALONE 24 (space 0))
          (rec go (i first)
            (if (< i n)
              (let (d (makes-one i))
                (do
                  (if (and (>= d 0) (= (load8 (alone-writes d) 0) 2))
                    (let (c (+ (load8 ALONE 32) 1) o (space OBJECT) end (row-place (row i)))
                      (do (clear-bytes o OBJECT) (store8 ALONE 32 c) (store8 o 0 i) (store8 o 16 end) (store8 (nth (load8 ALONE 8) d) 0 c)
                          (rec in (k i) (if (< k end) (let (r (row k)) (do (if (and (writes (row-op r)) (not (alone-owner (row-d r)))) (store8 (nth (load8 ALONE 16) (row-d r)) 0 c)) (in (+ k 1)))))))))
                  (go (+ i 1))))))
          (if (load8 ALONE 32) (do (alone-merges n used) (alone-seen n) (alone-words) (alone-written n)) 0))))))
(closed (alone-seen n)
  (rec go (i 0 end 0 next 1)
    (if (< i n)
      (let (r (row i) op (row-op r) c0 (if (or (loads op) (stores op) (= op 1)) (alone-owner (row-a r)) 0) c (alone-root c0) o (begun-at i next))
        (do
          (if o (store8 ALONE 40 o) (and (load8 ALONE 40) (> i end)) (store8 ALONE 40 0))
          (if (= op GONE) 0
            ;; Only copies accounted for before joining may share the object's words.
            (and c (= op 1)) (if (and (alone-reads (row-d r)) (!= (alone-root (alone-owner (row-d r))) c)) (alone-not c))
            (and c (< (row-b r) (* 8 MOST-WORDS)) (= (& (row-b r) 7) 0) (or (= op 19) (= op 39)) (row-b r)) (alone-says c r (if (= op 39) 3 1))
            (and c (< (row-b r) (* 8 MOST-WORDS)) (= (& (row-b r) 7) 0) (= op 23))
              (do (alone-leaks (row-d r) 0)
                  (if (known (row-d r)) 0 (alone-says c r (if (= (kind (row-d r)) VAL) 2 (= (kind (row-d r)) INT) 12 4))))
            (and c (< (row-b r) (* 8 MOST-WORDS)) (u< (- op 20) 3))
              (do (alone-leaks (row-d r) 0) (let (w (+ (alone-object c) 40 (& (row-b r) -8))) (store8 w 0 (| (load8 w 0) 16))))
            (not (and (= op 24) (load8 ALONE 40) (= (alone-owner (row-a r)) (load8 ALONE 40)))) (reads r alone-leaks 0))
          (go (+ i 1) (if o (load8 (alone-object o) 16) end) (if o (+ next 1) next)))))))
;; The object whose making begins at row i, if it is the next one, or 0.
(def (begun-at i next) (if (and (<= next (load8 ALONE 32)) (= (load8 (alone-object next) 0) i)) next 0))
(def (alone-says c r bits) (let (w (alone-word c r)) (store8 w 0 (| (load8 w 0) bits))))
;; Each word that is read gets a register, if all that is written there is of one form.
(def (alone-words)
  (let (count (load8 ALONE 32))
    (do
      (rec esc (c count)
        (if c (let (o (alone-object c) r (alone-root c)) (do (if (load8 o 8) (store8 (alone-object r) 8 1)) (esc (- c 1))))))
      (rec cov (c count)
        (if c
          (let (o (alone-object c) r (alone-root c))
            (do (if (and (!= r c) (not (load8 (alone-object r) 8)))
                  (let (ro (alone-object r) wm-c (load8 o 32) wm-r (load8 ro 32))
                    (rec wk (k 1)
                      (if (< k MOST-WORDS)
                        (do (if (and (& (load8 (+ ro 40 (* 8 k)) 0) 1) (or (= (& wm-c (<< 1 k)) 0) (= (& wm-r (<< 1 k)) 0)))
                              (store8 ro 8 1))
                            (wk (+ k 1)))))))
                (cov (- c 1))))))
      (rec go (c count)
        (if c
          (let (o (alone-object c))
            (do
              (if (and (= (load8 o 24) 0) (not (load8 o 8)))
                (do
                  (rec each (k 0) (if (< k MOST-WORDS) (let (w (load8 (+ o (* 8 k)) 40)) (do (if (and (& w 1) (or (& w 16) (and (& w 2) (& w 4)))) (store8 o 8 1)) (each (+ k 1))))))
                  (if (not (load8 o 8))
                    (rec each (k 0) (if (< k MOST-WORDS) (let (p (+ o 40 (* 8 k)) w (load8 p 0)) (do (if (& w 1) (store8 p 0 (<< (+ 1 (fresh-register (if (& w 2) VAL (= (& w 12) 4) NUM INT) 9)) 8))) (each (+ k 1)))))))))
              (go (- c 1)))))))))
(def (alone-written n)
  (rec go (i 0 end -1 any 0 next 1)
    (if (>= i n) any
      (let (r (row i) op (row-op r) c (if (or (loads op) (stores op) (= op 1)) (alone-root (alone-owner (row-a r))) 0) o (begun-at i next) next (if o (+ next 1) next) o (if (and o (load8 (alone-object (alone-root o)) 8)) 0 o) end (if o (load8 (alone-object o) 16) end))
        (do
          (if (and c (not (load8 (alone-object c) 8)))
                (if (= op 1) (if (or (= (alone-reads (row-d r)) 0) (= (alone-root (alone-owner (row-d r))) c)) (store2 r 0 GONE) 0)
                  (u< (- op 20) 3) (store2 r 0 GONE)
                  (let (w (>> (load8 (alone-word c r) 0) 8))
                    (if (stores op) (if w (row! r O-MOVE (- w 1) (row-d r) 0) (store2 r 0 GONE)) (row! r O-MOVE (row-d r) (- w 1) 0))))
              (and (<= i end) (or (= op O-ARGS) (stores op) (callee r) (u< (- op 2) 6))) (store2 r 0 GONE))
          (go (+ i 1) end (or any (!= o 0)) next))))))

;; A VAL register that only carries 64-bit floats between NUM registers (via O-MOVE / float O-CONST)
;; never holds a heap pointer; promoting its kind to NUM eliminates redundant fmov x <-> d round-trips.
(def (fbget base i) (load1 (pointer (+ base i)) 0))
(def (fbset base i v) (store1 (pointer (+ base i)) 0 v))
(closed (float-ban x ok) (fbset ok x 0))
(def (float-move-step r ok seen)
  (let (d (row-d r) a (row-a r))
    (if seen
      (let (sd (or (= (kind d) NUM) (fbget seen d)) sa (or (= (kind a) NUM) (fbget seen a))
            nd (and (fbget ok d) (= (fbget seen d) 0) sa) na (and (fbget ok a) (= (fbget seen a) 0) sd))
        (do (if nd (fbset seen d 1)) (if na (fbset seen a 1)) (or nd na)))
      (let (od (fbget ok d) oa (fbget ok a)
            bd (and od (!= (kind a) NUM) (= oa 0)) ba (and oa (!= (kind d) NUM) (= od 0)))
        (do (if bd (fbset ok d 0)) (if ba (fbset ok a 0)) (or bd ba))))))
(def (float-prop n ok seen clear-on-lim nregs)
  (rec prop (round 0)
    (let (changed
          (rec go (i 0 ch 0)
            (if (>= i n) ch
              (let (r (row i) op (row-op r))
                (go (+ i 1) (if (or (= op 1) (= op 54)) (or (float-move-step r ok seen) ch) ch))))))
      (if changed (if (< round 8) (prop (+ round 1)) (if clear-on-lim (clear-bytes (pointer ok) nregs)))))))
(closed (float-moves params)
  (let (n (rows) nregs (load8 REGISTERS 0) mark (load8 SPACE-AT 0))
    (if (= nregs 0) 0
      (let (ok (int (space nregs)) seen (int (space nregs)))
        (do
          (rec init (r 0)
            (if (< r nregs)
              (do (fbset ok r (and (>= r params) (!= (kind r) NUM)))
                  (fbset seen r 0)
                  (init (+ r 1)))))
          (rec p1 (i 0)
            (if (< i n)
              (let (r (row i) op (row-op r))
                (do
                  (if (= op GONE) 0
                    (or (= op 1) (= op 54))
                      (let (d (row-d r) a (row-a r))
                        (do (if (and (fbget ok d) (!= (kind a) NUM) (= (fbget ok a) 0)) (fbset ok d 0))
                            (if (and (fbget ok a) (!= (kind d) NUM) (= (fbget ok d) 0)) (fbset ok a 0))))
                    (= op 0)
                      (let (d (row-d r) idx (| (row-a r) (<< (row-b r) 16)) v (load8 (+ POOL (* 8 idx)) 0))
                        (if (not (u< v (<< 0xfff8 48))) (fbset ok d 0)))
                    (do (if (writes op) (fbset ok (row-d r) 0))
                        (reads r float-ban ok)))
                  (p1 (+ i 1))))))
          (if (rec any-ok (r params) (if (>= r nregs) 0 (fbget ok r) 1 (any-ok (+ r 1))))
            (do
              (float-prop n ok 0 1 nregs)
              (float-prop n ok seen 0 nregs)
              (rec p4 (r 0)
                (if (< r nregs)
                  (do (if (and (fbget ok r) (fbget seen r)) (kind! r NUM))
                      (p4 (+ r 1)))))
              (rec p5 (i 0)
                (if (< i n)
                  (let (r (row i))
                    (do (if (and (= (row-op r) 54) (= (kind (row-d r)) NUM) (= (kind (row-a r)) NUM)) (store2 r 0 1))
                        (p5 (+ i 1))))))))
          (store8 SPACE-AT 0 mark))))))
;; Is what register a holds behind row i the object that a call right before has made?
(def (just-made f i a)
  (and (>= i 0)
    (let (r (row-at (fn-rows f) i) op (row-op r))
      (if (u< (- op 3) 6) 0 (or (not (writes op)) (!= (row-d r) a)) (just-made f (- i 1) a) (= op 1) (just-made f (- i 1) (row-a r))
        (and (callee r) (& (fn-notes (fn (callee r))) MAKES) 1)))))
(room IN-STONE (/ MOST-STONE 8))
(given BARE 8)
(room EFFECTS (* 8 65536))
