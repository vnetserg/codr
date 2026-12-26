use super::*;
#[test]
fn arms_only_an_explicit_opening_line() {
    for p in [
        "Start mock interview\n# Notes",
        "$mock-interview Start mock interview",
        "[$mock-interview](/repo with spaces/.agents/skills/mock-interview/SKILL.md)\nStart mock interview\nDuration 60s",
    ] {
        assert!(opening(p));
    }
    for p in [
        "Please build Start mock interview",
        "> Start mock interview",
        "Start mock interviewing",
        "Start mock interview is an example",
        "# Build a local interview workspace\nStart mock interview",
        "`Start mock interview`",
    ] {
        assert!(!opening(p));
    }
}
