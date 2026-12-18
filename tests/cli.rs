use std::process::Command;

fn wpp(arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_wpp"))
        .args(arguments)
        .output()
        .expect("wpp should launch")
}

#[test]
fn version_and_help_are_available() {
    let version = wpp(&["--version"]);
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).starts_with("wpp "));

    let help = wpp(&["--help"]);
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    for command in ["build", "check", "run", "lex"] {
        assert!(help_text.contains(command));
    }
}

#[test]
fn build_and_run_report_development_status() {
    for command in ["build", "run"] {
        let output = wpp(&[command, "hello.wpp"]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("under development"));
    }
}

#[test]
fn check_parses_wagner_source_and_reports_syntax_errors() {
    let valid = wpp(&["check", "examples/hello.wpp"]);
    assert!(valid.status.success());
    assert!(String::from_utf8_lossy(&valid.stdout).contains("semantic analysis succeeded"));

    let invalid = wpp(&["check", "tests/fixtures/parser_error.wpp"]);
    assert!(!invalid.status.success());
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("tests/fixtures/parser_error.wpp:3:1: error:"));
    assert!(diagnostic.contains("expected `;` after variable declaration"));

    let invalid = wpp(&["check", "tests/fixtures/semantic_error.wpp"]);
    assert!(!invalid.status.success());
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("error: cannot initialize `int` with `string`"));
    assert!(diagnostic.contains("tests/fixtures/semantic_error.wpp:2:"));
}

#[test]
fn check_loads_quoted_modules_and_locates_imported_semantic_errors() {
    let valid = wpp(&["check", "tests/fixtures/import_main.wpp"]);
    assert!(valid.status.success());

    let invalid = wpp(&["check", "tests/fixtures/import_bad_main.wpp"]);
    assert!(!invalid.status.success());
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("tests/fixtures/import_bad_module.wpp:2:12"));
    assert!(diagnostic.contains("return missing_value;"));
}

#[test]
fn lex_command_runs_on_a_wagner_source_file() {
    let output = wpp(&["lex", "examples/hello.wpp"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("keyword `int`"));
}

#[test]
fn lex_errors_include_the_filename_and_source_excerpt() {
    let output = wpp(&["lex", "tests/fixtures/lex_error.wpp"]);
    assert!(!output.status.success());
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostic.contains("tests/fixtures/lex_error.wpp:2:5: error:"));
    assert!(diagnostic.contains("      @\n      ^"));
}
