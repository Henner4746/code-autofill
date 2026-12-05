//! keygen, manifest, sign and verify through the real executable, as the release workflow runs them.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EXE: &str = env!("CARGO_BIN_EXE_codehop-release");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("codehop-release-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(EXE);
    cmd.args(args).env_remove("CODEHOP_TEST_KEY");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn round_trip() {
    let dir = scratch("round-trip");
    let key_file = dir.join("update-signing-key.txt");
    let exe = dir.join("codehop-companion.exe");
    let apk = dir.join("codehop-2.0.1.apk");
    std::fs::write(&exe, b"MZ companion").unwrap();
    std::fs::write(&apk, b"PK apk").unwrap();

    // keygen: the private key goes to the file only, stdout carries the public key only
    let out = run(&["keygen", "--out", s(&key_file)], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let public = text(&out.stdout).trim().to_string();
    let private = std::fs::read_to_string(&key_file)
        .unwrap()
        .trim()
        .to_string();
    assert_eq!(public.len(), 44);
    assert_eq!(private.len(), 44);
    assert!(!text(&out.stdout).contains(&private));
    assert!(!text(&out.stderr).contains(&private));
    // never overwrites a key
    let again = run(&["keygen", "--out", s(&key_file)], &[]);
    assert_eq!(again.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&key_file).unwrap().trim(), private);

    // manifest
    let args = [
        "manifest",
        "--version",
        "2.0.1",
        "--released",
        "2026-12-04T12:00:00Z",
        "--companion",
        s(&exe),
        "--apk",
        s(&apk),
        "--version-code",
        "5",
    ];
    let out = run(&args, &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = text(&out.stdout);
    assert_eq!(json, text(&run(&args, &[]).stdout), "deterministic");
    let expected = format!(
        r#"{{
  "schema": 1,
  "version": "2.0.1",
  "released": "2026-12-04T12:00:00Z",
  "files": {{
    "android": {{
      "name": "codehop-2.0.1.apk",
      "size": 6,
      "sha256": "{}",
      "versionCode": 5
    }},
    "companion-windows-x64": {{
      "name": "codehop-companion.exe",
      "size": 12,
      "sha256": "{}"
    }}
  }}
}}
"#,
        codehop_core::update::sha256_hex(b"PK apk"),
        codehop_core::update::sha256_hex(b"MZ companion"),
    );
    assert_eq!(json, expected);
    let manifest = dir.join("update.json");
    std::fs::write(&manifest, &json).unwrap();

    // sign with the key from the environment
    let out = run(
        &["sign", "--key-env", "CODEHOP_TEST_KEY", s(&manifest)],
        &[("CODEHOP_TEST_KEY", &private)],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let sig = text(&out.stdout);
    assert!(!sig.contains(&private) && !text(&out.stderr).contains(&private));
    let sig_file = dir.join("update.json.sig");
    std::fs::write(&sig_file, &sig).unwrap();

    // verify with the public key, and through codehop-core
    let out = run(
        &["verify", "--pubkey", &public, s(&manifest), s(&sig_file)],
        &[],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).starts_with("ok: "));
    let key: [u8; 32] = base64_32(&public);
    let m = codehop_core::update::verify_manifest_with(json.as_bytes(), &sig, &[key]).unwrap();
    assert_eq!(m.file("android").unwrap().version_code, Some(5));

    // a tampered manifest or another key fails
    std::fs::write(&manifest, json.replace("2.0.1\"", "2.0.2\"")).unwrap();
    let out = run(
        &["verify", "--pubkey", &public, s(&manifest), s(&sig_file)],
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    std::fs::write(&manifest, &json).unwrap();
    let other = codehop_release::public_key_b64(&[3u8; 32]);
    let out = run(
        &["verify", "--pubkey", &other, s(&manifest), s(&sig_file)],
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    if codehop_core::update::TRUSTED_KEYS.is_empty() {
        let out = run(&["verify", "--trusted", s(&manifest), s(&sig_file)], &[]);
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("no update signing key"));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn companion_only_and_refusals() {
    let dir = scratch("companion-only");
    let exe = dir.join("codehop-companion.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    let base = [
        "manifest",
        "--version",
        "2.0.1",
        "--released",
        "2026-12-04T12:00:00Z",
    ];
    let out = run(&[&base[..], &["--companion", s(&exe)]].concat(), &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = text(&out.stdout);
    assert!(json.contains("companion-windows-x64") && !json.contains("android"));

    // A file name that is not plain, a bad version, an empty file
    let spaced = dir.join("codehop companion.exe");
    std::fs::write(&spaced, b"MZ").unwrap();
    assert_eq!(
        run(&[&base[..], &["--companion", s(&spaced)]].concat(), &[])
            .status
            .code(),
        Some(1)
    );
    let out = run(
        &[
            "manifest",
            "--version",
            "v2.0.1",
            "--released",
            "2026-12-04T12:00:00Z",
            "--companion",
            s(&exe),
        ],
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    let empty = dir.join("empty.exe");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(
        run(&[&base[..], &["--companion", s(&empty)]].concat(), &[])
            .status
            .code(),
        Some(1)
    );

    // sign refuses a file that is not a manifest, and a key that is not 32 bytes
    let manifest = dir.join("update.json");
    std::fs::write(&manifest, b"{}").unwrap();
    let seed = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
    let out = run(
        &["sign", "--key-env", "CODEHOP_TEST_KEY", s(&manifest)],
        &[("CODEHOP_TEST_KEY", seed)],
    );
    assert_eq!(out.status.code(), Some(1));
    std::fs::write(&manifest, &json).unwrap();
    let out = run(
        &["sign", "--key-env", "CODEHOP_TEST_KEY", s(&manifest)],
        &[("CODEHOP_TEST_KEY", "AAAA")],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!text(&out.stderr).contains("AAAA"));
    let out = run(
        &["sign", "--key-env", "CODEHOP_TEST_KEY", s(&manifest)],
        &[("CODEHOP_TEST_KEY", seed)],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout).trim(),
        codehop_release::sign_bytes(&[1u8; 32], json.as_bytes())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn base64_32(value: &str) -> [u8; 32] {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(value)
        .unwrap()
        .try_into()
        .unwrap()
}
