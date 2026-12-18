use super::*;
use crate::bytecode::KeyRule;

#[test]
fn global_text_positions_survive_holes_aliases_and_numeric_spellings() {
    let texts = [
        None, Some("shared".into()), Some("7".into()), None, Some("new".into()),
        Some("shared".into()), Some("new".into()), None,
    ];
    for rule in [KeyRule::TypedValue, KeyRule::CoerceToString] {
        let mut names = vec!["shared".into()];
        let keys = string_keys(&texts, rule, &mut names);
        assert_eq!(keys.len(), texts.len());
        assert_eq!(keys[1], Some(Atom::from_raw(0)));
        assert_eq!(keys[1], keys[5]);
        assert_eq!(keys[4], keys[6]);
        assert_eq!(keys[2].is_some(), rule == KeyRule::TypedValue);
        for (key, text) in keys.iter().zip(&texts) {
            if let Some(atom) = key {
                assert_eq!(Some(&names[atom.index()]), text.as_ref());
            } else {
                assert!(text.is_none() || text.as_deref() == Some("7"));
            }
        }
    }
}
