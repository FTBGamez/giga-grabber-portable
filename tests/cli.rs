//! Runs the built program the way a script would.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn giga_grabber(arguments: &[&str]) -> Output {
    giga_grabber_with_input(arguments, "")
}

fn giga_grabber_with_input(arguments: &[&str], input: &str) -> Output {
    let launch_folder = tempfile::tempdir().expect("working directory");
    let home = tempfile::tempdir().expect("home folder");
    run_in(launch_folder.path(), home.path(), arguments, input)
}

/// Runs the executable in a private launch folder with an isolated home where supported.
fn run_in(launch_folder: &Path, home: &Path, arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_giga_grabber"))
        .args(arguments)
        .current_dir(launch_folder)
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run giga_grabber");
    // The program only reads its input when asked to, so a closed pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().expect("giga_grabber finishes")
}

#[test]
fn an_invalid_link_explains_itself_and_fails() {
    for (link, reason) in [
        ("https://mega.nz/file/QaUz1JqS", "missing #key in MEGA URL"),
        ("https://example.com/file/a#b", "unsupported MEGA URL"),
    ] {
        let output = giga_grabber(&[link]);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.contains(reason), "{stderr}");
    }
}

#[test]
fn conflicting_proxy_options_fail_before_any_download() {
    let output = giga_grabber(&[
        "--proxy-mode",
        "none",
        "--proxies",
        "http://127.0.0.1:9",
        "https://mega.nz/file/QaUz1JqS#key",
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("--proxy-mode none"), "{stderr}");
}

#[test]
fn every_bad_link_from_standard_input_is_reported_by_line() {
    let links = "# albums\nhttps://example.com/a\n\nhttps://mega.nz/file/QaUz1JqS\n";
    let output = giga_grabber_with_input(&["--input-file", "-"], links);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("standard input line 2: unsupported MEGA URL"),
        "{stderr}"
    );
    assert!(
        stderr.contains("standard input line 4: missing #key"),
        "{stderr}"
    );
}

#[test]
fn a_missing_or_empty_input_file_is_an_error() {
    let missing = giga_grabber(&["-i", "missing.txt"]);
    let empty = giga_grabber_with_input(&["-i", "-"], "# nothing\n");

    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Failed to read missing.txt"));
    assert_eq!(empty.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&empty.stderr).contains("No links found in standard input"));
}

#[test]
fn the_output_folder_is_not_created_when_nothing_can_be_downloaded() {
    let folder = tempfile::tempdir().expect("output parent");
    let output_folder = folder.path().join("music");

    let output = giga_grabber(&["-o", output_folder.to_str().unwrap(), "not a link"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(!output_folder.exists());
}

#[test]
fn logs_are_isolated_in_each_launch_folder() {
    let first = tempfile::tempdir().expect("first working directory");
    let second = tempfile::tempdir().expect("second working directory");
    let home = tempfile::tempdir().expect("home folder");

    for folder in [&first, &second] {
        let output = run_in(folder.path(), home.path(), &["not a link"], "");

        assert_eq!(output.status.code(), Some(1));
        assert!(folder.path().join("giga-grabber.log").is_file());
        assert!(!folder.path().join("downloads").exists());
        assert!(!folder.path().join("config.json").exists());
    }

    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn the_program_runs_when_its_log_cannot_be_written() {
    let launch_folder = tempfile::tempdir().expect("working directory");
    let home = tempfile::tempdir().expect("home folder");
    std::fs::create_dir(launch_folder.path().join("giga-grabber.log")).unwrap();

    let output = run_in(
        launch_folder.path(),
        home.path(),
        &["https://example.com/a"],
        "",
    );
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("cannot write a log"), "{stderr}");
    assert!(stderr.contains("unsupported MEGA URL"), "{stderr}");
}
