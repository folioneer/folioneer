use super::*;

// SPF-017 — run as an AppImage, the file to start is the AppImage itself: the
// executable inside its temporary mount is gone once the application exits.
#[test]
fn spf_017_an_appimage_is_started_by_its_own_file_not_its_mount() {
    let started = starting_file(
        Some(OsString::from("/home/lea/Applications/Folioneer.AppImage")),
        Some(OsString::from("/tmp/.mount_FolionAbc123")),
        PathBuf::from("/tmp/.mount_FolionAbc123/usr/bin/folioneer"),
    );

    assert_eq!(
        started,
        PathBuf::from("/home/lea/Applications/Folioneer.AppImage")
    );
}

// SPF-017 — any other installation is started by the running executable.
#[test]
fn spf_017_an_installed_program_is_started_by_its_executable() {
    let started = starting_file(None, None, PathBuf::from("/usr/bin/folioneer"));

    assert_eq!(started, PathBuf::from("/usr/bin/folioneer"));
}

// SPF-017 — an `APPIMAGE` the running executable does not come from is ignored:
// the variable alone cannot choose what is started.
#[test]
fn spf_017_an_appimage_variable_the_executable_does_not_come_from_is_ignored() {
    for appdir in [None, Some(OsString::from("/tmp/.mount_Other999"))] {
        let started = starting_file(
            Some(OsString::from("/home/lea/.cache/not-folioneer")),
            appdir,
            PathBuf::from("/usr/bin/folioneer"),
        );

        assert_eq!(started, PathBuf::from("/usr/bin/folioneer"));
    }
}
