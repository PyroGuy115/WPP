use std::collections::HashMap;

use wpp::ast::ImportPath;
use wpp::parser::parse;
use wpp::semantic::{analyze_named, analyze_with_modules, SemanticError};

fn analyze_source(source: &str) -> Result<wpp::semantic::SemanticModel, Vec<SemanticError>> {
    let program = parse(source).expect("test source must parse");
    analyze_named("<memory>", Some(source), &program)
}

fn one_error(source: &str) -> SemanticError {
    let errors = analyze_source(source).expect_err("semantic validation should fail");
    assert!(!errors.is_empty());
    errors.into_iter().next().unwrap()
}

#[test]
fn accepts_new_syntax_functions_structures_and_console_output() {
    let model = analyze_source(
        "muster <wagner/console>; void greet() { broadcast(\"Hello!\"); } int add(int a, int b) { return a + b; } int main() { greet(); return add(10, 20); }",
    )
    .expect("well-typed program passes");
    assert!(model.symbols.functions.contains_key("main"));
    assert_eq!(model.symbols.imported_modules.len(), 1);
}

#[test]
fn diagnoses_initializer_and_assignment_type_mismatches_at_the_value() {
    let error = one_error("int main() { int age = \"hello\"; return 0; }");
    assert!(error
        .message
        .contains("cannot initialize `int` with `string`"));
    assert!(error.span.start.column > 20);
    let rendered = error.to_string();
    assert!(rendered.contains("error:"));
    assert!(rendered.contains("--> <memory>:1:"));
    assert!(rendered.contains("^^^^^^^"));

    let error = one_error("int main() { int age = 4; age = \"old\"; return age; }");
    assert!(error.message.contains("cannot assign `string` to `int`"));
}

#[test]
fn catches_undefined_duplicate_and_out_of_scope_variables() {
    let error = one_error("int main() { return username; }");
    assert!(error.message.contains("undefined variable `username`"));

    let error = one_error("int main() { int value = 1; int value = 2; return value; }");
    assert!(error.message.contains("duplicate variable `value`"));

    let error = one_error("int main() { { int nested = 1; } return nested; }");
    assert!(error.message.contains("undefined variable `nested`"));
}

#[test]
fn permits_nested_shadowing_and_checks_uninitialized_reads() {
    analyze_source(
        "muster <wagner/console>; int main() { int value = 1; { int value = 2; broadcast(value); } return value; }",
    )
    .expect("nested scopes permit shadowing");
    let error = one_error("int main() { int value; return value; }");
    assert!(error
        .message
        .contains("may be read before it is initialized"));
}

#[test]
fn console_output_requires_its_standard_library_import() {
    let error = one_error("int main() { broadcast(1); return 0; }");
    assert!(error.message.contains("undefined function `broadcast`"));

    analyze_source(
        "int broadcast(int value) { return value; } int main() { return broadcast(3); }",
    )
    .expect("a user-defined broadcast function works without importing the console module");

    let error =
        one_error("int target() { return 0; } int main() { int target = 1; return target(); }");
    assert!(error.message.contains("variable `target` is not callable"));
}

#[test]
fn validates_function_overloads_arguments_prototypes_and_recursion() {
    analyze_source("int calculate(int a, int b); int calculate(int x, int y) { return x * y + 10; } double calculate(double x) { return x; } int take(i16 value) { return 1; } int take(i32 value) { return 2; } int recurse(int n) { front (n == 0) return 0; otherwise return recurse(n - 1); } int main() { i8 small = 2; return calculate(2, 3) + take(small) + recurse(1); }")
        .expect("matching prototype, overloads and recursion pass");

    let error = one_error("int f(int value) { return value; } int main() { return f(\"wrong\"); }");
    assert!(error
        .message
        .contains("argument 1 to `f` expects `int`, found `string`"));

    let error = one_error("int f() { return; }");
    assert!(error
        .message
        .contains("return requires a value of type `int`"));

    let error = one_error("void f() { return 1; }");
    assert!(error
        .message
        .contains("void function cannot return a value"));

    let error = one_error("int f(int value, int value) { return value; }");
    assert!(error.message.contains("duplicate parameter `value`"));

    let error = one_error("int f() { return 0; } int f() { return 1; }");
    assert!(error.message.contains("is defined more than once"));

    let error = one_error("int f(bool condition) { front (condition) return 1; }");
    assert!(error.message.contains("may finish without returning `int`"));
}

#[test]
fn validates_conditions_loops_and_return_types() {
    let error = one_error("int main() { front (1) return 0; return 0; }");
    assert!(error
        .message
        .contains("front condition must have type `bool`"));
    let error = one_error("void f() { rally; }");
    assert!(error
        .message
        .contains("`rally` is only valid inside a loop"));
    let error = one_error("void f() { advance; }");
    assert!(error
        .message
        .contains("`advance` is only valid inside a loop"));
    analyze_source("void f(bool condition) { hold (condition) { march (int i = 0; i < 4; i++) { rally; } advance; } }")
        .expect("loop controls inside loops pass");
}

#[test]
fn checks_constants_pointer_types_dereference_and_array_bounds() {
    analyze_source(
        "int main() { int value = 3; int* pointer = &value; unsafe { *pointer = 5; } return value; }",
    )
    .expect("valid pointer reads and writes pass");

    let array_model = analyze_source("int first(int values[]) { unsafe { return values[0]; } }")
        .expect("unsized array parameter is valid");
    assert_eq!(
        array_model.symbols.functions["first"][0].parameter_types[0],
        wpp::semantic::Type::Array(Box::new(wpp::semantic::Type::Int), None)
    );
    assert_eq!(
        wpp::semantic::Type::Array(Box::new(wpp::semantic::Type::Int), Some(2))
            .conversion_cost_to(&array_model.symbols.functions["first"][0].parameter_types[0]),
        Some(1)
    );
    analyze_source("int first(int values[]) { unsafe { return values[0]; } } int main() { int values[2]; return first(values); }")
        .expect("fixed arrays decay to compatible unsized array parameters");

    let error = one_error("int main() { byte value = 1; int* pointer = &value; return 0; }");
    assert!(error
        .message
        .contains("cannot initialize `int*` with `byte*`"));

    let error = one_error("int main() { constant int MAX = 3; MAX = 4; return 0; }");
    assert!(error.message.contains("cannot assign to a constant"));

    let error = one_error("int main() { int values[2]; return values[2]; }");
    assert!(error.message.contains("out of bounds"));

    let error = one_error("int main() { int values[2]; return values[-1]; }");
    assert!(error.message.contains("index -1 is out of bounds"));

    let error = one_error("int main() { int values[2]; return values[true]; }");
    assert!(error.message.contains("array index must be an integer"));

    let error = one_error("int main() { int value = 2; int* pointer = value; return 0; }");
    assert!(error
        .message
        .contains("cannot initialize `int*` with `int`"));
}

#[test]
fn checks_structure_members_methods_access_and_interface_conformance() {
    analyze_source("interface Damageable { void damage(int amount); }; formation Player : Damageable { expose: int health; void damage(int amount) { health -= amount; } }; int main() { Player player; player.damage(3); player.health = 10; return player.health; }")
        .expect("exposed method fulfills interface and field access is valid");

    let error = one_error(
        "formation Player { conceal: int health; }; int main() { Player p; return p.health; }",
    );
    assert!(error
        .message
        .contains("member `health` of `Player` is concealed"));

    let error = one_error("formation Player {}; int main() { Player p; return p.missing; }");
    assert!(error.message.contains("has no member `missing`"));

    let error = one_error("formation Player { conceal: void hidden() {} }; int main() { Player p; p.hidden; return 0; }");
    assert!(error
        .message
        .contains("method `hidden` of `Player` is concealed"));

    let error = one_error("formation Player { expose: int health; }; int main() { Player p; p.health = \"broken\"; return 0; }");
    assert!(error.message.contains("cannot assign `string` to `int`"));

    let error = one_error("formation Player { expose: void update() {} }; int main() { constant Player p = Player(); p.update(); return 0; }");
    assert!(error
        .message
        .contains("cannot call a method on a constant formation value"));

    let error = one_error("interface I { void f(); }; formation A : I {}; ");
    assert!(error.message.contains("does not provide exposed method"));
}

#[test]
fn handles_enums_namespaces_and_duplicate_declarations() {
    analyze_source("enum Color { Red, Green }; namespace game { int value() { return 4; } } int main() { Color color = Color::Red; front (color == Color::Green) return game::value(); return 0; }")
        .expect("enum and namespace identifiers resolve");

    let error = one_error("int value; int value; int main() { return 0; }");
    assert!(error
        .message
        .contains("duplicate or conflicting declaration of `value`"));
}

#[test]
fn resolves_function_calls_imported_from_another_module() {
    let root_source = "muster \"math.wpp\"; int main() { return add(20, 22); }";
    let root = parse(root_source).unwrap();
    let module = parse("int add(int left, int right) { return left + right; }").unwrap();
    let modules = HashMap::from([(ImportPath::File("math.wpp".into()), module)]);
    analyze_with_modules("main.wpp", Some(root_source), &root, &modules)
        .expect("imported function resolves and type checks");

    let errors = analyze_with_modules("main.wpp", Some(root_source), &root, &HashMap::new())
        .expect_err("missing imported module must be diagnosed");
    assert!(errors[0].message.contains("cannot resolve imported module"));
}

#[test]
fn rejects_unsafe_narrowing_and_invalid_pointer_operations() {
    let error = one_error("int main() { i8 small = 200; return 0; }");
    assert!(error.message.contains("cannot initialize `i8` with `int`"));

    let error = one_error("int main() { int value = 1; unsafe { return *value; } }");
    assert!(error
        .message
        .contains("cannot dereference non-pointer type `int`"));

    let error = one_error("int main() { int value = 1; int* pointer = &value; return *pointer; }");
    assert!(error
        .message
        .contains("raw pointer dereference requires an `unsafe` block"));

    let error =
        one_error("int main() { int value = 1; int* pointer = &value; pointer++; return 0; }");
    assert!(error
        .message
        .contains("pointer arithmetic requires an `unsafe` block"));

    let error =
        one_error("int main() { int value = 1; int* pointer = &value; return pointer[0]; }");
    assert!(error
        .message
        .contains("raw pointer indexing requires an `unsafe` block"));

    let error = one_error("int first(int values[]) { return values[0]; }");
    assert!(error
        .message
        .contains("raw pointer indexing requires an `unsafe` block"));

    analyze_source("int main() { int value = 1; int* pointer = &value; int** address = &pointer; unsafe { pointer = pointer + 1; pointer--; } pointer = nullptr; front (pointer == nullptr) return 0; unsafe { return **address; } }")
        .expect("pointer types, nullptr and unsafe pointer arithmetic pass");

    analyze_source("int main() { byte* memory = claim(32); unsafe { memory[0] = 7; } release(memory); release(nullptr); return 0; }")
        .expect("allocation and deallocation accept raw pointer values and nullptr");

    let error = one_error("int main() { release(42); return 0; }");
    assert!(error
        .message
        .contains("release` requires a pointer or `nullptr`"));

    analyze_source("int main() { i8 small = 2; int wider = small; return wider; }")
        .expect("lossless integer widening is permitted");
}
