use car_bin::{
    argparse::{Exit, parse_args},
    parsers_gen::{CLI, PARSERS},
};
use car_config::names::lacks;

#[test]
fn lacks_filters_help_and_rejects_hidden_commands() {
    let parse = |word: &str| parse_args(PARSERS, CLI, &[word.into()]);
    let Err(Exit::Help(help)) = parse("--help") else {
        panic!()
    };
    let Err(Exit::Error(error)) = parse("missing") else {
        panic!()
    };
    for text in [&help, &error] {
        assert_eq!(text.contains(",compat,"), !lacks("compatibility"), "{text}");
        assert_eq!(text.contains("--codex-exe"), !lacks("engine"), "{text}");
    }
    if lacks("compatibility") {
        assert!(matches!(parse("compat"), Err(Exit::Error(_))));
        assert!(!help.contains("Compatibility Registry"));
    }
    if lacks("engine") {
        assert!(!help.contains("engine"));
        assert!(parse_args(PARSERS, CLI, &["--codex-exe=x".into(), "status".into()]).is_err());
    }
}
