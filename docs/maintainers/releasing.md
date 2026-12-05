# Releasing Codehop

This guide is for maintainers. It covers one release of all three components:
the Android app, the Chrome extension and the companion. They always share one
version number.

A release is built by [`.github/workflows/release.yml`](https://github.com/Henner4746/code-autofill/blob/main/.github/workflows/release.yml)
when a tag `v*` is pushed. The workflow never publishes anything by itself: it
saves a **draft** release, and a maintainer publishes it after review.

## What the workflow produces

| File | Contents |
|---|---|
| `codehop-<version>.apk` | Android release build, signed with the release key. Only when all four signing secrets are set. |
| `codehop-<version>-unsigned.apk` | Android release build without a signature. Instead of the signed APK when no signing secret is set. |
| `codehop-chrome-extension-<version>.zip` | The `extension/` folder (including the committed WebAssembly module in `wasm/`) without `test/`, `scripts/` and `.gitattributes`, with `manifest.json` at the root of the ZIP. |
| `codehop-companion.exe` | The companion, built from `rust/crates/codehop-companion` for `x86_64-pc-windows-msvc` with Rust 1.95.0 and the workspace's release profile. The file name carries no version, so the scheduled task of `codehop-companion autostart install` keeps working when a new release replaces the file. |
| `update.json` | The update manifest: version, release time (the tagged commit's time) and the name, size and SHA-256 of the companion and, when it is signed with the release key, the APK. Only when the secret `CODEHOP_UPDATE_SIGNING_KEY` is set. |
| `update.json.sig` | Base64 of the Ed25519 signature over `update.json`. The companion and the Android app install an update only if this signature is made by a key in `TRUSTED_KEYS` (`rust/crates/codehop-core/src/update.rs`) and the downloaded file has the listed size and SHA-256. |
| `SHA256SUMS.txt` | SHA-256 checksums of the files above. |

Each of these files also gets a signed
[build provenance attestation](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds),
stored in the repository's attestations. The extension ZIP is built from
tracked files only, with sorted entries and the commit time as file time, so
the same commit always gives the same ZIP bytes. All three files are built
with the same Rust version, 1.95.0.

The jobs, in order:

1. **verify** checks that the tag has the form `vMAJOR.MINOR.PATCH` (optionally
   with a `-PRERELEASE` suffix), runs `node scripts/check-versions.js --expect <tag>`
   and `node extension/scripts/sync-shared.js --check` (the committed
   WebAssembly module was built from the current sources). Any mismatch stops
   the release here.
2. **android** installs Rust 1.95.0 with the three Android targets, cargo-ndk
   4.1.2 and the NDK that `android/app/build.gradle.kts` pins, builds
   `testDebugUnitTest assembleRelease` with JDK 21 and no Gradle cache, signs
   the APK if the secrets are set, and checks that the signing certificate is
   the one pinned in
   [`store/fdroid/click.henrik.codeautofill.yml`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/click.henrik.codeautofill.yml)
   (`AllowedAPKSigningKeys`).
3. **wasm** (Windows) rebuilds the extension's WebAssembly module with
   `node extension/scripts/build-wasm.js --check` and fails if the committed
   `extension/wasm/` differs. The committed module is built on
   `x86_64-pc-windows-msvc`, and only a build on the same host gives the same
   bytes.
4. **extension** builds and checks the extension ZIP, after **wasm** has passed.
5. **companion** (Windows) builds `codehop-companion.exe` with
   `cargo build --release --locked -p codehop-companion --target x86_64-pc-windows-msvc`
   and checks that `codehop-companion.exe --version` reports the tagged version.
6. **update** builds `codehop-release`, writes `update.json` from the
   companion executable and the APK (the APK only when it is signed with the
   release key), signs it with `CODEHOP_UPDATE_SIGNING_KEY` and checks the
   signature against the keys built into the release (`--trusted`). Without
   the secret it warns and the release has no `update.json`; a signature that
   the built-in keys do not accept fails the run.
7. **attest** writes `SHA256SUMS.txt` for the APK, the extension ZIP, the
   companion executable and, if present, `update.json` and `update.json.sig`,
   and creates the provenance attestations.
8. **release** checks every file against `SHA256SUMS.txt` and creates the draft
   release with generated notes. A version with a `-` suffix is marked as a
   pre-release.

Permissions are granted per job: every job reads the repository; only
**attest** may request an OIDC token and write attestations, and only
**release** may write releases. The update signing key reaches only the
signing step of **update**, through that step's environment. All actions are
pinned to full commit SHAs.

## 1. Bump the version

Pick the new version (Semantic Versioning) and the next Android `versionCode`
(the previous one plus one). Then update, in one pull request:

| File | Field |
|---|---|
| `android/app/build.gradle.kts` | `versionName` and `versionCode` |
| `extension/manifest.json` | `version` |
| `rust/Cargo.toml` | `version` under `[workspace.package]`; every crate inherits it (`version.workspace = true`) |
| `rust/Cargo.lock` | The versions of the five workspace crates. Run `cargo update --workspace` (or any `cargo build`) in `rust/` after the change above. |
| `extension/wasm/` | Rebuild with `node extension/scripts/build-wasm.js` on 64-bit Windows (Rust 1.95.0, `wasm32-unknown-unknown`, wasm-bindgen-cli 0.2.130). The new crate versions in `Cargo.lock` change the inputs recorded in `BUILD.json`, so `sync-shared.js --check` fails until the module is rebuilt. |
| `store/fdroid/click.henrik.codeautofill.yml` | `CurrentVersion`, `CurrentVersionCode`, and a new entry under `Builds` |
| `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt` and the same file under `de-DE/` | New file, at most 500 characters |
| `CHANGELOG.md` | Rename *Unreleased* to `[<version>] - <YYYY-MM-DD>` and add a new empty *Unreleased* section |

Check the result:

```sh
node scripts/check-versions.js --expect v<version>
node extension/scripts/sync-shared.js --check
```

Both must pass. CI runs the same script without `--expect` on every
pull request. Merge the pull request once CI is green.

## 2. Signing secrets

The Android release key is the identity of the app. Every installed copy
accepts updates only if they are signed with the same key, and F-Droid pins it
(`AllowedAPKSigningKeys`). Keep an offline backup of the keystore and its
passwords.

The workflow signs the APK when these four secrets exist:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_B64` | The keystore file (`.jks`), Base64-encoded on one line |
| `ANDROID_KEYSTORE_PASSWORD` | Password of the keystore |
| `ANDROID_KEY_ALIAS` | Alias of the release key in the keystore |
| `ANDROID_KEY_PASSWORD` | Password of the release key |

If none of them is set, the release contains `codehop-<version>-unsigned.apk`
and the run shows a warning. If only some of them are set, the run fails, so
that a typo cannot silently produce an unsigned release.

The workflow writes the secrets to a temporary `keystore.properties` and passes
it to Gradle with `-PsigningProps=<path>`; `android/app/build.gradle.kts`
signs the release build only when that file exists. The file and the decoded
keystore are deleted at the end of the job.

**Recommended setup: an environment.** The Android job runs in the environment
`release`. Store the secrets there rather than as repository secrets, so no
other workflow can read them:

1. *Settings > Environments > New environment*, name it `release`.
2. Under *Deployment branches and tags*, choose *Selected branches and tags*
   and add the tag rule `v*`.
3. Optionally add yourself under *Required reviewers*. Each release then waits
   for your approval before the key is used.
4. Add the four secrets to this environment. With the GitHub CLI:

   ```powershell
   # PowerShell: encode the keystore without line breaks
   [Convert]::ToBase64String([IO.File]::ReadAllBytes("$HOME\.code-autofill\signing\release.jks")) |
     gh secret set ANDROID_KEYSTORE_B64 --env release
   gh secret set ANDROID_KEYSTORE_PASSWORD --env release
   gh secret set ANDROID_KEY_ALIAS --env release
   gh secret set ANDROID_KEY_PASSWORD --env release
   ```

   ```sh
   # Linux or macOS
   base64 -w0 release.jks | gh secret set ANDROID_KEYSTORE_B64 --env release   # macOS: base64 -i release.jks
   ```

   `gh secret set` without `--body` asks for the value, so passwords do not
   end up in the shell history.

**Alternative: keep the key off GitHub.** Leave the secrets unset. The draft
then contains the unsigned APK. Build and sign the APK locally from a clean
checkout of the tag as described in
[`store/fdroid/SUBMIT.md`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/SUBMIT.md), upload it to the draft
as `codehop-<version>.apk`, delete the unsigned APK and replace its line in
`SHA256SUMS.txt`. A locally built APK has no provenance attestation; say so in
the release notes.

### Update signing key

The companion and the Android app (the APK from GitHub) update themselves from
GitHub releases. They trust a release only if its `update.json` is signed with
an Ed25519 key whose public key is built into them
(`TRUSTED_KEYS` in `rust/crates/codehop-core/src/update.rs`). Make the key once,
on a trusted computer, from a checkout of the repository:

```sh
cd rust
cargo run --locked -p codehop-release -- keygen --out <path outside the repository>/codehop-update-signing-key.txt
```

`keygen` refuses to overwrite an existing file. It writes the private key (the
32-byte seed, Base64) to the file only and prints only the public key (Base64)
on stdout; stderr shows the same public key as a Rust array. Then:

1. Store the file's content as the secret `CODEHOP_UPDATE_SIGNING_KEY` in the
   environment `release` (or as a repository secret):

   ```powershell
   Get-Content <path>\codehop-update-signing-key.txt | gh secret set CODEHOP_UPDATE_SIGNING_KEY --env release
   ```

   ```sh
   gh secret set CODEHOP_UPDATE_SIGNING_KEY --env release < <path>/codehop-update-signing-key.txt
   ```
2. Add the printed array to `TRUSTED_KEYS`, commit it and release that commit.
   A release whose signature the built-in keys do not accept fails in the
   **update** job, so set the secret and the key together.
3. Keep an offline backup of the file and delete other copies. Whoever has it
   can push updates to every install.

**Rotating the key**: make a new key, add its public key to `TRUSTED_KEYS`
next to the old one and release with the old key. Once most installs run that
release, switch the secret to the new key; remove the old public key in a later
release.

To check a release by hand:
`cargo run --locked -p codehop-release -- verify --trusted update.json update.json.sig`
(or `--pubkey <Base64>` instead of `--trusted`).

## 3. Tag the release

Tag the merge commit on `main`, after CI has passed on it:

```sh
git switch main
git pull --ff-only
node scripts/check-versions.js --expect v<version>
git tag -s v<version> -m "Codehop <version>"   # -a instead of -s without a signing key
git push origin v<version>
```

The push starts the release workflow (*Actions > Release*). Consider a tag
ruleset (*Settings > Rules > Rulesets*, target `v*`) that allows only
maintainers to create, move or delete release tags.

**If the run fails,** fix the cause on `main`, then move the tag:

```sh
git push --delete origin v<version>
git tag -d v<version>
# delete the draft release too, if the run got that far:
gh release delete v<version> --yes
```

and tag again. Never move a tag after its release has been published.

## 4. Review and publish the draft

Open the draft under *Releases*:

- The files are the APK, the extension ZIP, `codehop-companion.exe` and
  `SHA256SUMS.txt`.
- The APK is `codehop-<version>.apk`, not `-unsigned`, unless you chose to sign
  locally.
- The generated notes are sorted by the labels in
  [`.github/release.yml`](https://github.com/Henner4746/code-autofill/blob/main/.github/release.yml). Add the highlights from
  `CHANGELOG.md` at the top.

Then verify the files as a user would (next section) and select *Publish
release*.

## 5. Verify checksums and attestations

Download the files of the release into one folder.

**Checksums**

```sh
sha256sum --check --ignore-missing SHA256SUMS.txt          # Linux
shasum -a 256 --check --ignore-missing SHA256SUMS.txt      # macOS
```

```powershell
# Windows PowerShell: compare one file with its line in SHA256SUMS.txt
(Get-FileHash .\codehop-<version>.apk -Algorithm SHA256).Hash.ToLower()
Select-String 'codehop-<version>.apk' .\SHA256SUMS.txt
```

**Build provenance** (GitHub CLI 2.49 or newer):

```sh
gh attestation verify codehop-<version>.apk \
  --repo Henner4746/code-autofill \
  --signer-workflow Henner4746/code-autofill/.github/workflows/release.yml
```

A successful check confirms that the file was built by this repository's
release workflow from the tagged commit. Repeat it for the extension ZIP and
for `codehop-companion.exe`:

```sh
gh attestation verify codehop-companion.exe   --repo Henner4746/code-autofill   --signer-workflow Henner4746/code-autofill/.github/workflows/release.yml
```

The executable reports its version with `codehop-companion.exe --version`. It
is not Authenticode-signed, so Windows SmartScreen may warn on the first
start of a downloaded copy.

**APK signature**

```sh
apksigner verify --print-certs codehop-<version>.apk
```

`Signer #1 certificate SHA-256 digest` must equal `AllowedAPKSigningKeys` in
the F-Droid metadata. The workflow already enforces this; checking the
published file confirms that nothing was replaced afterwards.

## 6. After publishing

- **Obtainium** users get the update from the GitHub release automatically.
- **Companions** (2.0.0 and later, with `autoUpdate` on) find the release
  within about a day and install it once no code is waiting, provided the
  release carries `update.json` and `update.json.sig`. A release without them
  (the signing secret was missing) is not installed by any companion; the
  companion's `doctor` then shows "the release has no update.json".
- **F-Droid:** follow [`store/fdroid/SUBMIT.md`](https://github.com/Henner4746/code-autofill/blob/main/store/fdroid/SUBMIT.md).
  `Binaries:` expects `codehop-%v.apk` in the release `v%v`, so the asset name
  must not change. F-Droid rebuilds the APK and publishes it only if its build
  matches the signed APK byte for byte.
- **Chrome Web Store** (if used): upload `codehop-chrome-extension-<version>.zip`
  by hand. The store assigns its own extension ID and does not accept a manifest
  with a `key` field, so a store item needs its own copy without `key` and its
  own OAuth redirect registration; see
  [Use your own OAuth client IDs](../own-oauth-client.md).
- Announce the release in Discussions if it changes behaviour users notice.

Store channels and their requirements are compared in
[distribution.md](distribution.md).

## What can only be checked on a real tag

The workflow was validated with actionlint and by running its shell steps
locally, but some parts run only on GitHub:

- the OIDC token and the attestation upload (`attest`);
- `gh release create --draft --verify-tag --generate-notes` (`release`);
- signing with the real keystore and the pinned-key check (`android`);
- the `release` environment and its protection rules.

The first real run is therefore worth watching. To rehearse without touching
this repository's releases, push the same tag to a fork: the fork builds its
own draft release (unsigned, because a fork has no access to these secrets),
and deleting the fork's draft and tag afterwards leaves no trace here.

Pre-release tags such as `v1.3.0-rc.1` are accepted by the workflow, but in
practice they fail the version check: Chrome requires `extension/manifest.json`
to carry a plain dotted number, so the source can never say `1.3.0-rc.1`.
