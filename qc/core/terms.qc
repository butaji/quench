;; TERMS: what a rule is made of, for qx that writes them and for whoever reads them. A term is a word: its kind 4 bits, a number 16, an address 44.
;;   a number (only its kind and the number), a slot of the frame, a token and its spelling, a function, a form
;;   by its first letter, or a list: how many bytes of terms stand in it.
(def TERM-NUMBER 0) (def TERM-SLOT 1) (def TERM-TOKEN 2) (def TERM-FUNCTION 3) (def TERM-FORM 4) (def TERM-LIST 5)
(def (term-kind w) (& w 15))
(def (term-number w) (& (>> w 4) 65535))
(def (term-for kind n at) (| kind (| (<< n 4) (<< (int at) 20))))
(def (behind-term at) (let (w (load8 at 0)) (+ at 8 (if (= (term-kind w) TERM-LIST) (term-number w) 0))))
;; Where the terms lie: below the rooms, where nothing else ever is, and only while qx works.
(def DATA-SIZE (<< 1 20))
;; A function that is a rule says so until mix has made its rows: - what it reads, tokens (1) or letters (2), or nothing (3): its terms are data.
(def (rule? f) (> (load4 f 44) 0xfffffff0))
(def RULE (<< 1 40)) (def LETTERS (<< 2 40)) (def ONLY-TERMS (<< 3 40)) (def WORD-TERMS (<< 4 40))
