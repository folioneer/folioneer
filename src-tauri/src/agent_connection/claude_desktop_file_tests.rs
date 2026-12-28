use super::*;

const FILE: &str =
    "https://github.com/folioneer/folioneer/releases/download/v1.2.3/Folioneer-1.2.3.mcpb";

fn address_for(program: &str, home: &str) -> Option<String> {
    address(program, Some(Path::new(home)), "Folioneer", "1.2.3")
}

// #1555 — the `.deb` and the Windows installer have the file of their own version.
#[test]
fn an_installed_program_has_the_file_of_its_version() {
    assert_eq!(
        address_for("/usr/bin/folioneer", "/home/lea").as_deref(),
        Some(FILE)
    );
    assert_eq!(
        address_for(
            r"C:\Users\Lea\AppData\Local\Folioneer\Folioneer.exe",
            r"C:\Users\lea"
        )
        .as_deref(),
        Some(FILE)
    );
}

// The AppImage is where its owner saved it, and the Windows installer lets another folder be
// chosen: the file would start nothing there.
#[test]
fn a_program_the_file_does_not_name_has_none() {
    for program in [
        "/home/lea/Applications/Folioneer.AppImage",
        r"D:\Programs\Folioneer\folioneer.exe",
    ] {
        assert_eq!(address_for(program, "/home/lea"), None, "{program}");
    }
}

/// The manifest of the file as the release builds it.
#[cfg(unix)]
fn released_manifest() -> serde_json::Value {
    let folder = tempfile::tempdir().expect("tempdir");
    let python = |arguments: &[&std::ffi::OsStr]| {
        let run = std::process::Command::new("python3")
            .args(arguments)
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
            .output()
            .expect("python3 runs");
        assert!(run.status.success(), "{run:?}");
        String::from_utf8(run.stdout).expect("text")
    };
    let built = python(&["scripts/mcpb-bundle.py".as_ref(), folder.path().as_os_str()]);
    let read =
        "import sys, zipfile; print(zipfile.ZipFile(sys.argv[1]).read('manifest.json').decode())";
    let manifest = python(&["-c".as_ref(), read.as_ref(), built.trim().as_ref()]);
    serde_json::from_str(&manifest).expect("the manifest is JSON")
}

// What the settings say of an installation is what the file does: both name the same programs.
#[cfg(unix)]
#[test]
fn the_released_file_names_the_programs_it_is_offered_for() {
    let manifest = released_manifest();
    let config = &manifest["server"]["mcp_config"];
    let named = [
        &config["command"],
        &config["platform_overrides"]["win32"]["command"],
    ]
    .map(|command| command.as_str().expect("a command").to_string());

    assert_eq!(named, installed_programs("Folioneer", "${HOME}"));
}
