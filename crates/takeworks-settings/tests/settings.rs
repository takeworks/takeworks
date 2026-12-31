//! Reads and writes a real settings file.

use std::fs;

use takeworks_settings::{AgentId, Effort, Error, Language, ModelChoice, Settings, SettingsFile};

#[test]
fn changes_keep_everything_else() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("new folder/settings.json");
    let file = SettingsFile::new(&path);
    assert_eq!(file.read().unwrap(), Settings::default());

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, r#"{"agent": "agy", "english_voice": "v", "models": {"claude": {"model": "opus", "effort": ""}}, "later": [1]}"#).unwrap();
    let saved = file
        .update(|s| {
            s.language = Language::Vietnamese;
            s.choose_model(AgentId::Codex, "gpt-6.3-astra", Some(Effort::ExtraHigh))
        })
        .unwrap();
    assert_eq!((saved.agent, saved.english_voice.as_str(), saved.welcomed), (Some(AgentId::Agy), "v", false));
    assert_eq!(saved.models[&AgentId::Claude], ModelChoice { model: "opus".into(), effort: None });
    assert_eq!(file.read().unwrap(), saved);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(r#""later""#) && text.contains(r#""xhigh""#) && text.contains(r#""lang": "vi""#));
}

#[test]
fn refused_changes_are_not_saved() {
    let home = tempfile::tempdir().unwrap();
    let file = SettingsFile::new(home.path().join("settings.json"));
    for name in ["-model", "a", "bad name", "x;rm", &"a".repeat(81)] {
        assert!(
            matches!(file.update(|s| s.choose_model(AgentId::Api, name, None)), Err(Error::BadModelName)),
            "{name}"
        );
    }
    for cap in [0.0, 100.01, f64::NAN, f64::INFINITY] {
        assert!(matches!(file.update(|s| s.set_spending_cap(cap)), Err(Error::BadSpendingCap)), "{cap}");
    }
    assert!(!home.path().join("settings.json").exists());
    let saved =
        file.update(|s| s.choose_model(AgentId::Api, "", None).and_then(|()| s.set_spending_cap(2.499))).unwrap();
    assert_eq!(saved.spending_cap, Some(2.5));
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("settings.json");
    fs::write(&path, "{}").unwrap();
    SettingsFile::new(&path)
        .update(|s| {
            s.welcomed = true;
            Ok(())
        })
        .unwrap();
    assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
}
