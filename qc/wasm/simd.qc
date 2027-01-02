;; OPERATIONS ON 128 BITS. A value is two words, and one definition says what each word of the result is, lane for lane, from up to three words A B C that lie in
;; registers: so an operation is a row like any on numbers. K: the size of a lane, 2^K bytes.
(use "wasm/memory.qc")
(def (lane-at k i) (<< i (+ k 3)))
(def (lane-u w k i) (let (v (>> w (lane-at k i))) (if (= k 3) v (& v (- (<< 1 (<< 8 k)) 1)))))
(def (lane-s w k i) (sx (>> w (lane-at k i)) (<< 8 k)))
(def (lane-of w k i signed) (if signed (lane-s w k i) (lane-u w k i)))
(def (clipped x lo hi) (if (< x lo) lo (< hi x) hi x))
(def (fitted x k signed) (let (bits (<< 8 k) top (<< 1 (- bits 1))) (if signed (clipped x (- 0 top) (- top 1)) (clipped x 0 (- (* 2 top) 1)))))
(def (scalar op x y) (call (+ (entry-of NUM-DOES) (- op FIRST-NUM)) x y))
(def (dot a b i n k) (if n (+ (* (lane-s a k i) (lane-s b k i)) (dot a b (+ i 1) (- n 1) k)) 0))
;; How one lane of whole numbers compares: eq ne lt_s lt_u gt_s gt_u le_s le_u ge_s ge_u
(def (lanes-compared how k i p q)
  (let (signed (or (< how 2) (= (& how 1) 0)) a (lane-of p k i signed) b (lane-of q k i signed))
    (- 0 (case (>> how 1) 0 (if how (!= a b) (= a b)) 1 (< a b) 2 (< b a) 3 (<= a b) (<= b a)))))
;; Operations that whole numbers of each size have, 32 to a size.
(def (whole-lane how k i p q)
  (let (a (lane-u p k i) as (lane-s p k i) b (lane-u q k i) bs (lane-s q k i) half (- k 1) many (>> 8 k) shift (& q (- (<< 8 k) 1)))
    (case how
      0 (if (< as 0) (- 0 as) as) 1 (- 0 a) 2 (if (= k 0) (ones a) (fitted (>>> (+ (* as bs) 16384) 15) 1 1))
      (5 6) (fitted (if (< i (>> many 1)) (lane-s p (+ k 1) i) (lane-s q (+ k 1) (- i (>> many 1)))) k (= how 5))
      (7 8 9 10) (lane-of p half i (< how 9))
      11 (<< a shift) 12 (>>> as shift) 13 (>> a shift)
      14 (+ a b) 15 (fitted (+ as bs) k 1) 16 (fitted (+ a b) k 0) 17 (- a b) 18 (fitted (- as bs) k 1) 19 (fitted (- a b) k 0)
      21 (* a b) 22 (min as bs) 23 (min a b) 24 (max as bs) 25 (max a b) 26 (dot p q (* 2 i) 2 1) 27 (>> (+ a b 1) 1)
      (* (lane-of p half i (< how 30)) (lane-of q half i (< how 30))))))
(def (pair-added w k i signed) (+ (lane-of w (- k 1) (* 2 i) signed) (lane-of w (- k 1) (+ (* 2 i) 1) signed)))
(def (fused op k i sign a b c) (let (add (+ op 1) n (lane-u a k i)) (scalar add (scalar (+ op 3) (if sign (^ n (<< 1 (- (<< 8 k) 1))) n) (lane-u b k i)) (lane-u c k i))))
(def (float-lane how k a b)
  (let (from (if (= k 2) 0x8b 0x99))
    (case how (0 1) (scalar (+ from how) a a) 3 (scalar (+ from 6) a a)
      10 (if (scalar (if (= k 2) 0x5d 0x63) b a) b a) 11 (if (scalar (if (= k 2) 0x5d 0x63) a b) b a)
      (scalar (+ from 3 how) a b))))
(def (simd-lane n k i a b c)
  (let (p (lane-u a k i) q (lane-u b k i))
    (if (or (= n 14) (= n 256)) (let (j (lane-u c 0 i)) (if (< j 8) (lane-u a 0 j) (< j 16) (lane-u b 0 (- j 8)) 0))
      (< n 21) (lane-u a k 0)
      (< n 65) (lanes-compared (% (- n 35) 10) k i a b)
      (< n 77) (- 0 (scalar (+ n 26) p q))
      (< n 83) (case n 77 (^ a -1) 78 (& a b) 79 (& a (^ b -1)) 80 (| a b) 81 (^ a b) (| (& a c) (& b (^ c -1))))
      (= n 94) (scalar 0xb6 (if i b a) 0)
      (= n 95) (scalar 0xbb (wrap a) 0)
      (< n 224)
        (case n (103 104 105 106) (scalar (- n -38) p p) 116 (scalar 0x9b p p) 117 (scalar 0x9c p p) 122 (scalar 0x9d p p) 148 (scalar 0x9e p p)
          (124 125 126 127) (pair-added a k i (= (& n 1) 0))
          (214 215 216) (lanes-compared (- n 214) k i a b) (217 218 219) (lanes-compared (* 2 (- n 215)) k i a b)
          (whole-lane (& n 31) k i a b))
      (< n 236) (float-lane (- n 224) 2 p q)
      (< n 248) (float-lane (- n 236) 3 p q)
      (case n
        (248 249 257 258) (scalar (+ 0xc5 (& (- n (if (< n 256) 248 257)) 1)) p 0)
        (250 251) (scalar (- n 72) p 0)
        (252 253 259 260) (scalar (+ 0xc7 (& (- n (if (< n 256) 252 259)) 1)) (if i b a) 0)
        (254 255) (scalar (- n 71) (wrap a) 0)
        (261 262) (fused 0x91 k i (= n 262) a b c) (263 264) (fused 0x9f k i (= n 264) a b c)
        (265 266 267 268) (| (& a c) (& b (^ c -1)))
        (269 270) (scalar (- n 119) p q) (271 272) (scalar (- n 107) p q)
        273 (whole-lane 2 1 i a b) 274 (dot a b (* 2 i) 2 0) (+ (dot a b (* 4 i) 4 0) (lane-s c 2 i))))))
;; The size of the lanes that operation N gives; where each bit is for itself, a word is one.
(def (simd-size n)
  (if (< n 21) (case n (13 14 15) 0 16 1 (17 19) 2 3) (< n 65) (/ (- n 35) 10) (< n 71) 2 (< n 84) 3 (< n 96) (- n 92)
    (< n 224) (case n (103 104 105 106) 2 (116 117 122 148) 3 (124 125) 1 (126 127) 2 (>> (- n 96) 5))
    (case n (254 255 263 264 265 266 267 268 271 272) 3 256 0 (273 274) 1 (if (and (>= n 236) (< n 248)) 3 2))))
;; PACKED. Where the machine has PACKS, most operations on lanes of up to 32 bits are one of its own for the whole word, or a few. K: as above. What isn't here goes lane by lane.
(def (lanes+ k a b) (int (case k 0 (i8x16+ a b) 1 (i16x8+ a b) (i32x4+ a b))))
(def (lanes- k a b) (int (case k 0 (i8x16- a b) 1 (i16x8- a b) (i32x4- a b))))
(def (lanes* k a b) (int (case k 1 (i16x8* a b) (i32x4* a b))))
(def (lanes= k a b) (int (case k 0 (i8x16= a b) 1 (i16x8= a b) (i32x4= a b))))
(def (lanes> k a b) (int (case k 0 (i8x16> a b) 1 (i16x8> a b) (i32x4> a b))))
(def (lanes-min k a b) (int (case k 0 (i8x16-min a b) 1 (i16x8-min a b) (i32x4-min a b))))
(def (lanes-minu k a b) (int (case k 0 (i8x16-minu a b) 1 (i16x8-minu a b) (i32x4-minu a b))))
(def (lanes-max k a b) (int (case k 0 (i8x16-max a b) 1 (i16x8-max a b) (i32x4-max a b))))
(def (lanes-maxu k a b) (int (case k 0 (i8x16-maxu a b) 1 (i16x8-maxu a b) (i32x4-maxu a b))))
(def (lanes+sat k a b) (int (case k 0 (i8x16+sat a b) (i16x8+sat a b))))
(def (lanes+satu k a b) (int (case k 0 (i8x16+satu a b) (i16x8+satu a b))))
(def (lanes-sat k a b) (int (case k 0 (i8x16-sat a b) (i16x8-sat a b))))
(def (lanes-satu k a b) (int (case k 0 (i8x16-satu a b) (i16x8-satu a b))))
(def (lanes-avg k a b) (int (case k 0 (i8x16-avg a b) (i16x8-avg a b))))
(def (lanes<< k a b) (int (case k 1 (i16x8<< a b) (i32x4<< a b))))
(def (lanes>> k a b) (int (case k 1 (i16x8>> a b) (i32x4>> a b))))
(def (lanes>>> k a b) (int (case k 1 (i16x8>>> a b) (i32x4>>> a b))))
(def (bits-turned x) (^ x -1))
(def (packed-compared how k a b)
  (case how 0 (lanes= k a b) 1 (bits-turned (lanes= k a b)) 2 (lanes> k b a) 3 (bits-turned (lanes= k (lanes-maxu k a b) a)) 4 (lanes> k a b) 5 (bits-turned (lanes= k (lanes-minu k a b) a))
    6 (bits-turned (lanes> k a b)) 7 (lanes= k (lanes-minu k a b) a) 8 (bits-turned (lanes> k b a)) (lanes= k (lanes-maxu k a b) a)))
;; The lanes of half the size in the lower half of A, each as one of size K.
(def (lanes-wide k a signed) (int (if (= k 1) (if signed (i8x16-wide a a) (i8x16-wideu a a)) (if signed (i16x8-wide a a) (i16x8-wideu a a)))))
(def (to-all k a) (* (lane-u a k 0) (case k 0 0x0101010101010101 1 0x0001000100010001 2 0x0000000100000001 1)))
(def (packed-whole how k a b)
  (let (by (& b (- (<< 8 k) 1)))
    (case how 0 (lanes-max k a (lanes- k 0 a)) 1 (lanes- k 0 a) (7 8) (lanes-wide k a 1) (9 10) (lanes-wide k a 0) 11 (lanes<< k a by) 12 (lanes>>> k a by) 13 (lanes>> k a by)
      14 (lanes+ k a b) 15 (lanes+sat k a b) 16 (lanes+satu k a b) 17 (lanes- k a b) 18 (lanes-sat k a b) 19 (lanes-satu k a b) 21 (lanes* k a b)
      22 (lanes-min k a b) 23 (lanes-minu k a b) 24 (lanes-max k a b) 25 (lanes-maxu k a b) 26 (int (i16x8-dot a b)) 27 (lanes-avg k a b)
      (lanes* k (lanes-wide k a (< how 30)) (lanes-wide k b (< how 30))))))
(def (has-packed-whole? how k)
  (case how (0 1 14 17 22 23 24 25) (< k 3) (7 8 9 10 28 29 30 31) (or (= k 1) (= k 2)) (11 12 13 21) (or (= k 1) (= k 2)) (15 16 18 19 27) (< k 2) 26 (= k 2) 0))
(def LANE-SIGNS 0x8000000080000000)
;; The smaller of two floats for each lane. The machine gives its second value where the two are equal or one is no number: so it is asked in both orders, and what is no number gets
;; the bits that all such results have.
(def (packed-min a b)
  (let (r (| (int (f32x4-min a b)) (int (f32x4-min b a))) none (int (f32x4-no r r)))
    (& (| r none) (^ (& (>> none 10) 0x003fffff003fffff) -1))))
(def (packed-float how a b)
  (case how 0 (& a (^ LANE-SIGNS -1)) 1 (^ a LANE-SIGNS) 3 (int (f32x4-sqrt a a)) 4 (int (f32x4+ a b)) 5 (int (f32x4- a b)) 6 (int (f32x4* a b)) 7 (int (f32x4/ a b))
    8 (packed-min a b) 9 (^ (packed-min (^ a LANE-SIGNS) (^ b LANE-SIGNS)) LANE-SIGNS) 10 (int (f32x4-min b a)) (int (f32x4-max b a))))
(def (packed-float-compared how a b) (int (case how 0 (f32x4= a b) 1 (f32x4!= a b) 2 (f32x4< a b) 3 (f32x4< b a) 4 (f32x4<= a b) (f32x4<= b a))))
(def (has-packed? n)
  (and PACKS (or (u< (- n 35) 36) (and (u< (- n 224) 12) (!= n 226)) (= n 250) (and (u< (- n 96) 96) (has-packed-whole? (& n 31) (>> (- n 96) 5)) (not (case n (124 125 126 127) 1 0))))))
(def (packed-word n a b)
  (if (< n 65) (packed-compared (% (- n 35) 10) (/ (- n 35) 10) a b) (< n 71) (packed-float-compared (- n 65) a b) (< n 224) (packed-whole (& n 31) (>> (- n 96) 5) a b)
    (= n 250) (int (f32x4-of a a)) (packed-float (- n 224) a b)))
(def (simd-does n a b c)
  (case n
    (15 16 17 19) (to-all (simd-size n) a)
    83 (!= (| a b) 0)
    (99 131 163 195) (let (k (>> (- n 96) 5)) (rec go (i 0) (or (= i (>> 8 k)) (and (!= (lane-u a k i) 0) (!= (lane-u b k i) 0) (go (+ i 1))))))
    (100 132 164 196) (let (k (>> (- n 96) 5) many (>> 8 k)) (rec go (i 0 sum 0) (if (= i many) sum (go (+ i 1) (| sum (<< (< (lane-s a k i) 0) i) (<< (< (lane-s b k i) 0) (+ i many)))))))
    (if (has-packed? n) (packed-word n a b) (and PACKS (u< (- n 261) 2)) (packed-word (- n 33) c (packed-word 230 a b))      ; 261 and 262: the product is rounded, as they may
      (let (k (simd-size n)) (rec go (i 0 w 0) (if (= i (>> 8 k)) w (go (+ i 1) (| w (<< (lane-u (simd-lane n k i a b c) k 0) (lane-at k i))))))))))
(def SIMD-COUNT 276)
(family SIMD simd-does SIMD-COUNT)
;; Which words of its operands P Q R give a word of the result.
(def EACH-HALF 0)      ; the same one of each
(def LOW-HALF 1) (def HIGH-HALF 2)      ; the lower or upper 32 bits of one
(def BOTH-HALVES 3)    ; the two of P, and for the upper word those of Q
(def TO-LOW 4)         ; the two of P, and the upper word is 0
(def TO-NUMBER 5)      ; the two of P, and it is one number
(def TO-ALL 6)         ; the number P, and both are the same
(def BY-PLACES 7)      ; the two of P and one of Q
(def (simd-words n)
  (case n (14 256) BY-PLACES (15 16 17 18 19 20) TO-ALL (83 99 100 131 132 163 164 195 196) TO-NUMBER (94 252 253 259 260) TO-LOW (95 254 255) LOW-HALF (124 125 126 127) EACH-HALF
    (101 102) BOTH-HALVES
    (if (or (< n 128) (> n 223)) EACH-HALF (case (& n 31) (5 6) BOTH-HALVES (7 9 28 30) LOW-HALF (8 10 29 31) HIGH-HALF EACH-HALF))))
;; What N takes, as far as it isn't V128: one of the others is a number. 0: there is no such operation.
(def (simd-operands n)
  (if (> n 275) 0 (< n 13) 0 (= n 13) 2
    (case n
      (15 16 17 18 19 20 21 22 24 25 27 29 31 33 77 83 94 95 98 116 117 122 148 124 125 126 127 224 225 227 236 237 239) 1
      (82 261 262 263 264 265 266 267 268 275) 3
      (84 85 86 87 88 89 90 91 92 93 154 162 165 166 175 176 178 179 180 187 194 197 198 207 208 210 211 212 226 238) 0
      (if (and (>= n 96) (< n 224)) (let (how (& n 31)) (if (or (< how 2) (= how 3) (= how 4) (u< (- how 7) 4)) 1 2)) (u< (- n 248) 8) 1 (u< (- n 257) 4) 1 2))))
