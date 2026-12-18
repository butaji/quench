use super::unexpected_token;

#[test]
fn tokens_are_named_like_v8() {
    assert_eq!(
        unexpected_token(" License"),
        "Unexpected identifier 'License'"
    );
    assert_eq!(unexpected_token("1"), "Unexpected number");
    assert_eq!(unexpected_token(""), "Unexpected end of input");
    assert_eq!(unexpected_token("}"), "Unexpected token '}'");
    assert_eq!(unexpected_token("/* c */ var"), "Unexpected token 'var'");
    assert_eq!(unexpected_token("@import"), "Invalid or unexpected token");
    assert_eq!(unexpected_token(">>>= 1"), "Unexpected token '>>>='");
    assert_eq!(unexpected_token("'s'"), "Unexpected string");
}

#[test]
fn decorators_fail_at_their_sigil() {
    assert!(super::follows_decorator("@layer "));
    assert!(super::follows_decorator("x;\n@theme default "));
    assert!(!super::follows_decorator("a.b 'x@y' // @z\n /* @w */ "));
}
