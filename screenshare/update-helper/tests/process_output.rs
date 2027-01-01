use orbitchat_update::process::{output, output_wait};
use std::process::Command;
use std::time::Duration;
use tempfile::tempdir;

// libtest writes a banner to stdout. Compile a standalone writer so the
// exact 64 KiB contract can be tested without shell or harness output.
#[test]
fn bounded_capture_keeps_exact_limits_and_drains_both_streams() {
    let root = tempdir().unwrap();
    let source = root.path().join("writer.rs");
    let writer = root
        .path()
        .join(format!("writer{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(
        &source,
        r#"
use std::io::{Read, Write};
fn main() {
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
    let mut args = std::env::args().skip(1);
    let out: usize = args.next().unwrap().parse().unwrap();
    let err: usize = args.next().unwrap().parse().unwrap();
    std::io::stderr().write_all(&vec![b'e';err]).unwrap();
    std::io::stdout().write_all(&vec![b'o';out]).unwrap();
    if args.next().is_some() {
        eprint!("fixture error");
        std::process::exit(13);
    }
}
"#,
    )
    .unwrap();
    let deadline = Duration::from_secs(60);
    output(
        Command::new("rustc").arg(&source).arg("-o").arg(&writer),
        deadline,
    )
    .unwrap();
    let bytes = output(Command::new(&writer).args(["65536", "65536"]), deadline).unwrap();
    assert_eq!(bytes, vec![b'o'; 65536]);
    for sizes in [["65537", "0"], ["0", "65537"], ["262144", "262144"]] {
        assert_eq!(
            output(Command::new(&writer).args(sizes), deadline)
                .unwrap_err()
                .code,
            "process"
        );
    }
    let failure = output_wait(Command::new(&writer).args(["128", "0", "fail"])).unwrap_err();
    assert_eq!(failure.code, "startup");
    assert!(failure.message.contains("fixture error"));
    assert!(!failure.message.contains("oooo"));
}

#[test]
fn failed_spawn_does_not_create_the_requested_executable() {
    let temp = tempdir().unwrap();
    let missing = temp.path().join("missing-updater");
    let err = output_wait(&mut Command::new(&missing)).unwrap_err();
    assert_eq!(err.code, "io");
    assert!(!missing.exists());
}
