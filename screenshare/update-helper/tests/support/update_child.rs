//! Standalone helper for process_output. Only reads and writes its temporary directory.
use std::{
    env, fs,
    io::Write,
    time::{Duration, Instant},
};

fn main() {
    let exe = env::current_exe().unwrap();
    let root = exe.parent().unwrap();
    let args: Vec<_> = env::args().skip(1).collect();
    match args[0].as_str() {
        "--build-info" => {
            std::io::stdout()
                .write_all(&fs::read(exe.with_extension("json")).unwrap())
                .unwrap();
        }
        "--verify-ui" | "--verify-media" => {
            let probe = args[0].trim_start_matches("--verify-");
            fs::write(root.join(probe), b"checked").unwrap();
            if root.join(format!("fail-{probe}")).exists() {
                eprintln!("{probe} unavailable");
                std::process::exit(11);
            }
        }
        "--hold" => {
            fs::write(root.join("owner-ready"), b"").unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            while !root.join("release").exists() {
                assert!(Instant::now() < deadline, "test did not release its owner");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        "--timeout" => {
            let lock = fs::File::create(root.join("timeout-lock")).unwrap();
            lock.lock().unwrap();
            fs::write(root.join("lock-acquired"), std::process::id().to_string()).unwrap();
            std::io::stdout().write_all(&[b'o'; 8192]).unwrap();
            std::io::stderr().write_all(&[b'e'; 8192]).unwrap();
            std::thread::sleep(Duration::from_secs(8));
            fs::write(root.join("unexpected-completion"), b"late").unwrap();
        }
        "--update-startup" => {
            let transaction = std::path::Path::new(&args[1]);
            assert_eq!(
                transaction.canonicalize().unwrap(),
                env::current_dir().unwrap().canonicalize().unwrap()
            );
            assert_eq!(&args[3..], ["--renderer", "software"]);
            let lock = fs::File::create(transaction.join("child-lock")).unwrap();
            lock.lock().unwrap();
            let mode = fs::read_to_string(transaction.join("mode")).unwrap();
            if mode == "exit" {
                return;
            }
            let nonce = &args[2];
            let pid = std::process::id();
            let receipt = format!(
                r#"{{"schema":1,"pid":{pid},"nonce":"{nonce}","version":"2.0.0","update_trust_identity":"fixture"}}"#
            );
            fs::write(
                "ready.tmp",
                if mode == "malformed" { "{" } else { &receipt },
            )
            .unwrap();
            fs::rename("ready.tmp", "startup-ready.json").unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline && !transaction.join("release").exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        _ => panic!("unexpected command"),
    }
}
