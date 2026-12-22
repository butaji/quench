; => ((4503599627370496 . -52) (4503599627370496 . -1074) (1 . -1074) (9007199254740991 . 971) 1 1 -2.0 -1.0 1 1 1)
(list (fdecompose 1.0) (fdecompose (fpow2 -1022)) (fdecompose 5.0e-324) (fdecompose 1.7976931348623157e308)
      (if (fneg0? (ftrunc -0.5)) 1 0) (if (fneg0? (fceil -0.5)) 1 0) (ffloor -1.5) (fceil -1.5)
      (if (%feq (fscale 1.0 -1074) 5.0e-324) 1 0) (if (finf? (fscale 1.0 1024)) 1 0) (if (%feq (fscale 3.0 -1075) 0.0) 0 1))
