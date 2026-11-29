use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn subprocess_accepts_jsonl_and_emits_one_structured_response_per_line() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_harness-rs-exec"))
        .arg("--jsonl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn exec protocol");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            br#"{"command":"chat","input":"hello"}
{"command":"exec","prompt":"run"}
{"command":"chat"}
"#,
        )
        .unwrap();
    let output = child.wait_with_output().expect("collect protocol output");
    assert!(output.status.success());
    let lines: Vec<serde_json::Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["type"], "result");
    assert_eq!(lines[1]["command"], "exec");
    assert_eq!(lines[2]["code"], "missing_input");
}
