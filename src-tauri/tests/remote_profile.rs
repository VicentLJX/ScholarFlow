#![cfg(feature = "remote-sync")]

use scholarflow::remote_profile::{
    forget, load_profile, remember, saved_secret, MemoryStore, RemoteProfile, SecretStore,
};
use std::fs;
use tempfile::tempdir;

#[test]
fn remembers_settings_in_the_library_and_the_secret_in_the_store() {
    let library = tempdir().unwrap();
    let store = MemoryStore::default();
    assert_eq!(load_profile(library.path()).unwrap(), None);
    let profile = RemoteProfile::S3 {
        endpoint: "https://s3.example.test".into(),
        bucket: "papers".into(),
        region: "us-east-1".into(),
        access_id: "fixture-id".into(),
    };
    remember(
        library.path(),
        &store,
        "lib-uuid",
        &profile,
        "fixture-secret",
    )
    .unwrap();
    assert_eq!(load_profile(library.path()).unwrap(), Some(profile.clone()));
    assert_eq!(
        saved_secret(library.path(), &store, "lib-uuid", &profile)
            .unwrap()
            .as_deref(),
        Some("fixture-secret")
    );
    let saved = fs::read_to_string(library.path().join("remote-profile.json")).unwrap();
    assert!(!saved.contains("fixture-secret"));

    forget(library.path(), &store, "lib-uuid").unwrap();
    assert_eq!(load_profile(library.path()).unwrap(), None);
    assert_eq!(store.get("lib-uuid").unwrap(), None);
    forget(library.path(), &store, "lib-uuid").unwrap();
}

#[test]
fn saved_credentials_are_bound_to_the_replica_and_exact_remote_profile() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let store = MemoryStore::default();
    let profile = RemoteProfile::WebDav {
        endpoint: "https://dav.example.test/source/".into(),
        username: "reader-a".into(),
    };
    let changed = RemoteProfile::WebDav {
        endpoint: "https://dav.example.test/different/".into(),
        username: "reader-a".into(),
    };
    remember(a.path(), &store, "replica-a", &profile, "only-a").unwrap();
    remember(b.path(), &store, "replica-b", &profile, "only-b").unwrap();
    assert_eq!(
        saved_secret(a.path(), &store, "replica-a", &changed).unwrap(),
        None
    );
    assert_eq!(
        saved_secret(b.path(), &store, "replica-b", &profile)
            .unwrap()
            .as_deref(),
        Some("only-b")
    );

    // Changing the local preferences alone cannot retarget a Keychain credential.
    fs::write(
        a.path().join("remote-profile.json"),
        serde_json::to_vec(&changed).unwrap(),
    )
    .unwrap();
    assert_eq!(
        saved_secret(a.path(), &store, "replica-a", &changed).unwrap(),
        None
    );
    forget(a.path(), &store, "replica-a").unwrap();
    assert_eq!(
        saved_secret(b.path(), &store, "replica-b", &profile)
            .unwrap()
            .as_deref(),
        Some("only-b")
    );
}

#[test]
fn legacy_profile_keeps_its_settings_without_reusing_a_shared_secret() {
    let library = tempdir().unwrap();
    let store = MemoryStore::default();
    let profile = RemoteProfile::WebDav {
        endpoint: "https://dav.example.test/source/".into(),
        username: "legacy".into(),
    };
    store.set("legacy-library-id", "shared-secret").unwrap();
    fs::write(
        library.path().join("remote-profile.json"),
        serde_json::to_vec(&profile).unwrap(),
    )
    .unwrap();
    assert_eq!(load_profile(library.path()).unwrap(), Some(profile.clone()));
    assert_eq!(
        saved_secret(library.path(), &store, "legacy-library-id", &profile).unwrap(),
        None
    );
    assert_eq!(
        store.get("legacy-library-id").unwrap().as_deref(),
        Some("shared-secret")
    );
}

#[test]
fn rejects_a_damaged_profile_file() {
    let library = tempdir().unwrap();
    fs::write(
        library.path().join("remote-profile.json"),
        r#"{"provider":"webDav","endpoint":"https://dav.example.test","password":"x"}"#,
    )
    .unwrap();
    assert!(load_profile(library.path()).is_err());
}
