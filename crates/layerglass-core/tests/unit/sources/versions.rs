use super::*;

#[test]
fn only_versions_that_are_not_newer_count_as_verified() {
    for (version, verified) in [
        ("0.180.0", true),
        ("v0.179.12", true),
        ("0.180.0-alpha.1", true),
        ("0.180.1", false),
        ("1.0.0", false),
        ("0.180", false),
        ("latest", false),
        ("", false),
    ] {
        assert_eq!(up_to(version, [0, 180, 0]), verified, "{version}");
    }
}
