//! Maintainer tool for the signed update manifests of Codehop releases (see `codehop_core::update`).
//!
//! ```text
//! codehop-release keygen --out <private-key-file>
//! codehop-release manifest --version V --released RFC3339 [--companion <exe>] [--apk <apk> --version-code N]
//! codehop-release sign --key-env VAR <file>
//! codehop-release verify (--pubkey B64 | --trusted) <file> <sigfile>
//! ```
//!
//! `keygen` writes the 32-byte Ed25519 seed as standard Base64 to a new file and prints only the public key (Base64)
//! on stdout; the private key is never printed. `manifest` prints `update.json` on stdout (fixed key order, two-space
//! indentation, a final newline). `sign` reads the Base64 seed from an environment variable and prints the Base64
//! signature over the file's exact bytes. `verify` checks a signature and the manifest's shape, against one public key
//! or against the keys built into `codehop_core::update::TRUSTED_KEYS`.
//!
//! Exit codes: 0 success, 1 failure (bad key, bad signature, unreadable file), 2 usage error.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use codehop_core::update::{self, FileEntry, Manifest};
use ed25519_dalek::{Signer, SigningKey};

/// A failure, with the exit code the command ends with.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    /// 1: the operation failed; 2: the command line is wrong.
    pub code: i32,
    /// The message for stderr.
    pub message: String,
}

impl Failure {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

/// What a command prints: `stdout` is the result, `stderr` an optional note for the person running it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Printed on stdout as is.
    pub stdout: String,
    /// Printed on stderr as is.
    pub stderr: String,
}

/// Usage text.
pub const USAGE: &str = "\
usage: codehop-release keygen --out <private-key-file>
       codehop-release manifest --version V --released RFC3339 [--companion <exe>] [--apk <apk> --version-code N]
       codehop-release sign --key-env VAR <file>
       codehop-release verify (--pubkey B64 | --trusted) <file> <sigfile>
";

/// Runs a command line (without the program name). `env` reads environment variables (`sign --key-env`).
pub fn run(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Result<Output, Failure> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Failure::usage(USAGE));
    };
    match command.as_str() {
        "keygen" => keygen(rest),
        "manifest" => manifest(rest),
        "sign" => sign(rest, env),
        "verify" => verify(rest),
        "help" | "--help" | "-h" => Ok(Output {
            stdout: USAGE.into(),
            stderr: String::new(),
        }),
        other => Err(Failure::usage(format!(
            "unknown command {other:?}\n{USAGE}"
        ))),
    }
}

/// Options `--name value` plus positional arguments; `flags` are options without a value.
struct Args {
    options: BTreeMap<String, String>,
    flags: Vec<String>,
    positional: Vec<String>,
}

fn parse_args(args: &[String], with_value: &[&str], flags: &[&str]) -> Result<Args, Failure> {
    let mut out = Args {
        options: BTreeMap::new(),
        flags: Vec::new(),
        positional: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if with_value.contains(&arg.as_str()) {
            let value = it
                .next()
                .ok_or_else(|| Failure::usage(format!("{arg} needs a value")))?;
            if out.options.insert(arg.clone(), value.clone()).is_some() {
                return Err(Failure::usage(format!("{arg} given twice")));
            }
        } else if flags.contains(&arg.as_str()) {
            out.flags.push(arg.clone());
        } else if arg.starts_with("--") {
            return Err(Failure::usage(format!("unknown option {arg}")));
        } else {
            out.positional.push(arg.clone());
        }
    }
    Ok(out)
}

/// Decodes a Base64 value that must be exactly 32 bytes (a seed or a public key).
fn decode_32(value: &str, what: &str) -> Result<[u8; 32], Failure> {
    STANDARD
        .decode(value.trim())
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| Failure::failed(format!("{what} is not Base64 of 32 bytes")))
}

/// The public key of a seed, standard Base64.
pub fn public_key_b64(seed: &[u8; 32]) -> String {
    STANDARD.encode(SigningKey::from_bytes(seed).verifying_key().to_bytes())
}

/// The public key as a Rust array for `codehop_core::update::TRUSTED_KEYS`.
pub fn public_key_rust(seed: &[u8; 32]) -> String {
    let bytes = SigningKey::from_bytes(seed).verifying_key().to_bytes();
    let hex: Vec<String> = bytes.iter().map(|b| format!("0x{b:02x}")).collect();
    format!("[{}]", hex.join(", "))
}

fn keygen(args: &[String]) -> Result<Output, Failure> {
    let a = parse_args(args, &["--out"], &[])?;
    let Some(out) = a.options.get("--out") else {
        return Err(Failure::usage("keygen needs --out <private-key-file>"));
    };
    if !a.positional.is_empty() {
        return Err(Failure::usage("keygen takes no positional arguments"));
    }
    let mut rng = getrandom::rand_core::UnwrapErr(getrandom::SysRng);
    let key = SigningKey::generate(&mut rng);
    let seed = key.to_bytes();
    write_new_private(
        Path::new(out),
        format!("{}\n", STANDARD.encode(seed)).as_bytes(),
    )
    .map_err(|e| Failure::failed(format!("cannot write {out}: {e}")))?;
    Ok(Output {
        stdout: format!("{}\n", public_key_b64(&seed)),
        stderr: format!(
            "Wrote the private key to {out}. Keep it offline; store its content as the secret CODEHOP_UPDATE_SIGNING_KEY.\n\
             Public key for TRUSTED_KEYS in rust/crates/codehop-core/src/update.rs:\n    {},\n",
            public_key_rust(&seed)
        ),
    })
}

/// Creates the file (never overwrites one), readable by the owner only on Unix.
fn write_new_private(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

/// A manifest entry for a file on disk: its file name, size and SHA-256.
pub fn file_entry(path: &Path, version_code: Option<u64>) -> Result<FileEntry, Failure> {
    let bytes = fs::read(path)
        .map_err(|e| Failure::failed(format!("cannot read {}: {e}", path.display())))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Failure::failed(format!("{} has no file name", path.display())))?
        .to_string();
    Ok(FileEntry {
        name,
        size: bytes.len() as u64,
        sha256: update::sha256_hex(&bytes),
        version_code,
    })
}

/// `update.json` as `manifest` prints it: the manifest's fields in their declared order, files sorted by key,
/// two-space indentation and a final newline.
pub fn manifest_json(manifest: &Manifest) -> String {
    let mut json = serde_json::to_string_pretty(manifest).expect("a manifest always serializes");
    json.push('\n');
    json
}

fn manifest(args: &[String]) -> Result<Output, Failure> {
    let a = parse_args(
        args,
        &[
            "--version",
            "--released",
            "--companion",
            "--apk",
            "--version-code",
        ],
        &[],
    )?;
    if !a.positional.is_empty() {
        return Err(Failure::usage("manifest takes no positional arguments"));
    }
    let get = |name: &str| a.options.get(name).map(String::as_str);
    let (Some(version), Some(released)) = (get("--version"), get("--released")) else {
        return Err(Failure::usage("manifest needs --version and --released"));
    };
    let version_code = match (get("--apk"), get("--version-code")) {
        (Some(_), Some(code)) => Some(
            code.parse::<u64>()
                .map_err(|_| Failure::usage(format!("--version-code {code:?} is not a number")))?,
        ),
        (Some(_), None) => return Err(Failure::usage("--apk needs --version-code")),
        (None, Some(_)) => return Err(Failure::usage("--version-code needs --apk")),
        (None, None) => None,
    };
    let mut files = BTreeMap::new();
    if let Some(exe) = get("--companion") {
        files.insert(
            update::COMPANION_WINDOWS_X64.to_string(),
            file_entry(Path::new(exe), None)?,
        );
    }
    if let Some(apk) = get("--apk") {
        files.insert(
            update::ANDROID.to_string(),
            file_entry(Path::new(apk), version_code)?,
        );
    }
    if files.is_empty() {
        return Err(Failure::usage("manifest needs --companion, --apk or both"));
    }
    let m = Manifest {
        schema: update::SCHEMA,
        version: version.to_string(),
        released: released.to_string(),
        files,
    };
    m.validate()
        .map_err(|e| Failure::failed(format!("not a valid manifest: {e}")))?;
    Ok(Output {
        stdout: manifest_json(&m),
        stderr: String::new(),
    })
}

/// The standard Base64 signature of `bytes` with the key of `seed`.
pub fn sign_bytes(seed: &[u8; 32], bytes: &[u8]) -> String {
    STANDARD.encode(SigningKey::from_bytes(seed).sign(bytes).to_bytes())
}

fn sign(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Result<Output, Failure> {
    let a = parse_args(args, &["--key-env"], &[])?;
    let (Some(var), [file]) = (a.options.get("--key-env"), a.positional.as_slice()) else {
        return Err(Failure::usage("sign needs --key-env VAR and one file"));
    };
    let value = env(var)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| Failure::failed(format!("environment variable {var} is not set")))?;
    // The message never contains the value
    let seed = decode_32(&value, &format!("environment variable {var}"))?;
    let bytes = fs::read(file).map_err(|e| Failure::failed(format!("cannot read {file}: {e}")))?;
    let sig = sign_bytes(&seed, &bytes);
    // Only a valid manifest is signed, and the signature must verify with the key's own public key
    let public = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    update::verify_manifest_with(&bytes, &sig, &[public])
        .map_err(|e| Failure::failed(format!("{file}: {e}")))?;
    Ok(Output {
        stdout: format!("{sig}\n"),
        stderr: String::new(),
    })
}

fn verify(args: &[String]) -> Result<Output, Failure> {
    let a = parse_args(args, &["--pubkey"], &["--trusted"])?;
    let [file, sig_file] = a.positional.as_slice() else {
        return Err(Failure::usage("verify needs <file> <sigfile>"));
    };
    let keys: Vec<[u8; 32]> = match (a.options.get("--pubkey"), a.flags.is_empty()) {
        (Some(key), true) => vec![decode_32(key, "--pubkey")?],
        (None, false) => update::TRUSTED_KEYS.to_vec(),
        _ => {
            return Err(Failure::usage(
                "verify needs exactly one of --pubkey B64 and --trusted",
            ));
        }
    };
    let bytes = fs::read(file).map_err(|e| Failure::failed(format!("cannot read {file}: {e}")))?;
    let sig = fs::read_to_string(sig_file)
        .map_err(|e| Failure::failed(format!("cannot read {sig_file}: {e}")))?;
    let m = update::verify_manifest_with(&bytes, &sig, &keys)
        .map_err(|e| Failure::failed(format!("{file}: {e}")))?;
    let mut stdout = format!(
        "ok: {file} is signed, version {}, released {}\n",
        m.version, m.released
    );
    for (key, entry) in &m.files {
        stdout.push_str(&format!(
            "  {key}: {} ({} bytes, sha256 {})\n",
            entry.name, entry.size, entry.sha256
        ));
    }
    Ok(Output {
        stdout,
        stderr: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn usage_errors() {
        for cmd in [
            &[][..],
            &["frobnicate"],
            &["keygen"],
            &["manifest", "--version", "2.0.1"],
            &[
                "manifest",
                "--version",
                "2.0.1",
                "--released",
                "2026-12-04T12:00:00Z",
            ],
            &[
                "manifest",
                "--version",
                "2.0.1",
                "--released",
                "x",
                "--apk",
                "a.apk",
            ],
            &["sign", "file"],
            &["verify", "a", "b"],
            &["verify", "--trusted", "--pubkey", "AAAA", "a", "b"],
        ] {
            assert_eq!(run(&args(cmd), &no_env).unwrap_err().code, 2, "{cmd:?}");
        }
    }

    #[test]
    fn sign_needs_the_variable() {
        let err = run(
            &args(&["sign", "--key-env", "NOPE", "update.json"]),
            &no_env,
        )
        .unwrap_err();
        assert_eq!(err.code, 1);
        let bad = |_: &str| Some("c2VjcmV0".to_string());
        let err = run(&args(&["sign", "--key-env", "KEY", "update.json"]), &bad).unwrap_err();
        assert!(!err.message.contains("c2VjcmV0"), "{}", err.message);
    }

    #[test]
    fn rust_form_of_the_public_key() {
        let seed = [1u8; 32];
        let rust = public_key_rust(&seed);
        let b64 = STANDARD.decode(public_key_b64(&seed)).unwrap();
        assert!(rust.starts_with(&format!("[0x{:02x}, ", b64[0])));
        assert_eq!(rust.matches("0x").count(), 32);
    }
}
