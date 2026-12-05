mod support;

use sorcerer_core::domain::captures::Captures;

/// Each call of the text with the text of the argument list it owns (none when it has none).
fn argument_lists_by_call(text: &str) -> Vec<(String, Option<String>)> {
    let lang = support::languages_with_vendored_grammars()
        .load("python", &support::test_cache())
        .unwrap();
    let tree = lang.parse(text).unwrap().unwrap();
    let captures = Captures::of(&lang, &tree, text);
    captures
        .calls(text)
        .into_iter()
        .map(|(call, name)| {
            let list = captures
                .arguments_of(call)
                .map(|list| text[list.byte_range()].to_string());
            (name, list)
        })
        .collect()
}

#[test]
fn a_nested_call_owns_its_own_list_and_the_outer_call_the_one_around_it() {
    let lists = argument_lists_by_call("f(g(x))\n");
    assert_eq!(
        lists,
        vec![
            ("f".to_string(), Some("(g(x))".to_string())),
            ("g".to_string(), Some("(x)".to_string())),
        ]
    );
}

#[test]
fn a_chained_call_owns_the_last_list_and_the_inner_call_the_first() {
    let lists = argument_lists_by_call("a.b(1).c(2)\n");
    assert!(
        lists.contains(&("c".to_string(), Some("(2)".to_string()))),
        "{lists:?}"
    );
    assert!(
        lists.contains(&("b".to_string(), Some("(1)".to_string()))),
        "{lists:?}"
    );
}
