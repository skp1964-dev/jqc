//! End-to-end tests for the `install-editor` / `uninstall-editor` /
//! `editor-status` subcommands (see `src/editor.rs`).
//!
//! These run the compiled `jqc` binary against temporary config directories
//! (`--config-dir`, `--extensions-dir`) and verify that:
//!   - Helix (`languages.toml`), Zed (`settings.json`) and VS Code (extension
//!     directory) integrations are installed and cleanly removed;
//!   - existing user content is preserved (comments, other keys, other LSPs);
//!   - install/uninstall are idempotent, dry-run writes nothing, and invalid
//!     input is rejected without modifying files;
//!   - the subcommands work from every personality (`jqc`, `jqc-fmt`,
//!     `jqc-lsp` via argv[0]);
//!   - the resulting Helix config is accepted by `hx --health` when `hx` is
//!     installed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string()))
                .join("target/debug/jqc")
        })
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = env::temp_dir().join(format!(
        "jqc-editor-cli-{}-{}-{}",
        std::process::id(),
        name,
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> (String, String, i32) {
    let out = Command::new(jqc_bin())
        .args(args)
        .output()
        .expect("run jqc");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// Run the jqc binary under a different personality name (argv[0]).
#[cfg(unix)]
fn run_as(personality: &str, args: &[&str]) -> (String, String, i32) {
    use std::os::unix::process::CommandExt;
    let out = Command::new(jqc_bin())
        .arg0(personality)
        .args(args)
        .output()
        .expect("run jqc");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

struct Session {
    dir: PathBuf,
    config: String,
    extensions: String,
}

impl Session {
    fn new(name: &str) -> Self {
        let dir = temp_dir(name);
        let config = dir.join("config");
        let extensions = dir.join("extensions");
        Session {
            dir,
            config: config.to_string_lossy().to_string(),
            extensions: extensions.to_string_lossy().to_string(),
        }
    }

    fn run(&self, sub: &str, args: &[&str]) -> (String, String, i32) {
        let mut all: Vec<&str> = vec![sub];
        all.extend_from_slice(args);
        all.push("--config-dir");
        all.push(&self.config);
        all.push("--extensions-dir");
        all.push(&self.extensions);
        run(&all)
    }

    fn helix_path(&self) -> PathBuf {
        Path::new(&self.config).join("helix").join("languages.toml")
    }

    fn zed_path(&self) -> PathBuf {
        Path::new(&self.config).join("zed").join("settings.json")
    }

    fn vscode_path(&self) -> PathBuf {
        Path::new(&self.extensions)
            .join(format!("jqc.jqc-vscode-{}", env!("CARGO_PKG_VERSION")))
    }

    fn cleanup(self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn help_output() {
    for sub in ["install-editor", "uninstall-editor", "editor-status"] {
        let (out, _err, code) = run(&[sub, "--help"]);
        assert_eq!(code, 0, "{sub} --help should exit 0");
        assert!(out.contains("Usage: jqc "), "{sub} help missing usage: {out}");
        assert!(out.contains("vscode"), "{sub} help should list vscode");
        assert!(out.contains("zed"), "{sub} help should list zed");
        assert!(out.contains("helix"), "{sub} help should list helix");
    }
}

#[test]
fn install_all_then_status_then_uninstall_all() {
    let s = Session::new("all");
    fs::create_dir_all(s.helix_path().parent().unwrap()).unwrap();
    fs::create_dir_all(s.zed_path().parent().unwrap()).unwrap();
    let helix_original = "[editor]\nline-number = \"relative\"\n";
    let zed_original = "{\n  // keep this comment\n  \"theme\": \"One Dark\",\n  \"a\": 1\n}\n";
    fs::write(s.helix_path(), helix_original).unwrap();
    fs::write(s.zed_path(), zed_original).unwrap();

    // Initially nothing is installed.
    let (out, _, code) = s.run("editor-status", &["all"]);
    assert_eq!(code, 0);
    assert!(out.contains("vscode: not installed"), "{out}");
    assert!(out.contains("zed: not installed"), "{out}");
    assert!(out.contains("helix: not installed"), "{out}");

    // Install all.
    let (out, err, code) = s.run("install-editor", &["all"]);
    assert_eq!(code, 0, "install failed: {err}");
    assert!(out.contains("vscode: installed"), "{out}");
    assert!(out.contains("zed: installed"), "{out}");
    assert!(out.contains("helix: installed"), "{out}");

    // Files exist and contain the expected configuration.
    let helix = fs::read_to_string(s.helix_path()).unwrap();
    assert!(helix.contains("# >>> jqc: editor integration >>>"), "{helix}");
    assert!(helix.contains("[language-server.jqc-lsp]"), "{helix}");
    assert!(helix.contains("command = \"jqc-lsp\""), "{helix}");
    assert!(helix.contains("formatter = { command = \"jqc-fmt\" }"), "{helix}");
    assert!(helix.starts_with(helix_original));

    let zed = fs::read_to_string(s.zed_path()).unwrap();
    assert!(zed.contains("// keep this comment"), "{zed}");
    assert!(zed.contains("\"jqc-lsp\""), "{zed}");
    assert!(zed.contains("\"jqc-fmt\""), "{zed}");
    assert!(zed.contains("\"One Dark\""), "{zed}");

    assert!(s.vscode_path().join("package.json").is_file());
    assert!(s.vscode_path().join("extension.js").is_file());

    // Status reports installed.
    let (out, _, code) = s.run("editor-status", &["all"]);
    assert_eq!(code, 0);
    assert!(out.contains("vscode: installed"), "{out}");
    assert!(out.contains("zed: installed"), "{out}");
    assert!(out.contains("helix: installed"), "{out}");

    // Installing again is idempotent.
    let helix_after_first = fs::read_to_string(s.helix_path()).unwrap();
    let zed_after_first = fs::read_to_string(s.zed_path()).unwrap();
    let (_, err, code) = s.run("install-editor", &["all"]);
    assert_eq!(code, 0, "second install failed: {err}");
    assert_eq!(fs::read_to_string(s.helix_path()).unwrap(), helix_after_first);
    assert_eq!(fs::read_to_string(s.zed_path()).unwrap(), zed_after_first);

    // Uninstall all.
    let (out, err, code) = s.run("uninstall-editor", &["all"]);
    assert_eq!(code, 0, "uninstall failed: {err}");
    assert!(out.contains("vscode: removed"), "{out}");
    assert!(out.contains("zed: removed"), "{out}");
    assert!(out.contains("helix: removed"), "{out}");

    // Original content restored exactly.
    assert_eq!(fs::read_to_string(s.helix_path()).unwrap(), helix_original);
    assert_eq!(fs::read_to_string(s.zed_path()).unwrap(), zed_original);
    assert!(!s.vscode_path().exists());

    // Status reports not installed again.
    let (out, _, _) = s.run("editor-status", &["all"]);
    assert!(out.contains("vscode: not installed"), "{out}");
    assert!(out.contains("zed: not installed"), "{out}");
    assert!(out.contains("helix: not installed"), "{out}");

    // Uninstalling again is a harmless no-op.
    let (_, _, code) = s.run("uninstall-editor", &["all"]);
    assert_eq!(code, 0);

    s.cleanup();
}

#[test]
fn per_editor_install_and_uninstall() {
    let s = Session::new("per-editor");

    // Install only helix.
    let (_, err, code) = s.run("install-editor", &["helix"]);
    assert_eq!(code, 0, "{err}");
    assert!(s.helix_path().is_file());
    assert!(!s.zed_path().exists());
    assert!(!s.vscode_path().exists());

    // Install only zed.
    let (_, err, code) = s.run("install-editor", &["zed"]);
    assert_eq!(code, 0, "{err}");
    assert!(s.zed_path().is_file());

    // Install only vscode.
    let (_, err, code) = s.run("install-editor", &["vscode"]);
    assert_eq!(code, 0, "{err}");
    assert!(s.vscode_path().is_dir());

    // Uninstall only zed leaves the others.
    let (_, _, code) = s.run("uninstall-editor", &["zed"]);
    assert_eq!(code, 0);
    assert!(s.helix_path().is_file());
    assert!(s.vscode_path().is_dir());
    let zed = fs::read_to_string(s.zed_path()).unwrap();
    assert!(!zed.contains("jqc-lsp"), "zed should be cleaned: {zed}");

    // Cleanup remaining.
    let (_, _, code) = s.run("uninstall-editor", &["helix", "vscode"]);
    assert_eq!(code, 0);
    let helix = fs::read_to_string(s.helix_path()).unwrap();
    assert!(!helix.contains("jqc-lsp"), "helix should be cleaned: {helix}");
    assert!(!s.vscode_path().exists());

    s.cleanup();
}

#[test]
fn install_creates_missing_config_dirs() {
    let s = Session::new("fresh");
    // Neither config nor extensions dir exist yet.
    let (_, err, code) = s.run("install-editor", &["all"]);
    assert_eq!(code, 0, "install into fresh dirs failed: {err}");
    assert!(s.helix_path().is_file());
    assert!(s.zed_path().is_file());
    assert!(s.vscode_path().is_dir());

    let (_, _, code) = s.run("uninstall-editor", &["all"]);
    assert_eq!(code, 0);
    s.cleanup();
}

#[test]
fn dry_run_makes_no_changes() {
    let s = Session::new("dry-run");
    let (out, _, code) = s.run("install-editor", &["all", "--dry-run"]);
    assert_eq!(code, 0);
    assert!(out.contains("would"), "dry-run should explain: {out}");
    assert!(!s.helix_path().exists());
    assert!(!s.zed_path().exists());
    assert!(!s.vscode_path().exists());

    // Install for real, then dry-run uninstall leaves files intact.
    let (_, _, code) = s.run("install-editor", &["all"]);
    assert_eq!(code, 0);
    let helix = fs::read_to_string(s.helix_path()).unwrap();
    let (out, _, code) = s.run("uninstall-editor", &["all", "--dry-run"]);
    assert_eq!(code, 0);
    assert!(out.contains("would"), "{out}");
    assert_eq!(fs::read_to_string(s.helix_path()).unwrap(), helix);
    assert!(s.vscode_path().exists());

    s.cleanup();
}

#[test]
fn invalid_config_is_rejected_without_modifying_files() {
    let s = Session::new("invalid");
    fs::create_dir_all(s.zed_path().parent().unwrap()).unwrap();
    let broken = "{ \"a\": ";
    fs::write(s.zed_path(), broken).unwrap();

    let (_, err, code) = s.run("install-editor", &["zed"]);
    assert_ne!(code, 0, "install should fail on invalid JSON");
    assert!(err.contains("invalid settings.json"), "stderr: {err}");
    // File must be untouched.
    assert_eq!(fs::read_to_string(s.zed_path()).unwrap(), broken);

    s.cleanup();
}

#[test]
fn invalid_helix_toml_base_is_rejected_without_modifying_files() {
    let s = Session::new("invalid-toml");
    fs::create_dir_all(s.helix_path().parent().unwrap()).unwrap();
    let broken = "[language-server\ncommand = ";
    fs::write(s.helix_path(), broken).unwrap();

    let (_, err, code) = s.run("install-editor", &["helix"]);
    assert_ne!(code, 0, "install should fail on invalid TOML");
    assert!(err.contains("invalid TOML"), "stderr: {err}");
    assert_eq!(fs::read_to_string(s.helix_path()).unwrap(), broken);

    s.cleanup();
}

#[test]
fn unknown_editor_or_option_is_a_usage_error() {
    let s = Session::new("bad-args");
    let (_, err, code) = s.run("install-editor", &["firefox"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown editor `firefox`"), "{err}");

    let (_, err, code) = s.run("install-editor", &["--bogus"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown option `--bogus`"), "{err}");

    let (_, err, code) = run(&["install-editor", "--config-dir"]);
    assert_eq!(code, 2);
    assert!(err.contains("--config-dir requires a directory argument"), "{err}");

    let (_, err, code) = run(&["uninstall-editor", "--extensions-dir"]);
    assert_eq!(code, 2);
    assert!(err.contains("--extensions-dir requires a directory argument"), "{err}");

    s.cleanup();
}

#[cfg(unix)]
#[test]
fn subcommands_work_from_every_personality() {
    for personality in ["jqc", "jqc-fmt", "jqc-lsp"] {
        let s = Session::new(&format!("persona-{personality}"));
        let (_, err, code) = run_as(
            personality,
            &[
                "install-editor",
                "helix",
                "--config-dir",
                &s.config,
                "--extensions-dir",
                &s.extensions,
            ],
        );
        assert_eq!(code, 0, "{personality} install-editor failed: {err}");
        assert!(s.helix_path().is_file(), "{personality}: helix config not created");

        let (out, _, code) = run_as(
            personality,
            &[
                "editor-status",
                "helix",
                "--config-dir",
                &s.config,
                "--extensions-dir",
                &s.extensions,
            ],
        );
        assert_eq!(code, 0);
        assert!(out.contains("helix: installed"), "{personality}: {out}");

        let (_, err, code) = run_as(
            personality,
            &[
                "uninstall-editor",
                "helix",
                "--config-dir",
                &s.config,
                "--extensions-dir",
                &s.extensions,
            ],
        );
        assert_eq!(code, 0, "{personality} uninstall-editor failed: {err}");

        s.cleanup();
    }
}

#[test]
fn vscode_extension_manifest_and_entrypoint() {
    let s = Session::new("vscode");
    let (_, err, code) = s.run("install-editor", &["vscode"]);
    assert_eq!(code, 0, "{err}");
    let dir = s.vscode_path();
    let manifest = fs::read_to_string(dir.join("package.json")).unwrap();
    assert!(manifest.contains("\"name\": \"jqc-vscode\""), "{manifest}");
    assert!(manifest.contains("\"main\": \"./extension.js\""), "{manifest}");
    let js = fs::read_to_string(dir.join("extension.js")).unwrap();
    assert!(js.contains("jqc-lsp"), "extension must spawn jqc-lsp");
    assert!(js.contains("jqc-fmt"), "extension must invoke jqc-fmt");
    assert!(js.contains("registerDocumentFormattingEditProvider"), "{js}");
    s.cleanup();
}

/// Real-editor check: install into a temp config dir and verify `hx --health`
/// detects `jqc-lsp` and `jqc-fmt` for both `json` and `jsonc`.
#[test]
fn helix_config_is_detected_by_hx() {
    if Command::new("hx").arg("--version").output().is_err() {
        eprintln!("skip helix_config_is_detected_by_hx: hx not installed");
        return;
    }
    let s = Session::new("hx-health");
    let (_, err, code) = s.run("install-editor", &["helix"]);
    assert_eq!(code, 0, "{err}");

    for lang in ["json", "jsonc"] {
        let out = Command::new("hx")
            .args(["--health", lang])
            .env("XDG_CONFIG_HOME", &s.config)
            .output()
            .expect("run hx --health");
        let health = String::from_utf8_lossy(&out.stdout);
        assert!(
            health.contains("jqc-lsp"),
            "hx --health {lang} did not detect jqc-lsp:\n{health}"
        );
        assert!(
            health.contains("jqc-fmt"),
            "hx --health {lang} did not detect jqc-fmt:\n{health}"
        );
    }

    let (_, _, code) = s.run("uninstall-editor", &["helix"]);
    assert_eq!(code, 0);
    s.cleanup();
}
