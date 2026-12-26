mod types;
pub use types::*;

/// Server and bridge both run from the checkout root. Only the inbox needs
/// to be writable by a Codex session scoped to the practice directory.
#[cfg(not(target_arch = "wasm32"))]
pub fn bridge_inbox() -> std::io::Result<&'static std::path::Path> {
    use std::path::Path;

    let practice = Path::new("practice");
    if practice.is_symlink() {
        return Err(std::io::Error::other(
            "refusing symlinked practice directory",
        ));
    }
    Ok(if practice.is_dir() {
        Path::new("practice/.codr-inbox")
    } else {
        // Standalone runs outside a checkout keep the original layout.
        Path::new(".codr/inbox")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_language_recovers_as_plain_text() {
        let json = r#"{"language":"go","code":"package main\n","scene":{}}"#;
        let work: Work = serde_json::from_str(json).unwrap();
        assert_eq!(work.language, Language::Text);
        assert_eq!(work.code, "package main\n");
        assert_eq!(serde_json::to_value(work).unwrap()["language"], "text");
    }

    #[test]
    fn exact_boundary_and_restart() {
        // Sessions saved before pause support have no pause metadata.
        let session: Session = serde_json::from_value(serde_json::json!({
            "id": Id::nil(),
            "started_utc_ms": 1000,
            "deadline_utc_ms": 2000,
            "closed": false,
        }))
        .unwrap();
        let clock = |now| Clock::at(Some(&session), now);
        assert_eq!(clock(999).elapsed_ms, 0);
        assert_eq!(clock(1999).remaining_ms, 1);
        assert_eq!(clock(2000).state, Phase::Expired);
        assert_eq!(clock(3000).remaining_ms, 0);
        assert_eq!(clock(3000).elapsed_ms, 2000);
        assert_eq!(
            Clock::at(
                Some(&Session {
                    closed: true,
                    ..session
                }),
                3000
            )
            .state,
            Phase::Closed
        );
        assert_eq!(Clock::at(None, 3000).state, Phase::Idle);
    }

    #[test]
    fn revisions_cannot_go_back_or_mask_changes() {
        let before = Document::default();
        let mut edited = before.clone();
        edited.work.code = "α\n\n".into();
        assert!(!edited.follows(&before));
        edited.rev.code = 1;
        assert!(edited.follows(&before));
        assert!(!before.follows(&edited));
        edited.work.scene["elements"] = serde_json::json!([{"id":"one"}]);
        assert!(!edited.follows(&before));
        edited.rev.board = 1;
        assert!(edited.follows(&before));
    }
}
