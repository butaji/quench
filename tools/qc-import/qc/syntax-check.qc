(def (probe-source s) (x-js-src (rt-sym s) 1))
(def (probe-escape s tmpl) (x-escape (probe-source s) 0 tmpl RT-NIL))
(def (probe-escaped-byte s) (rt-car (rt-load (probe-escape s 0) 1)))
(def (probe-escaped-cp s) (rt-cdr (x-uni-escape (probe-source s) 0)))
(def (syntax-check)
  (let (flags (x-flags-sorted (x-bytes-in (probe-source "yigm") 0 4)))
    (if (not (and (= (rt-car flags) 103) (= (rt-car (rt-cdr flags)) 105)
                  (= (x-flag-mask flags 0) 142) (= (x-flag-mask (x-bytes-in (probe-source "gg") 0 2) 0) -1))) 4
        (not (and (= (x-regex-end (probe-source "[a/]b/") 0 0) 5) (= (x-regex-end (probe-source "a\\//") 0 0) 3))) 5
        (not (and (= (probe-escaped-byte "n") 10) (= (probe-escaped-byte "x41") 65)
                  (= (probe-escaped-byte "101") 65) (= (probe-escaped-byte "u0042") 66)
                  (= (probe-escaped-cp "{1F638}") 128568) (= (rt-load (probe-escape "x0z" 1) 2) 1))) 6
        (not (and (= (x-exponent-end (probe-source "e+1_2!") 0) 5) (= (x-fraction-end (probe-source ".4_5e") 0) 4)
                  (= (x-fraction-end (probe-source ".3__4") 0) 2) (= (x-octal-end (probe-source "078") 0) 2))) 7
        (not (and (x-id-part? 8204) (not (x-id-start? 8204)) (x-id-start? 36)
                  (x-js-blank? 8232) (not (x-js-blank? 6158))
                  (x-lx-marker? (probe-source "<!--") 0 60 1) (not (x-lx-marker? (probe-source "-->") 0 45 0)))) 8
        (not (and (= (x-name-end (probe-source "ab1_$+") 0) 5)
                  (= (x-line-end-in (probe-source "ab\ncd") 0) 2)
                  (= (x-legacy-exponent-end (probe-source "E+12_4") 0) 4)
                  (= (x-bad-escape-end (probe-source "{123}z") 0) 5))) 9
        0)))
