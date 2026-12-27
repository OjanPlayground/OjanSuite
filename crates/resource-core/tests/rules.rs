use resource_core::{configure, status};
use std::{fs, process};

// This integration test runs in a dedicated process with a disposable home.
#[test]
fn toggles_are_reversible_and_never_change_colima_during_restart() {
    let home = std::env::temp_dir().join(format!("ojan-rules-{}", process::id()));
    fs::create_dir(&home).unwrap();
    std::env::set_var("HOME", &home);
    let scaler = home.join("Library/Application Support/ColimaScaler");
    fs::create_dir_all(&scaler).unwrap();
    fs::write(scaler.join("scaler.py"), "").unwrap();
    fs::create_dir(home.join(".gradle")).unwrap();
    let gradle = home.join(".gradle/gradle.properties");
    fs::write(&gradle, "org.gradle.parallel=true\n").unwrap();
    assert_eq!(status()["rules"]["colima"], true);
    configure("colima", false).unwrap();
    assert!(scaler.join("monitor-only").exists());
    configure("colima", true).unwrap();
    assert!(!scaler.join("monitor-only").exists());
    fs::write(scaler.join("pending.json"), "{}").unwrap();
    assert!(configure("colima", false).is_err());
    for rule in ["gradle", "simulator"] {
        assert_eq!(configure(rule, true).unwrap()["rules"][rule], true);
        assert_eq!(configure(rule, false).unwrap()["rules"][rule], false);
    }
    assert_eq!(
        fs::read_to_string(gradle).unwrap(),
        "org.gradle.parallel=true\n"
    );
    assert!(configure("unsupported", true).is_err());
    fs::remove_dir_all(home).unwrap();
}
