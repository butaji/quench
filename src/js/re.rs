//! OXC RegExp AST lowering and Unicode property matching for `qc/es-re.qc`.

use crate::block::{Blocks, Ref};
use crate::value::Value;
use crate::vm::{Args, Vm};

use super::rt::{farg, js_syntax_err, ret1, str_arg};

fn validate_re_flags(flags: &str) -> Result<(), &'static str> {
    let mut seen = 0u16;
    for b in flags.bytes() {
        let Some(pos) = b"dgimsuvy".iter().position(|&c| c == b) else { return Err("Invalid regular expression flags"); };
        if (seen & (1 << pos)) != 0 { return Err("Invalid regular expression flags"); }
        seen |= 1 << pos;
    }
    if (seen & (1 << 5)) != 0 && (seen & (1 << 6)) != 0 { return Err("Invalid regular expression flags"); }
    Ok(())
}

struct ReLower<'a> { b: &'a mut Blocks, caps: i64, unicode: bool, err: Option<&'static str> }

fn split_surr(cp: u32) -> (i64, i64) {
    let sub = cp - 0x10000;
    ((0xD800 + (sub >> 10)) as i64, (0xDC00 + (sub & 0x3FF)) as i64)
}

impl ReLower<'_> {
    fn tag(&mut self, s: &str) -> Ref { self.b.string(s.as_bytes()) }
    fn node(&mut self, tag: &str, kids: &[Ref]) -> Ref { super::node(self.b, tag, kids) }
    fn cc_kind(k: oxc_regular_expression::ast::CharacterClassContentsKind) -> &'static str {
        use oxc_regular_expression::ast::CharacterClassContentsKind as K;
        match k { K::Union => "u", K::Intersection => "i", K::Subtraction => "s" }
    }
    fn short_esc(&mut self, k: oxc_regular_expression::ast::CharacterClassEscapeKind) -> Ref {
        use oxc_regular_expression::ast::CharacterClassEscapeKind as E;
        let t = self.tag(match k { E::D => "d", E::NegativeD => "D", E::W => "w", E::NegativeW => "W", E::S => "s", E::NegativeS => "S" });
        self.node("Short", &[t])
    }
    fn prop_node(&mut self, pe: &oxc_regular_expression::ast::UnicodePropertyEscape<'_>) -> Ref {
        let (neg, n, v) = (self.b.int(i64::from(pe.negative)), self.tag(pe.name.as_str()), self.tag(pe.value.as_deref().unwrap_or("")));
        self.node("Prop", &[neg, n, v])
    }
    fn disj(&mut self, d: &oxc_regular_expression::ast::Disjunction<'_>) -> Ref {
        let alts: Vec<_> = d.body.iter().map(|a| {
            let terms: Vec<_> = a.body.iter().map(|t| self.term(t)).collect();
            let tr = self.b.node_of(&terms);
            self.node("Seq", &[tr])
        }).collect();
        let ar = self.b.node_of(&alts);
        self.node("Disj", &[ar])
    }
    fn term(&mut self, t: &oxc_regular_expression::ast::Term<'_>) -> Ref {
        use oxc_regular_expression::ast::{BoundaryAssertionKind as B, CharacterClassContentsKind as K, LookAroundAssertionKind as L, Modifier, Term};
        match t {
            Term::Character(c) => {
                if !self.unicode && c.value >= 0x10000 {
                    let (hi, lo) = split_surr(c.value);
                    let (hr, lr) = (self.b.int(hi), self.b.int(lo));
                    let (ch, cl) = (self.node("Char", &[hr]), self.node("Char", &[lr]));
                    let tr = self.b.node_of(&[ch, cl]);
                    self.node("Seq", &[tr])
                } else { let cp = self.b.int(c.value as i64); self.node("Char", &[cp]) }
            }
            Term::Dot(_) => self.node("Dot", &[]),
            Term::BoundaryAssertion(ba) => {
                let s = match ba.kind {
                    B::Start => "^",
                    B::End => "$",
                    B::Boundary => "b",
                    B::NegativeBoundary => "B",
                    B::StartBuffer | B::EndBuffer | B::EndBufferOptionalNewline => {
                        self.err = Some("Invalid escape");
                        "^"
                    }
                };
                let k = self.tag(s);
                self.node("Anchor", &[k])
            }
            Term::CharacterClass(cc) => {
                let ranges: Vec<_> = cc.body.iter().map(|e| self.class_el(e)).collect();
                let (neg, rr) = (self.b.int(i64::from(cc.negative)), self.b.node_of(&ranges));
                if cc.kind == K::Union { self.node("Class", &[neg, rr]) }
                else { let kr = self.tag(Self::cc_kind(cc.kind)); self.node("ClassOp", &[neg, kr, rr]) }
            }
            Term::CharacterClassEscape(ce) => {
                let (neg, s) = (self.b.int(0), self.short_esc(ce.kind));
                let rr = self.b.node_of(&[s]);
                self.node("Class", &[neg, rr])
            }
            Term::CapturingGroup(g) => {
                self.caps += 1;
                let (ir, body) = (self.b.int(self.caps), self.disj(&g.body));
                self.node("Group", &[ir, body])
            }
            Term::IgnoreGroup(g) => {
                let body = self.disj(&g.body);
                if let Some(ref m) = g.modifiers {
                    let flags = |f: Modifier| -> String {
                        [(Modifier::I, 'i'), (Modifier::M, 'm'), (Modifier::S, 's')].into_iter().filter(|(b, _)| f.contains(*b)).map(|(_, c)| c).collect()
                    };
                    let (ar, rr) = (self.tag(&flags(m.enabling)), self.tag(&flags(m.disabling)));
                    self.node("ModGroup", &[ar, rr, body])
                } else { let ir = self.b.int(0); self.node("Group", &[ir, body]) }
            }
            Term::Quantifier(q) => {
                let (body, min_r, max_r, greedy_r) = (self.term(&q.body), self.b.int(q.min as i64), self.b.int(q.max.map_or(-1, |m| m as i64)), self.b.int(i64::from(q.greedy)));
                self.node("Quant", &[min_r, max_r, greedy_r, body])
            }
            Term::IndexedReference(r) => { let ir = self.b.int(r.index as i64); self.node("Backref", &[ir]) }
            Term::NamedReference(r) => { let nr = self.tag(r.name.as_str()); self.node("NamedRef", &[nr]) }
            Term::UnicodePropertyEscape(pe) => self.prop_node(pe),
            Term::LookAroundAssertion(la) => {
                let kr = self.tag(match la.kind { L::Lookahead => "la", L::NegativeLookahead => "nla", L::Lookbehind => "lb", L::NegativeLookbehind => "nlb" });
                let body = self.disj(&la.body);
                self.node("Look", &[kr, body])
            }
        }
    }
    fn class_el(&mut self, el: &oxc_regular_expression::ast::CharacterClassContents<'_>) -> Ref {
        use oxc_regular_expression::ast::CharacterClassContents as C;
        match el {
            C::Character(c) => {
                if !self.unicode && c.value >= 0x10000 {
                    let (hi, lo) = split_surr(c.value);
                    let (hr, lr) = (self.b.int(hi), self.b.int(lo));
                    let (rh, rl) = (self.node("Range", &[hr, hr]), self.node("Range", &[lr, lr]));
                    let (neg, kr, rr) = (self.b.int(0), self.tag("u"), self.b.node_of(&[rh, rl]));
                    self.node("NestedClass", &[neg, kr, rr])
                } else { let (lo, hi) = (self.b.int(c.value as i64), self.b.int(c.value as i64)); self.node("Range", &[lo, hi]) }
            }
            C::CharacterClassRange(r) => { let (lo, hi) = (self.b.int(r.min.value as i64), self.b.int(r.max.value as i64)); self.node("Range", &[lo, hi]) }
            C::CharacterClassEscape(ce) => self.short_esc(ce.kind),
            C::UnicodePropertyEscape(pe) => self.prop_node(pe),
            C::NestedCharacterClass(nc) => {
                let ranges: Vec<_> = nc.body.iter().map(|e| self.class_el(e)).collect();
                let (neg, kr, rr) = (self.b.int(i64::from(nc.negative)), self.tag(Self::cc_kind(nc.kind)), self.b.node_of(&ranges));
                self.node("NestedClass", &[neg, kr, rr])
            }
            C::ClassStringDisjunction(sd) => {
                let strs: Vec<_> = sd.body.iter().map(|cs| {
                    let s: String = cs.body.iter().filter_map(|c| char::from_u32(c.value)).collect();
                    self.tag(&s)
                }).collect();
                let sr = self.b.node_of(&strs);
                self.node("StrDisj", &[sr])
            }
        }
    }
}

fn wtf8_to_re_pat(bytes: &[u8], unicode: bool) -> Result<String, &'static str> {
    let mut out = String::with_capacity(bytes.len());
    let (mut i, mut in_cls) = (0usize, false);
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 == 0xED && i + 2 < bytes.len() && (0xA0..=0xBF).contains(&bytes[i + 1]) && (0x80..=0xBF).contains(&bytes[i + 2]) {
            let u = 0xD000u32 | (((bytes[i + 1] & 0x3F) as u32) << 6) | ((bytes[i + 2] & 0x3F) as u32);
            use std::fmt::Write;
            let _ = if unicode { write!(out, "\\u{{{u:04X}}}") } else { write!(out, "\\u{u:04X}") };
            i += 3;
        } else if b0 == b'\\' && i + 1 < bytes.len() {
            let b1 = bytes[i + 1];
            if in_cls && b1 == b'c' {
                if i + 2 < bytes.len() && (bytes[i + 2].is_ascii_alphabetic() || (!unicode && (bytes[i + 2].is_ascii_digit() || bytes[i + 2] == b'_'))) {
                    use std::fmt::Write;
                    let _ = write!(out, "\\x{:02X}", bytes[i + 2] & 0x1F);
                    i += 3;
                } else if unicode {
                    return Err("Invalid escape");
                } else {
                    out.push('\\');
                    out.push('c');
                    i += 2;
                }
            } else if !unicode && (b'4'..=b'7').contains(&b1) && i + 3 < bytes.len() && (b'0'..=b'7').contains(&bytes[i + 2]) && (b'0'..=b'7').contains(&bytes[i + 3]) {
                use std::fmt::Write;
                let v = (b1 - b'0') * 8 + (bytes[i + 2] - b'0');
                let _ = write!(out, "\\x{v:02X}");
                i += 3;
            } else {
                out.push('\\');
                if b1 == 0xED && i + 3 < bytes.len() && (0xA0..=0xBF).contains(&bytes[i + 2]) && (0x80..=0xBF).contains(&bytes[i + 3]) {
                    let u = 0xD000u32 | (((bytes[i + 2] & 0x3F) as u32) << 6) | ((bytes[i + 3] & 0x3F) as u32);
                    use std::fmt::Write;
                    let _ = if unicode { write!(out, "u{{{u:04X}}}") } else { write!(out, "u{u:04X}") };
                    i += 4;
                } else if b1 < 0x80 {
                    out.push(b1 as char);
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if b0 < 0x80 {
            if b0 == b'[' { in_cls = true; }
            else if b0 == b']' { in_cls = false; }
            out.push(b0 as char);
            i += 1;
        } else {
            let len = if b0 & 0xE0 == 0xC0 { 2 } else if b0 & 0xF0 == 0xE0 { 3 } else if b0 & 0xF8 == 0xF0 { 4 } else { 1 };
            let end = (i + len).min(bytes.len());
            out.push_str(&String::from_utf8_lossy(&bytes[i..end]));
            i = end;
        }
    }
    Ok(out)
}

pub(super) fn js_re_parse(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let flags = str_arg(vm, a, 1).into_owned();
    let unicode = flags.contains('u') || flags.contains('v');
    let pat = match vm.str_bytes(vm.arg(a, 0)) {
        Some(b) => wtf8_to_re_pat(b, unicode).map_err(|msg| js_syntax_err(vm, msg))?,
        None => String::new(),
    };
    if let Err(msg) = validate_re_flags(&flags) { return Err(js_syntax_err(vm, msg)); }
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_regular_expression::LiteralParser::new(&allocator, &pat, Some(&flags), oxc_regular_expression::Options::default())
        .parse().map_err(|e| js_syntax_err(vm, &e.to_string()))?;
    let mut lower = ReLower { b: &mut vm.blocks, caps: 0, unicode, err: None };
    let body = lower.disj(&parsed.body);
    if let Some(msg) = lower.err { return Err(js_syntax_err(vm, msg)); }
    let caps_r = lower.b.int(lower.caps);
    let root = lower.node("Re", &[caps_r, body]);
    vm.adopt_syms();
    let val = vm.block_value(root);
    ret1(vm, a, val)
}

#[path = "re_props.rs"]
mod re_props;

#[inline] pub(super) fn is_es_ws(c: char) -> bool {
    matches!(c, '\u{0009}'..='\u{000D}' | '\u{2028}' | '\u{2029}' | '\u{FEFF}') || in_cp_ranges(c as u32, ZS_RANGES)
}

#[inline] fn in_cp_ranges(cp: u32, ranges: &[(u32, u32)]) -> bool {
    ranges.binary_search_by(|&(lo, hi)| if cp < lo { std::cmp::Ordering::Greater } else if cp > hi { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }).is_ok()
}

const ZS_RANGES: &[(u32, u32)] = &[(0x0020,0x0020),(0x00A0,0x00A0),(0x1680,0x1680),(0x2000,0x200A),(0x202F,0x202F),(0x205F,0x205F),(0x3000,0x3000)];

fn canon_gc(v: &str) -> &str {
    match v {
        "C" => "Other", "Cc" | "cntrl" => "Control", "Cf" => "Format", "Cn" => "Unassigned",
        "Co" => "Private_Use", "Cs" => "Surrogate", "L" => "Letter", "LC" => "Cased_Letter",
        "Ll" => "Lowercase_Letter", "Lm" => "Modifier_Letter", "Lo" => "Other_Letter",
        "Lt" => "Titlecase_Letter", "Lu" => "Uppercase_Letter", "M" | "Combining_Mark" => "Mark",
        "Mc" => "Spacing_Mark", "Me" => "Enclosing_Mark", "Mn" => "Nonspacing_Mark",
        "N" => "Number", "Nd" | "digit" => "Decimal_Number", "Nl" => "Letter_Number",
        "No" => "Other_Number", "P" | "punct" => "Punctuation", "Pc" => "Connector_Punctuation",
        "Pd" => "Dash_Punctuation", "Pe" => "Close_Punctuation", "Pf" => "Final_Punctuation",
        "Pi" => "Initial_Punctuation", "Po" => "Other_Punctuation", "Ps" => "Open_Punctuation",
        "S" => "Symbol", "Sc" => "Currency_Symbol", "Sk" => "Modifier_Symbol",
        "Sm" => "Math_Symbol", "So" => "Other_Symbol", "Z" => "Separator",
        "Zl" => "Line_Separator", "Zp" => "Paragraph_Separator", "Zs" => "Space_Separator",
        other => other,
    }
}

fn canon_bin(v: &str) -> &str {
    match v {
        "AHex" => "ASCII_Hex_Digit", "Alpha" => "Alphabetic", "Bidi_C" => "Bidi_Control",
        "Bidi_M" => "Bidi_Mirrored", "CI" => "Case_Ignorable", "CWCF" => "Changes_When_Casefolded",
        "CWCM" => "Changes_When_Casemapped", "CWKCF" => "Changes_When_NFKC_Casefolded",
        "CWL" => "Changes_When_Lowercased", "CWT" => "Changes_When_Titlecased",
        "CWU" => "Changes_When_Uppercased", "Dep" => "Deprecated", "DI" => "Default_Ignorable_Code_Point",
        "Dia" => "Diacritic", "EBase" => "Emoji_Modifier_Base", "EComp" => "Emoji_Component",
        "EMod" => "Emoji_Modifier", "EPres" => "Emoji_Presentation", "Ext" => "Extender",
        "ExtPict" => "Extended_Pictographic", "Gr_Base" => "Grapheme_Base", "Gr_Ext" => "Grapheme_Extend",
        "Hex" => "Hex_Digit", "IDC" => "ID_Continue", "IDS" => "ID_Start",
        "IDSB" => "IDS_Binary_Operator", "IDST" => "IDS_Trinary_Operator", "IDSU" => "IDS_Unary_Operator",
        "Ideo" => "Ideographic", "Join_C" => "Join_Control", "LOE" => "Logical_Order_Exception",
        "Lower" => "Lowercase", "NChar" => "Noncharacter_Code_Point", "Pat_Syn" => "Pattern_Syntax",
        "Pat_WS" => "Pattern_White_Space", "PCM" => "Prepended_Concatenation_Mark",
        "QMark" => "Quotation_Mark", "RI" => "Regional_Indicator", "SD" => "Soft_Dotted",
        "space" => "White_Space", "STerm" => "Sentence_Terminal", "Term" => "Terminal_Punctuation",
        "UIdeo" => "Unified_Ideograph", "Upper" => "Uppercase", "VS" => "Variation_Selector",
        "XIDC" => "XID_Continue", "XIDS" => "XID_Start",
        other => other,
    }
}

fn canon_script(v: &str) -> &str {
    match v {
        "Adlm" => "Adlam", "Aghb" => "Caucasian_Albanian", "Arab" => "Arabic", "Armi" => "Imperial_Aramaic",
        "Armn" => "Armenian", "Avst" => "Avestan", "Bali" => "Balinese", "Bamu" => "Bamum",
        "Bass" => "Bassa_Vah", "Batk" => "Batak", "Beng" => "Bengali", "Berf" => "Beria_Erfe",
        "Bhks" => "Bhaiksuki", "Bopo" => "Bopomofo", "Brah" => "Brahmi", "Brai" => "Braille",
        "Bugi" => "Buginese", "Buhd" => "Buhid", "Cakm" => "Chakma", "Cans" => "Canadian_Aboriginal",
        "Cari" => "Carian", "Cher" => "Cherokee", "Chrs" => "Chorasmian", "Copt" => "Coptic",
        "Cpmn" => "Cypro_Minoan", "Cprt" => "Cypriot", "Cyrl" => "Cyrillic", "Deva" => "Devanagari",
        "Diak" => "Dives_Akuru", "Dogr" => "Dogra", "Dsrt" => "Deseret", "Dupl" => "Duployan",
        "Egyp" => "Egyptian_Hieroglyphs", "Elba" => "Elbasan", "Elym" => "Elymaic", "Ethi" => "Ethiopic",
        "Gara" => "Garay", "Geor" => "Georgian", "Glag" => "Glagolitic", "Gong" => "Gunjala_Gondi",
        "Gonm" => "Masaram_Gondi", "Goth" => "Gothic", "Gran" => "Grantha", "Grek" => "Greek",
        "Gujr" => "Gujarati", "Gukh" => "Gurung_Khema", "Guru" => "Gurmukhi", "Hang" => "Hangul",
        "Hani" => "Han", "Hano" => "Hanunoo", "Hatr" => "Hatran", "Hebr" => "Hebrew",
        "Hira" => "Hiragana", "Hluw" => "Anatolian_Hieroglyphs", "Hmng" => "Pahawh_Hmong", "Hmnp" => "Nyiakeng_Puachue_Hmong",
        "Hung" => "Old_Hungarian", "Ital" => "Old_Italic", "Java" => "Javanese", "Kali" => "Kayah_Li",
        "Kana" => "Katakana", "Khar" => "Kharoshthi", "Khmr" => "Khmer", "Khoj" => "Khojki",
        "Kits" => "Khitan_Small_Script", "Knda" => "Kannada", "Krai" => "Kirat_Rai", "Kthi" => "Kaithi",
        "Lana" => "Tai_Tham", "Laoo" => "Lao", "Latn" => "Latin", "Lepc" => "Lepcha",
        "Limb" => "Limbu", "Lina" => "Linear_A", "Linb" => "Linear_B", "Lyci" => "Lycian",
        "Lydi" => "Lydian", "Mahj" => "Mahajani", "Maka" => "Makasar", "Mand" => "Mandaic",
        "Mani" => "Manichaean", "Marc" => "Marchen", "Medf" => "Medefaidrin", "Mend" => "Mende_Kikakui",
        "Merc" => "Meroitic_Cursive", "Mero" => "Meroitic_Hieroglyphs", "Mlym" => "Malayalam", "Mong" => "Mongolian",
        "Mroo" => "Mro", "Mtei" => "Meetei_Mayek", "Mult" => "Multani", "Mymr" => "Myanmar",
        "Nagm" => "Nag_Mundari", "Nand" => "Nandinagari", "Narb" => "Old_North_Arabian", "Nbat" => "Nabataean",
        "Nkoo" => "Nko", "Nshu" => "Nushu", "Ogam" => "Ogham", "Olck" => "Ol_Chiki",
        "Onao" => "Ol_Onal", "Orkh" => "Old_Turkic", "Orya" => "Oriya", "Osge" => "Osage",
        "Osma" => "Osmanya", "Ougr" => "Old_Uyghur", "Palm" => "Palmyrene", "Pauc" => "Pau_Cin_Hau",
        "Perm" => "Old_Permic", "Phag" => "Phags_Pa", "Phli" => "Inscriptional_Pahlavi", "Phlp" => "Psalter_Pahlavi",
        "Phnx" => "Phoenician", "Plrd" => "Miao", "Prti" => "Inscriptional_Parthian", "Rjng" => "Rejang",
        "Rohg" => "Hanifi_Rohingya", "Runr" => "Runic", "Samr" => "Samaritan", "Sarb" => "Old_South_Arabian",
        "Saur" => "Saurashtra", "Sgnw" => "SignWriting", "Shaw" => "Shavian", "Shrd" => "Sharada",
        "Sidd" => "Siddham", "Sidt" => "Sidetic", "Sind" => "Khudawadi", "Sinh" => "Sinhala",
        "Sogd" => "Sogdian", "Sogo" => "Old_Sogdian", "Sora" => "Sora_Sompeng", "Soyo" => "Soyombo",
        "Sund" => "Sundanese", "Sunu" => "Sunuwar", "Sylo" => "Syloti_Nagri", "Syrc" => "Syriac",
        "Tagb" => "Tagbanwa", "Takr" => "Takri", "Tale" => "Tai_Le", "Talu" => "New_Tai_Lue",
        "Taml" => "Tamil", "Tang" => "Tangut", "Tavt" => "Tai_Viet", "Tayo" => "Tai_Yo",
        "Telu" => "Telugu", "Tfng" => "Tifinagh", "Tglg" => "Tagalog", "Thaa" => "Thaana",
        "Tibt" => "Tibetan", "Tirh" => "Tirhuta", "Tnsa" => "Tangsa", "Todr" => "Todhri",
        "Tols" => "Tolong_Siki", "Tutg" => "Tulu_Tigalari", "Ugar" => "Ugaritic", "Vaii" => "Vai",
        "Vith" => "Vithkuqi", "Wara" => "Warang_Citi", "Wcho" => "Wancho", "Xpeo" => "Old_Persian",
        "Xsux" => "Cuneiform", "Yezi" => "Yezidi", "Yiii" => "Yi", "Zanb" => "Zanabazar_Square",
        "Zinh" | "Qaai" => "Inherited", "Zyyy" => "Common", "Zzzz" => "Unknown",
        "Hrkt" => "Katakana_Or_Hiragana", "Qaac" => "Coptic",
        other => other,
    }
}

fn lookup_prop(name: &str, val: &str) -> Option<&'static [(u32, u32)]> {
    const SURR: &[(u32, u32)] = &[(0xD800, 0xDFFF)];
    if val.is_empty() {
        let gc = canon_gc(name);
        if gc == "Surrogate" { return Some(SURR); }
        return re_props::lookup(canon_bin(name))
            .or_else(|| {
                let mut buf = [0u8; 64];
                if gc.len() + 3 <= buf.len() {
                    buf[..3].copy_from_slice(b"gc=");
                    buf[3..3 + gc.len()].copy_from_slice(gc.as_bytes());
                    std::str::from_utf8(&buf[..3 + gc.len()]).ok().and_then(re_props::lookup)
                } else { None }
            });
    }
    let (prefix, norm) = match name {
        "General_Category" | "gc" => (&b"gc="[..], canon_gc(val)),
        "Script" | "sc" => (&b"sc="[..], canon_script(val)),
        "Script_Extensions" | "scx" => (&b"scx="[..], canon_script(val)),
        _ => return None,
    };
    if prefix == b"gc=" && norm == "Surrogate" { return Some(SURR); }
    let mut buf = [0u8; 64];
    let n = prefix.len() + norm.len();
    if n > buf.len() { return None; }
    buf[..prefix.len()].copy_from_slice(prefix);
    buf[prefix.len()..n].copy_from_slice(norm.as_bytes());
    std::str::from_utf8(&buf[..n]).ok().and_then(re_props::lookup)
}

fn re_prop_match(name: &str, val: &str, cp: u32) -> bool {
    if let Some(ranges) = lookup_prop(name, val) {
        return in_cp_ranges(cp, ranges);
    }
    false
}

pub(super) fn js_re_prop_match(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (name, val, cp) = (str_arg(vm, a, 0), str_arg(vm, a, 1), farg(vm, a, 2));
    ret1(vm, a, Value::bool(cp.is_finite() && (0.0..=0x10FFFF as f64).contains(&cp) && re_prop_match(&name, &val, cp as u32)))
}

pub(super) fn js_re_match_prop_all(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (name, val, neg) = (str_arg(vm, a, 0), str_arg(vm, a, 1), vm.arg(a, 2).truthy());
    if !neg && val.is_empty() && let Some(bytes) = vm.str_bytes(vm.arg(a, 3))
        && let Some(ok) = re_props::match_emoji_all(&name, bytes) {
        return ret1(vm, a, Value::bool(ok));
    }
    let Some(ranges) = lookup_prop(&name, &val) else { return ret1(vm, a, Value::NIL); };
    let Some(bytes) = vm.str_bytes(vm.arg(a, 3)) else { return ret1(vm, a, Value::bool(false)); };
    if bytes.is_empty() { return ret1(vm, a, Value::bool(false)); }
    let mut i = 0;
    let mut ok = true;
    while i < bytes.len() {
        let b0 = bytes[i];
        let (cp, step) = if b0 < 0x80 {
            (b0 as u32, 1)
        } else if b0 & 0xE0 == 0xC0 && i + 1 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 {
            ((((b0 & 0x1F) as u32) << 6) | ((bytes[i + 1] & 0x3F) as u32), 2)
        } else if b0 & 0xF0 == 0xE0 && i + 2 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 && bytes[i + 2] & 0xC0 == 0x80 {
            ((((b0 & 0x0F) as u32) << 12) | (((bytes[i + 1] & 0x3F) as u32) << 6) | ((bytes[i + 2] & 0x3F) as u32), 3)
        } else if b0 & 0xF8 == 0xF0 && i + 3 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 && bytes[i + 2] & 0xC0 == 0x80 && bytes[i + 3] & 0xC0 == 0x80 {
            ((((b0 & 0x07) as u32) << 18) | (((bytes[i + 1] & 0x3F) as u32) << 12) | (((bytes[i + 2] & 0x3F) as u32) << 6) | ((bytes[i + 3] & 0x3F) as u32), 4)
        } else {
            (0xFFFD, 1)
        };
        if in_cp_ranges(cp, ranges) == neg { ok = false; break; }
        i += step;
    }
    ret1(vm, a, Value::bool(ok))
}
