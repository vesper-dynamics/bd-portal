use bd_portal::choice::{self, Dict, Mode, Selection, Spec};
use std::{
    fs,
    os::unix::{ffi::OsStringExt, fs::symlink},
    path::PathBuf,
};
use zbus::zvariant::{OwnedValue, Value};

fn request(mode: Mode, options: &Dict) -> Spec {
    Spec::parse(
        "org.example.Fixture",
        "Choose synthetic fixture",
        mode,
        options,
    )
    .unwrap()
}

#[test]
fn percent_encoding_and_stale_review() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp
        .path()
        .canonicalize()
        .unwrap()
        .join("with space # % é.txt");
    fs::write(&path, "fixture").unwrap();
    let spec = request(Mode::OpenFile, &Dict::new());
    let review = Selection::prepare(&spec, vec![path.clone()], None, false).unwrap();
    let uri = choice::verify(&spec, &review).unwrap().remove(0);
    assert!(uri.ends_with("with%20space%20%23%20%25%20%C3%A9.txt"));
    let invalid = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/a\xff".to_vec()));
    assert_eq!(choice::file_uri(&invalid), "file:///tmp/a%FF");
    fs::write(&path, "changed").unwrap();
    assert!(choice::verify(&spec, &review).is_err());
}
#[test]
fn selection_does_not_write_or_follow_links() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let target = root.join("photo.png");
    let spec = request(Mode::SaveFile, &Dict::new());
    let review = Selection::prepare(&spec, vec![target.clone()], None, false).unwrap();
    assert!(!target.exists());
    assert_eq!(choice::verify(&spec, &review).unwrap().len(), 1);
    fs::write(&target, b"existing").unwrap();
    assert!(choice::verify(&spec, &review).is_err());
    let reviewed = Selection::prepare(&spec, vec![target.clone()], None, true).unwrap();
    assert!(choice::verify(&spec, &reviewed).is_ok());
    assert_eq!(fs::read(&target).unwrap(), b"existing");
    let link = root.join("linked.png");
    symlink(&target, &link).unwrap();
    assert!(
        Selection::prepare(
            &request(Mode::OpenFile, &Dict::new()),
            vec![link.clone()],
            None,
            false
        )
        .is_err()
    );
    assert!(Selection::prepare(&spec, vec![link], None, true).is_err());
    let folder = Spec::parse(
        "org.example",
        "Directory",
        Mode::OpenFile,
        &Dict::from([("directory".into(), OwnedValue::from(true))]),
    )
    .unwrap();
    let selection = Selection::prepare(&folder, vec![root.clone()], None, false).unwrap();
    assert!(choice::verify(&folder, &selection).is_ok());
}
#[test]
fn multiple_filters_and_savefiles() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let one = root.join("one.txt");
    let two = root.join("two.txt");
    let wrong = root.join("wrong.jpg");
    for p in [&one, &two, &wrong] {
        fs::write(p, b"fixture").unwrap();
    }
    let filter = ("Text".to_owned(), vec![(0u32, "*.txt".to_owned())]);
    let options = Dict::from([
        ("multiple".into(), OwnedValue::from(true)),
        (
            "filters".into(),
            OwnedValue::try_from(Value::from(vec![filter.clone()])).unwrap(),
        ),
        (
            "current_filter".into(),
            OwnedValue::try_from(Value::from(filter)).unwrap(),
        ),
    ]);
    let spec = request(Mode::OpenFile, &options);
    let reviewed = Selection::prepare(&spec, vec![one, two], Some(0), false).unwrap();
    assert_eq!(choice::verify(&spec, &reviewed).unwrap().len(), 2);
    assert!(Selection::prepare(&spec, vec![wrong], Some(0), false).is_err());
    let names = vec![b"alpha\0".to_vec(), b"beta\0".to_vec()];
    let spec = request(
        Mode::SaveFiles,
        &Dict::from([(
            "files".into(),
            OwnedValue::try_from(Value::from(names)).unwrap(),
        )]),
    );
    let names = vec![root.join("alpha"), root.join("beta")];
    let reviewed = Selection::prepare(&spec, names.clone(), None, false).unwrap();
    assert!(choice::verify(&spec, &reviewed).is_ok());
    assert!(names.iter().all(|p| !p.exists()));
    let bad = Dict::from([(
        "files".into(),
        OwnedValue::try_from(Value::from(vec![b"../unsafe\0".to_vec()])).unwrap(),
    )]);
    assert!(Spec::parse("org.example", "Bad", Mode::SaveFiles, &bad).is_err());
}
#[test]
fn bounded_listing_skips_hidden_and_links() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::create_dir(root.join("visible")).unwrap();
    fs::write(root.join(".hidden"), "hidden").unwrap();
    fs::write(root.join("data"), "data").unwrap();
    symlink(root.join("data"), root.join("alias")).unwrap();
    let (_, entries, capped) = choice::list(&root).unwrap();
    assert!(!capped);
    assert_eq!(entries.len(), 2);
    assert!(entries[0].directory);
    assert!(entries.iter().all(|e| !e.path.ends_with("alias")));
}
