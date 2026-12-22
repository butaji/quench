; js-lib-intl-number-data.qc: number-format locale and currency rows (CLDR, ECMA-402) for js-lib-intl-number.qc.
; Locale row: (LANG (DECIMAL GROUP PERCENT-SPACE CURRENCY-POS MIN-GROUPING)); CURRENCY-POS is before, before-space or after.
; Currency row: (CODE (SYMBOL NARROW-SYMBOL DIGITS)). Languages not listed format like "en".
(define (nf-nbsp) (%symbytes (quote (194 160))))
(define (nf-nnbsp) (%symbytes (quote (226 128 175))))
(define (nf-locale-rows)
  (list (list "en" (list "." "," "" (quote before) 1))
        (list "de" (list "," "." (nf-nbsp) (quote after) 1))
        (list "fr" (list "," (nf-nnbsp) (nf-nnbsp) (quote after) 1))
        (list "es" (list "," "." (nf-nbsp) (quote after) 2))
        (list "it" (list "," "." "" (quote after) 1))
        (list "pt" (list "," "." "" (quote before-space) 1))
        (list "nl" (list "," "." "" (quote before-space) 1))
        (list "ru" (list "," (nf-nbsp) (nf-nbsp) (quote after) 1))
        (list "pl" (list "," (nf-nbsp) "" (quote after) 2))
        (list "sv" (list "," (nf-nbsp) (nf-nbsp) (quote after) 1))
        (list "ja" (list "." "," "" (quote before) 1))
        (list "zh" (list "." "," "" (quote before) 1))
        (list "ko" (list "." "," "" (quote before) 1))))
(define (nf-currency-rows)
  (list (list "USD" (list "$" "$" 2)) (list "EUR" (list "€" "€" 2)) (list "GBP" (list "£" "£" 2))
        (list "JPY" (list "¥" "¥" 0)) (list "INR" (list "₹" "₹" 2)) (list "CNY" (list "CN¥" "¥" 2))
        (list "KRW" (list "₩" "₩" 0)) (list "CAD" (list "CA$" "$" 2)) (list "AUD" (list "A$" "$" 2))
        (list "CHF" (list "CHF" "CHF" 2)) (list "KWD" (list "KWD" "KWD" 3)) (list "BHD" (list "BHD" "BHD" 3))
        (list "VND" (list "₫" "₫" 0)) (list "CLP" (list "CLP" "CLP" 0)) (list "ISK" (list "ISK" "ISK" 0))
        (list "BRL" (list "R$" "R$" 2)) (list "MXN" (list "MX$" "$" 2)) (list "RUB" (list "RUB" "₽" 2))
        (list "TWD" (list "NT$" "$" 2)) (list "HKD" (list "HK$" "$" 2)) (list "ILS" (list "₪" "₪" 2))
        (list "PHP" (list "₱" "₱" 2)) (list "SEK" (list "SEK" "kr" 2)) (list "NZD" (list "NZ$" "$" 2))))
; the languages Intl.NumberFormat supports (their rows above, or the default one)
(define (nf-avail-langs)
  (quote ("af" "am" "ar" "as" "az" "be" "bg" "bn" "bs" "ca" "cs" "cy" "da" "de" "el" "en" "es" "et" "eu" "fa" "fi"
          "fil" "fr" "ga" "gl" "gu" "he" "hi" "hr" "hu" "hy" "id" "is" "it" "ja" "ka" "kk" "km" "kn" "ko" "ky" "lo"
          "lt" "lv" "mk" "ml" "mn" "mr" "ms" "my" "nb" "ne" "nl" "no" "or" "pa" "pl" "ps" "pt" "ro" "ru" "si" "sk"
          "sl" "sq" "sr" "sv" "sw" "ta" "te" "th" "tr" "uk" "ur" "uz" "vi" "zh" "zu")))
