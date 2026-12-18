use wpp::ast::{
    BinaryOperator, Declaration, ExpressionKind, ForInitializer, Literal, StatementKind,
};
use wpp::parser::{parse, parse_named, FrontendError};

#[test]
fn parses_documented_hello_world_and_stream_output() {
    let program = parse(
        "muster <wagner/io>;\n\
         command int main() {\n\
             signal << \"Hello from Wagner++!\" << endline;\n\
             withdraw 0;\n\
         }",
    )
    .expect("hello world parses");
    assert_eq!(program.imports.len(), 1);
    let Declaration::Function(main) = &program.declarations[0] else {
        panic!("expected main function");
    };
    let body = main.body.as_ref().unwrap();
    assert_eq!(body.statements.len(), 2);
    let StatementKind::Expression(expression) = &body.statements[0].kind else {
        panic!("expected output expression");
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::ShiftLeft,
        left,
        ..
    } = &expression.kind
    else {
        panic!("stream output should be a structured shift expression");
    };
    assert!(matches!(&left.kind, ExpressionKind::Binary { .. }));
    assert!(matches!(
        &body.statements[1].kind,
        StatementKind::Return(Some(_))
    ));
}

#[test]
fn parses_prototypes_definitions_variables_and_inferred_types() {
    let program = parse(
        "command int add(int left, int right);\n\
         const int maximum = 100;\n\
         auto number = add(40, 2);\n\
         command int add(int a, int b) { withdraw a + b; }",
    )
    .expect("declarations parse");
    assert_eq!(program.declarations.len(), 4);
    let Declaration::Function(prototype) = &program.declarations[0] else {
        panic!()
    };
    assert!(prototype.body.is_none());
    let Declaration::Variable(constant) = &program.declarations[1] else {
        panic!()
    };
    assert!(constant.is_const);
    let Declaration::Variable(inferred) = &program.declarations[2] else {
        panic!()
    };
    assert!(matches!(inferred.ty.kind, wpp::ast::TypeKind::Auto));
    assert!(matches!(
        &inferred.initializer.as_ref().unwrap().kind,
        ExpressionKind::Call { .. }
    ));
}

#[test]
fn parses_named_and_const_named_type_declarations() {
    let program = parse(
        "formation Item {}; const Item global = Item(); command void f() { Item local; const Item snapshot = local; }",
    )
    .expect("named value types parse in variable declarations");
    assert!(matches!(
        &program.declarations[1],
        Declaration::Variable(variable) if variable.is_const
    ));
    let Declaration::Function(function) = &program.declarations[2] else {
        panic!()
    };
    assert!(matches!(
        &function.body.as_ref().unwrap().statements[1].kind,
        StatementKind::Variable(variable) if variable.is_const
    ));
}

#[test]
fn parses_nested_control_flow_for_clauses_classes_imports_and_exceptions() {
    let source = r#"
        muster <wagner/io>;
        muster "helpers.wpp";
        accord Named { command void introduce(); };
        formation Person : Named {
        public:
            string name;
            int age = 0;
            command void introduce() { signal << name << endline; }
        };
        command int main() {
            int counter = 0;
            march (int i = 0; i < 10; i++) {
                front (i % 2 == 0) { counter += i; }
                otherwise { hold (counter < 0) { rally; } }
            }
            parley { mutiny "failed"; } resolve (string reason) { signal << reason; }
            withdraw counter;
        }
    "#;
    let program = parse(source).expect("language constructs parse");
    assert_eq!(program.imports.len(), 2);
    let Declaration::Formation(person) = &program.declarations[1] else {
        panic!()
    };
    assert_eq!(person.implements, ["Named"]);
    let Declaration::Function(main) = &program.declarations[2] else {
        panic!()
    };
    let body = main.body.as_ref().unwrap();
    let StatementKind::For {
        initializer,
        body: loop_body,
        ..
    } = &body.statements[1].kind
    else {
        panic!()
    };
    assert!(matches!(initializer, Some(ForInitializer::Variable(_))));
    assert!(matches!(&loop_body.kind, StatementKind::Block(_)));
    assert!(matches!(
        &body.statements[2].kind,
        StatementKind::TryCatch { .. }
    ));
}

#[test]
fn pratt_parser_obeys_cpp_arithmetic_and_assignment_associativity() {
    let program = parse("command int f() { int x = 1 + 2 * 3 - 4; x = x = 5; withdraw x; }")
        .expect("expressions parse");
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let body = function.body.as_ref().unwrap();
    let StatementKind::Variable(variable) = &body.statements[0].kind else {
        panic!()
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::Subtract,
        left,
        ..
    } = &variable.initializer.as_ref().unwrap().kind
    else {
        panic!()
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::Add,
        right,
        ..
    } = &left.kind
    else {
        panic!()
    };
    assert!(matches!(
        &right.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::Multiply,
            ..
        }
    ));

    let StatementKind::Expression(assignment) = &body.statements[1].kind else {
        panic!()
    };
    let ExpressionKind::Assignment { value, .. } = &assignment.kind else {
        panic!()
    };
    assert!(
        matches!(&value.kind, ExpressionKind::Assignment { .. }),
        "assignment is right associative"
    );
}

#[test]
fn pratt_parser_orders_boolean_bitwise_and_comma_operators() {
    let program = parse("command bool f(bool a, bool b, bool c) { withdraw a || b && c; }")
        .expect("boolean expression parses");
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let StatementKind::Return(Some(expression)) =
        &function.body.as_ref().unwrap().statements[0].kind
    else {
        panic!()
    };
    let ExpressionKind::Binary {
        operator: BinaryOperator::LogicalOr,
        right,
        ..
    } = &expression.kind
    else {
        panic!("|| has lower precedence than &&");
    };
    assert!(matches!(
        &right.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::LogicalAnd,
            ..
        }
    ));

    let program = parse("command int g() { withdraw (1, 2); }").expect("comma expression parses");
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let StatementKind::Return(Some(expression)) =
        &function.body.as_ref().unwrap().statements[0].kind
    else {
        panic!()
    };
    assert!(matches!(
        &expression.kind,
        ExpressionKind::Binary {
            operator: BinaryOperator::Comma,
            ..
        }
    ));
}

#[test]
fn parses_loop_control_empty_statements_and_nested_scopes() {
    let program = parse(
        "command void flow(bool condition) { { int nested = 0; } front (condition) ; otherwise ; hold (condition) { advance; } march (;; ) { rally; } ceasefire; withdraw; }",
    )
    .expect("scopes and control statements parse");
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let statements = &function.body.as_ref().unwrap().statements;
    assert!(matches!(&statements[0].kind, StatementKind::Block(_)));
    assert!(matches!(
        &statements[1].kind,
        StatementKind::If {
            else_branch: Some(_),
            ..
        }
    ));
    let StatementKind::While { body, .. } = &statements[2].kind else {
        panic!()
    };
    let StatementKind::Block(while_block) = &body.kind else {
        panic!()
    };
    assert!(matches!(
        &while_block.statements[0].kind,
        StatementKind::Continue
    ));
    let StatementKind::For {
        initializer,
        condition,
        update,
        body,
    } = &statements[3].kind
    else {
        panic!()
    };
    assert!(initializer.is_none() && condition.is_none() && update.is_none());
    let StatementKind::Block(for_block) = &body.kind else {
        panic!()
    };
    assert!(matches!(
        &for_block.statements[0].kind,
        StatementKind::Break
    ));
    assert!(matches!(&statements[4].kind, StatementKind::Ceasefire));
    assert!(matches!(&statements[5].kind, StatementKind::Return(None)));
}

#[test]
fn parses_nested_calls_member_access_unary_and_conditional_expressions() {
    let program = parse("command int f() { withdraw factory.make(1, -2).value ? 3 : 4; }")
        .expect("postfix and conditional forms parse");
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let StatementKind::Return(Some(expression)) =
        &function.body.as_ref().unwrap().statements[0].kind
    else {
        panic!()
    };
    assert!(matches!(
        &expression.kind,
        ExpressionKind::Conditional { .. }
    ));
    let ExpressionKind::MemberAccess { object, member } = &(match &expression.kind {
        ExpressionKind::Conditional { condition, .. } => condition.kind.clone(),
        _ => unreachable!(),
    }) else {
        panic!()
    };
    assert_eq!(member, "value");
    assert!(matches!(&object.kind, ExpressionKind::Call { .. }));
}

#[test]
fn parses_import_forms_and_literal_categories() {
    let program = parse(
        "muster <wagner/math>; muster \"local.wpp\"; command void f() { bool b = true; char c = '\\n'; double d = 2.5; string s = \"ok\"; int n = 9; }",
    )
    .expect("imports and literals parse");
    assert_eq!(program.imports.len(), 2);
    let Declaration::Function(function) = &program.declarations[0] else {
        panic!()
    };
    let body = function.body.as_ref().unwrap();
    let literals: Vec<_> = body
        .statements
        .iter()
        .filter_map(|statement| {
            if let StatementKind::Variable(variable) = &statement.kind {
                variable
                    .initializer
                    .as_ref()
                    .map(|expression| &expression.kind)
            } else {
                None
            }
        })
        .collect();
    assert!(matches!(
        literals[0],
        &ExpressionKind::Literal(Literal::Boolean(true))
    ));
    assert!(matches!(
        literals[1],
        &ExpressionKind::Literal(Literal::Character('\n'))
    ));
    assert!(matches!(
        literals[2],
        &ExpressionKind::Literal(Literal::Floating(_))
    ));
    assert!(matches!(
        literals[3],
        &ExpressionKind::Literal(Literal::String(_))
    ));
    assert!(matches!(
        literals[4],
        &ExpressionKind::Literal(Literal::Integer(_))
    ));
}

#[test]
fn syntax_errors_include_filename_line_column_and_source_excerpt() {
    let error = parse_named("broken.wpp", "command int main() {\n  int value = 3\n}")
        .expect_err("missing semicolon must fail");
    let FrontendError::Parse(error) = error else {
        panic!("expected parser error")
    };
    assert_eq!((error.span.start.line, error.span.start.column), (3, 1));
    let rendered = error.to_string();
    assert!(rendered.contains("broken.wpp:3:1: error:"));
    assert!(rendered.contains("expected `;` after variable declaration"));
    assert!(rendered.contains("  }"));
}

#[test]
fn reports_mismatched_parentheses_and_missing_braces_at_the_failure_location() {
    let paren = parse_named(
        "paren.wpp",
        "command int f() { front (true { withdraw 0; } }",
    )
    .expect_err("mismatched paren must fail");
    let FrontendError::Parse(paren) = paren else {
        panic!()
    };
    assert_eq!((paren.span.start.line, paren.span.start.column), (1, 31));
    assert!(paren
        .message
        .contains("expected `)` after `front` condition"));

    let brace = parse_named("brace.wpp", "command int f() { withdraw 0;")
        .expect_err("missing brace must fail");
    let FrontendError::Parse(brace) = brace else {
        panic!()
    };
    assert_eq!((brace.span.start.line, brace.span.start.column), (1, 30));
    assert!(brace.message.contains("expected `}` before end of file"));
}

#[test]
fn rejects_trailing_commas_and_imports_after_declarations() {
    assert!(parse("command void f(int x,) {}").is_err());
    assert!(parse("command void f() { int a = 1, b = 2; }").is_err());
    let error = parse("command void f() {} muster <wagner/io>;").unwrap_err();
    let FrontendError::Parse(error) = error else {
        panic!()
    };
    assert!(error
        .message
        .contains("imports must appear before declarations"));
}
