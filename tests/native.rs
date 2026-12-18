use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("wpp-native-test-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create test directory");
        Self(path)
    }

    fn source(&self, filename: &str, source: &str) -> PathBuf {
        let path = self.0.join(filename);
        fs::write(&path, source).expect("write test source");
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wpp() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wpp"))
}

#[test]
fn compiles_control_flow_functions_structures_and_globals_to_native_elf() {
    let dir = TestDir::new();
    let source = dir.source(
        "native.wpp",
        r#"muster <wagner/console>;
int total = 1;
formation Counter {
    expose:
    int value = 2;
    void increment() { value++; }
};
int sum(int a, int b) { return a + b; }
double sum(double a, double b) { return a + b; }
int main() {
    Counter counter;
    int i = 0;
    hold (i < 3) { counter.increment(); i++; }
    march (int j = 0; j < 3; j++) { total += j; }
    front (total == 4 && counter.value == 5) {
        broadcast("ok:", sum(2, 3), " ", sum(1.5, 2.5), "\n");
        return 9;
    } otherwise {
        broadcast("bad\n");
        return 1;
    }
}
"#,
    );
    let executable = dir.0.join("native");
    let build = wpp()
        .args(["build"])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert_eq!(&fs::read(&executable).unwrap()[..4], b"\x7fELF");

    let run = Command::new(&executable)
        .output()
        .expect("run compiled program");
    assert_eq!(run.status.code(), Some(9));
    assert_eq!(run.stdout, b"ok:5 4\n");
}

#[test]
fn emits_llvm_ir_and_native_object_files() {
    let dir = TestDir::new();
    let source = dir.source(
        "hello.wpp",
        "muster <wagner/console>; int main() { broadcast(\"hello\\n\"); return 0; }",
    );
    let ir = dir.0.join("hello.ll");
    let object = dir.0.join("hello.o");
    for (flag, output) in [("--emit-llvm", &ir), ("--emit-obj", &object)] {
        let result = wpp()
            .args(["build"])
            .arg(&source)
            .arg(flag)
            .arg("-o")
            .arg(output)
            .output()
            .expect("launch wpp build");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    let bitcode = dir.0.join("hello.bc");
    let verification = Command::new("llvm-as")
        .arg(&ir)
        .arg("-o")
        .arg(bitcode)
        .output()
        .expect("launch llvm-as");
    assert!(
        verification.status.success(),
        "{}",
        String::from_utf8_lossy(&verification.stderr)
    );
    assert_eq!(&fs::read(object).unwrap()[..4], b"\x7fELF");
}

#[test]
fn compiles_arrays_pointers_fixed_width_numbers_and_scalar_output() {
    let dir = TestDir::new();
    let source = dir.source(
        "types.wpp",
        r#"muster <wagner/console>;
int main() {
    int values[2];
    int* pointer = &values[0];
    unsafe { *pointer = 41; }
    u32 count = 34;
    float small = 1.25f;
    double large = small + 2.5;
    bool active = true;
    char letter = 'Ω';
    string joined = "Wag" + "ner";
    broadcast(joined, ":", values[0] + 1, " ", count, " ", large, " ", active, " ", letter, " ", pointer, "\n");
    return 0;
}
"#,
    );
    let executable = dir.0.join("types");
    let build = wpp()
        .args(["build"])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(executable)
        .output()
        .expect("run compiled program");
    assert_eq!(run.status.code(), Some(0));
    let output = String::from_utf8(run.stdout).unwrap();
    assert!(
        output.starts_with("Wagner:42 34 3.75 true Ω 0x"),
        "{output}"
    );
    assert!(output.ends_with('\n'));
}

#[test]
fn run_builds_executes_and_propagates_native_exit_code_and_input() {
    let dir = TestDir::new();
    let source = dir.source(
        "input.wpp",
        r#"muster <wagner/console>;
int main() {
    string name;
    int number;
    double value;
    bool enabled;
    char letter;
    receive(name);
    receive(number);
    receive(value);
    receive(enabled);
    receive(letter);
    broadcast("hello ", name, " ", number, " ", value, " ", enabled, " ", letter, "\n");
    return 6;
}
"#,
    );
    let mut child = wpp()
        .arg("run")
        .arg(&source)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch wpp run");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"Ada\n42\n3.5\n1\nZ\n")
        .unwrap();
    let result = child.wait_with_output().expect("wait for wpp run");
    assert_eq!(
        result.status.code(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"hello Ada 42 3.5 true Z\n");
}

#[test]
fn links_functions_from_quoted_imported_modules() {
    let dir = TestDir::new();
    dir.source(
        "math.wpp",
        "namespace arithmetic { int twice(int value) { return value * 2; } }",
    );
    let source = dir.source(
        "main.wpp",
        r#"muster "math.wpp";
int main() {
    front (arithmetic::twice(21) == 42) { return 0; }
    otherwise { return 1; }
}
"#,
    );
    let executable = dir.0.join("main");
    let build = wpp()
        .args(["build"])
        .arg(source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(executable)
        .output()
        .expect("run compiled program");
    assert_eq!(run.status.code(), Some(0));
}

#[test]
fn invalid_native_input_reports_a_runtime_error_and_nonzero_exit() {
    let dir = TestDir::new();
    let source = dir.source(
        "bad-input.wpp",
        "muster <wagner/console>; int main() { int value; receive(value); return 0; }",
    );
    let mut child = wpp()
        .arg("run")
        .arg(source)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch wpp run");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"not a number\n")
        .unwrap();
    let result = child.wait_with_output().expect("wait for wpp run");
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(result.stdout, b"wpp: input error\n");
}

#[test]
fn rejects_semantically_invalid_program_before_creating_output() {
    let dir = TestDir::new();
    let source = dir.source("bad.wpp", "int main() { int value = \"bad\"; return 0; }");
    let output = dir.0.join("bad");
    let result = wpp()
        .args(["build"])
        .arg(source)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("launch wpp build");
    assert!(!result.status.success());
    assert!(!output.exists());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("cannot initialize `int` with `string`")
    );
}

#[test]
fn compiles_heap_memory_pointer_operations_and_pointer_parameters_natively() {
    let dir = TestDir::new();
    let source = dir.source(
        "memory.wpp",
        r#"muster <wagner/console>;
int* next(int* pointer) {
    unsafe { return pointer + 1; }
}
int main() {
    int* values = claim(8);
    unsafe {
        values[0] = 40;
        values[1] = 2;
    }
    int* first = values;
    int** address = &first;
    int* second = next(first);
    unsafe {
        **address += 1;
        *second += 3;
        broadcast(**address, ":", *second, ":", second - first, ":", second > first, "\n");
    }
    release(values);
    first = nullptr;
    release(nullptr);
    front (first == nullptr) { return 0; }
    return 1;
}
"#,
    );
    let executable = dir.0.join("memory");
    let build = wpp()
        .args(["build"])
        .arg(source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(executable)
        .output()
        .expect("run compiled memory program");
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(run.stdout, b"41:5:1:true\n");
}

#[test]
fn enforces_fixed_array_bounds_and_declared_stack_limit() {
    let dir = TestDir::new();
    let source = dir.source(
        "bounds.wpp",
        "int main() { int values[2]; int index = 2; return values[index]; }",
    );
    let executable = dir.0.join("bounds");
    let build = wpp()
        .args(["build"])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(executable)
        .output()
        .expect("run bounds-checking program");
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(run.stdout, b"wpp: array index out of bounds\n");

    let oversized = dir.source(
        "oversized.wpp",
        "int main() { byte values[1048577]; return 0; }",
    );
    let rejected = wpp()
        .args(["build"])
        .arg(oversized)
        .arg("-o")
        .arg(dir.0.join("oversized"))
        .output()
        .expect("launch wpp build");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("1024 KiB per-function limit"));
}

#[test]
fn reports_zero_size_and_os_allocation_failures() {
    let dir = TestDir::new();
    let zero = dir.source(
        "zero-claim.wpp",
        "int main() { byte* memory = claim(0); return memory == nullptr ? 0 : 1; }",
    );
    let zero_executable = dir.0.join("zero-claim");
    let build = wpp()
        .args(["build"])
        .arg(zero)
        .arg("-o")
        .arg(&zero_executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(zero_executable)
        .output()
        .expect("run zero-size allocation program");
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(run.stdout, b"wpp: allocation error\n");

    let negative = dir.source(
        "negative-claim.wpp",
        "int main() { byte* memory = claim(-1); return memory == nullptr ? 0 : 1; }",
    );
    let negative_executable = dir.0.join("negative-claim");
    let build = wpp()
        .args(["build"])
        .arg(negative)
        .arg("-o")
        .arg(&negative_executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(negative_executable)
        .output()
        .expect("run negative-size allocation program");
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(run.stdout, b"wpp: allocation error\n");

    let large = dir.source(
        "large-claim.wpp",
        "muster <wagner/console>; int main() { byte* memory = claim(134217728); broadcast(memory); return 0; }",
    );
    let large_executable = dir.0.join("large-claim");
    let build = wpp()
        .args(["build"])
        .arg(large)
        .arg("-o")
        .arg(&large_executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new("sh")
        .args(["-c", "ulimit -v 65536; exec \"$1\"", "wpp-test"])
        .arg(&large_executable)
        .output()
        .expect("run allocation test with a restricted address space");
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(run.stdout, b"wpp: allocation error\n");
}

#[test]
fn emits_natural_structure_layout_for_mixed_alignment_fields() {
    let dir = TestDir::new();
    let source = dir.source(
        "layout.wpp",
        "muster <wagner/console>; formation HardwareRegister { expose: byte status; byte control; int value; }; int main() { HardwareRegister register; HardwareRegister* raw = &register; unsafe { raw->status = 1; raw->control = 2; raw->value = 3; } broadcast(raw); return register.status + register.control + register.value - 6; }",
    );
    let ir = dir.0.join("layout.ll");
    let build = wpp()
        .args(["build"])
        .arg(&source)
        .arg("--emit-llvm")
        .arg("-o")
        .arg(&ir)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let ir_text = fs::read_to_string(ir).unwrap();
    assert!(ir_text.contains("= type { i8, i8, i32 }"), "{ir_text}");

    let executable = dir.0.join("layout");
    let build = wpp()
        .args(["build"])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("launch wpp build");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(executable)
        .output()
        .expect("run mixed-layout formation program");
    assert_eq!(run.status.code(), Some(0));
}
