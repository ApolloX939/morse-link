use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use morse_core::secure::{PrivateKey, PublicKey};

fn server(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_morse-server"))
        .args(arguments)
        .output()
        .unwrap()
}

fn key_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_file(&path);
    path
}

#[test]
fn keygen_saves_the_private_key_and_prints_only_the_public_key() {
    let path = key_path("new.key");
    let output = server(&["keygen", path.to_str().unwrap()]);
    assert!(output.status.success());

    let private = PrivateKey::from_hex(&fs::read_to_string(&path).unwrap()).unwrap();
    let printed = String::from_utf8(output.stdout).unwrap();
    assert_eq!(PublicKey::from_hex(&printed), Ok(private.public()));
}

#[test]
fn keygen_never_replaces_a_key() {
    let path = key_path("kept.key");
    fs::write(&path, "precious").unwrap();
    let output = server(&["keygen", path.to_str().unwrap()]);
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), "precious");
}

#[test]
fn does_not_start_without_a_key() {
    let path = key_path("missing.key");
    let output = server(&["127.0.0.1:0", path.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(String::from_utf8(output.stderr).unwrap().contains("keygen"));
}
