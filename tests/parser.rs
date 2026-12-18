use wpp::ast::{BinaryOperator, Declaration, ExpressionKind, Literal, StatementKind, TypeKind};
use wpp::parser::{parse, parse_named, FrontendError};

#[test]
fn parses_new_hello_world_and_broadcast_call() {
    let program = parse("muster <wagner/console>; void greet() { broadcast(\"Hello!\"); } int main() { greet(); return 0; }")
        .expect("new syntax parses");
    assert_eq!(program.imports.len(), 1);
    let Declaration::Function(greet) = &program.declarations[0] else {
        panic!()
    };
    let StatementKind::Expression(call) = &greet.body.as_ref().unwrap().statements[0].kind else {
        panic!()
    };
    assert!(matches!(&call.kind, ExpressionKind::Call { .. }));
    let Declaration::Function(main) = &program.declarations[1] else {
        panic!()
    };
    assert!(matches!(
        &main.body.as_ref().unwrap().statements[1].kind,
        StatementKind::Return(Some(_))
    ));
}

#[test]
fn parses_prototypes_constants_fixed_width_and_pointer_array_types() {
    let program = parse("int add(int a, int b); constant int MAX_SIZE = 1024; int* find(i32 values[4]); void f() { byte* p; i64 matrix[3][2]; }")
        .expect("types and declarations parse");
    let Declaration::Function(proto) = &program.declarations[0] else {
        panic!()
    };
    assert!(proto.body.is_none());
    let Declaration::Variable(constant) = &program.declarations[1] else {
        panic!()
    };
    assert!(constant.is_constant);
    let Declaration::Function(find) = &program.declarations[2] else {
        panic!()
    };
    assert_eq!(find.return_type.pointer_depth, 1);
    assert_eq!(find.parameters[0].ty.array_dimensions.len(), 1);
    let Declaration::Function(f) = &program.declarations[3] else {
        panic!()
    };
    let StatementKind::Variable(pointer) = &f.body.as_ref().unwrap().statements[0].kind else {
        panic!()
    };
    assert_eq!(pointer.ty.kind, TypeKind::Byte);
    assert_eq!(pointer.ty.pointer_depth, 1);
}

#[test]
fn parses_structures_interfaces_enums_and_namespaces() {
    let program = parse("interface Damageable { void damage(int amount); }; enum Color { Red, Green, Blue }; namespace game { formation Player : Damageable { expose: int health; conceal: void secret(); void damage(int amount) { health -= amount; } }; } ")
        .expect("declaration forms parse");
    assert!(matches!(
        &program.declarations[0],
        Declaration::Interface(_)
    ));
    assert!(matches!(&program.declarations[1], Declaration::Enum(_)));
    let Declaration::Namespace(namespace) = &program.declarations[2] else {
        panic!()
    };
    assert_eq!(namespace.name, "game");
    let Declaration::Formation(player) = &namespace.declarations[0] else {
        panic!()
    };
    assert_eq!(player.implements, ["Damageable"]);
}

#[test]
fn parses_nested_control_flow_and_scope_statements() {
    let program = parse("int main() { int age = 20; front (age >= 18) { broadcast(\"Adult\"); } otherwise { broadcast(\"Minor\"); } hold (age < 100) { age++; } march (int i = 0; i < 10; i++) { broadcast(i); } return 0; }")
        .expect("control flow parses");
    let Declaration::Function(main) = &program.declarations[0] else {
        panic!()
    };
    let statements = &main.body.as_ref().unwrap().statements;
    assert!(matches!(
        &statements[1].kind,
        StatementKind::If {
            else_branch: Some(_),
            ..
        }
    ));
    assert!(matches!(&statements[2].kind, StatementKind::While { .. }));
    assert!(matches!(&statements[3].kind, StatementKind::For { .. }));
}

#[test]
fn parses_unsafe_blocks_and_null_pointer_literals() {
    let program = parse(
        "int main() { int* pointer = nullptr; unsafe { *pointer = 4; } return pointer == nullptr ? 0 : 1; }",
    )
    .expect("unsafe blocks and nullptr parse");
    let Declaration::Function(main) = &program.declarations[0] else {
        panic!()
    };
    let statements = &main.body.as_ref().unwrap().statements;
    assert!(matches!(&statements[1].kind, StatementKind::Unsafe(_)));
    let StatementKind::Variable(pointer) = &statements[0].kind else {
        panic!()
    };
    assert!(matches!(
        pointer.initializer.as_ref().map(|value| &value.kind),
        Some(ExpressionKind::Literal(Literal::NullPointer))
    ));
}

#[test]
fn pratt_parser_obeys_arithmetic_boolean_and_assignment_precedence() {
    let program = parse("int f(bool a, bool b, bool c) { int x = 1 + 2 * 3 - 4; x = x = 5; front (a || b && c) return x; return 0; }")
        .expect("expressions parse");
    let Declaration::Function(f) = &program.declarations[0] else {
        panic!()
    };
    let statements = &f.body.as_ref().unwrap().statements;
    let StatementKind::Variable(variable) = &statements[0].kind else {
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
    assert!(
        matches!(&left.kind, ExpressionKind::Binary { operator: BinaryOperator::Add, right, .. } if matches!(&right.kind, ExpressionKind::Binary { operator: BinaryOperator::Multiply, .. }))
    );
    let StatementKind::Expression(assignment) = &statements[1].kind else {
        panic!()
    };
    assert!(
        matches!(&assignment.kind, ExpressionKind::Assignment { value, .. } if matches!(&value.kind, ExpressionKind::Assignment { .. }))
    );
    let StatementKind::If { condition, .. } = &statements[2].kind else {
        panic!()
    };
    assert!(
        matches!(&condition.kind, ExpressionKind::Binary { operator: BinaryOperator::LogicalOr, right, .. } if matches!(&right.kind, ExpressionKind::Binary { operator: BinaryOperator::LogicalAnd, .. }))
    );
}

#[test]
fn parses_member_calls_indexing_address_and_dereference() {
    let program = parse("formation Item { expose: int value; void set(int x) { value = x; } }; int f(Item* item, int values[3]) { item->value = 2; item.set(values[0]); return *(&values[0]); }")
        .expect("dot access, calls and pointer expressions parse");
    let Declaration::Function(f) = &program.declarations[1] else {
        panic!()
    };
    assert!(matches!(
        &f.body.as_ref().unwrap().statements[0].kind,
        StatementKind::Expression(_)
    ));
}

#[test]
fn reports_missing_semicolons_parentheses_and_braces_at_exact_locations() {
    let error = parse_named("bad.wpp", "int main() {\n  int value = 3\n}").unwrap_err();
    let FrontendError::Parse(error) = error else {
        panic!()
    };
    assert_eq!((error.span.start.line, error.span.start.column), (3, 1));
    assert!(error.to_string().contains("bad.wpp:3:1: error:"));

    let error = parse_named("paren.wpp", "int f() { front (true { return 0; } }").unwrap_err();
    let FrontendError::Parse(error) = error else {
        panic!()
    };
    assert!(error
        .message
        .contains("expected `)` after `front` condition"));

    let error = parse_named("brace.wpp", "int f() { return 0;").unwrap_err();
    let FrontendError::Parse(error) = error else {
        panic!()
    };
    assert!(error.message.contains("expected `}` before end of file"));
}

#[test]
fn old_command_withdraw_and_stream_syntax_is_not_accepted() {
    assert!(parse("command int main() { withdraw 0; }").is_err());
    assert!(parse("int main() { signal << 1; return 0; }").is_err());
}

#[test]
fn parses_char_and_string_literals() {
    let program = parse("void f() { char c = 'x'; string s = \"hello\"; bool b = true; }").unwrap();
    let Declaration::Function(f) = &program.declarations[0] else {
        panic!()
    };
    let StatementKind::Variable(character) = &f.body.as_ref().unwrap().statements[0].kind else {
        panic!()
    };
    assert!(matches!(
        &character.initializer.as_ref().unwrap().kind,
        ExpressionKind::Literal(Literal::Character('x'))
    ));
}
