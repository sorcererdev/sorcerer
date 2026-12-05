mod support;

use sorcerer_core::domain::captures::Captures;

/// Each call of the Python text with the text of the argument list it owns (none when it has
/// none).
fn argument_lists_by_call(text: &str) -> Vec<(String, Option<String>)> {
    argument_lists_by_call_in("python", text)
}

/// Each call of the text, in the language, with the text of the argument list it owns.
fn argument_lists_by_call_in(language: &str, text: &str) -> Vec<(String, Option<String>)> {
    let lang = support::languages_with_vendored_grammars()
        .load(language, &support::test_cache())
        .unwrap();
    let tree = lang.parse(text).unwrap().unwrap();
    let captures = Captures::of(&lang, &tree, text);
    captures
        .calls(text)
        .into_iter()
        .map(|call| {
            let list = captures
                .arguments_of(&call)
                .map(|list| text[list.byte_range()].to_string());
            (call.name, list)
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

/// Each call of the Dart text as its run's text, with its name.
fn dart_calls(text: &str) -> Vec<(String, String)> {
    let lang = support::languages_with_vendored_grammars()
        .load("dart", &support::test_cache())
        .unwrap();
    let tree = lang.parse(text).unwrap().unwrap();
    let captures = Captures::of(&lang, &tree, text);
    captures
        .calls(text)
        .into_iter()
        .map(|call| {
            let bytes = call.run.bytes();
            (text[bytes.start..bytes.end].to_string(), call.name)
        })
        .collect()
}

#[test]
fn a_dart_call_runs_from_the_head_of_its_chain_to_its_argument_part() {
    let text = "void f() {\n  g(1);\n  repo.save(a, b);\n  a.b.c(2);\n  this.m(4);\n  super.n(5);\n  x?.y(7);\n}\n";
    let calls = dart_calls(text);
    assert_eq!(
        calls,
        vec![
            ("g(1)".to_string(), "g".to_string()),
            ("repo.save(a, b)".to_string(), "save".to_string()),
            ("a.b.c(2)".to_string(), "c".to_string()),
            ("this.m(4)".to_string(), "m".to_string()),
            ("super.n(5)".to_string(), "n".to_string()),
            ("x?.y(7)".to_string(), "y".to_string()),
        ]
    );
}

#[test]
fn two_dart_patterns_ending_at_one_argument_part_give_one_call() {
    // `.c(2)` and `.b(1).c(2)` match too; only the longest run is the call
    let calls = dart_calls("void f() {\n  a.b(1).c(2);\n}\n");
    assert_eq!(
        calls,
        vec![
            ("a.b(1).c(2)".to_string(), "c".to_string()),
            ("a.b(1)".to_string(), "b".to_string()),
        ]
    );
}

#[test]
fn a_dart_call_owns_its_own_argument_list() {
    let lists = argument_lists_by_call_in("dart", "void f() {\n  h(k(3)).c(2);\n}\n");
    assert_eq!(
        lists,
        vec![
            ("c".to_string(), Some("(2)".to_string())),
            ("h".to_string(), Some("(k(3))".to_string())),
            ("k".to_string(), Some("(3)".to_string())),
        ]
    );
}

#[test]
fn a_comment_inside_a_dart_chain_does_not_become_the_calls_head() {
    let text = "void f() {\n  builder\n      // set name\n      .name('x')\n      .build();\n  a.b(1)\n    // c\n    .d(2);\n}\n";
    let calls = dart_calls(text);
    assert_eq!(
        calls,
        vec![
            (
                "builder\n      // set name\n      .name('x')\n      .build()".to_string(),
                "build".to_string()
            ),
            (
                "builder\n      // set name\n      .name('x')".to_string(),
                "name".to_string()
            ),
            ("a.b(1)\n    // c\n    .d(2)".to_string(), "d".to_string()),
            ("a.b(1)".to_string(), "b".to_string()),
        ]
    );
}
