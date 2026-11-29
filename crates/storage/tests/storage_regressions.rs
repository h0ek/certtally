use certtally_core::templates::TemplatePack;
use certtally_storage::{
    legacy, templates::TemplateCatalog, ActivityRecord, Workspace, SCHEMA_VERSION,
};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
};

#[test]
fn incomplete_profile_is_visible_beside_the_existing_healthy_profiles() {
    let directory = tempfile::tempdir().unwrap();
    let personal = Workspace::open_default(directory.path()).unwrap();
    personal.create_category("Retained").unwrap();
    let healthy = Workspace::create(directory.path(), "Healthy secondary").unwrap();
    assert_eq!(Workspace::list(directory.path()).unwrap().len(), 2);

    let workspaces = directory.path().join("workspaces");
    let incomplete = workspaces.join("14329739-7cb2-48e3-921c-a65418c3c3ff");
    fs::create_dir(&incomplete).unwrap();
    let profiles = Workspace::profiles(directory.path()).unwrap();
    assert_eq!(profiles.iter().filter(|p| p.error.is_some()).count(), 1);
    assert_eq!(Workspace::list(directory.path()).unwrap().len(), 2);
    assert_eq!(
        Workspace::open_default(directory.path())
            .unwrap()
            .categories()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        Workspace::open_existing(directory.path(), &healthy.id)
            .unwrap()
            .name()
            .unwrap(),
        "Healthy secondary"
    );
}

#[test]
fn both_backup_formats_restore_all_evidence_across_the_legacy_entry_limit() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open_default(root.path()).unwrap();
    let activity = workspace
        .create_activity_checked(ActivityRecord {
            title: "Evidence fixture".into(),
            kind: "course".into(),
            status: "unknown".into(),
            ..ActivityRecord::default()
        })
        .unwrap();
    let source = root.path().join("evidence.txt");
    fs::write(&source, b"Synthetic audit evidence.\n").unwrap();
    for _ in 0..1998 {
        workspace
            .attach_evidence("activity", &activity.id, &source)
            .unwrap();
    }
    let backup = root.path().join("valid-backup.zip");
    workspace.create_backup(&backup).unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(&backup).unwrap()).unwrap();
    assert_eq!(archive.len(), 2000);
    let mut entry = archive.by_index(2).unwrap();
    let mut actual = Vec::new();
    entry.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, fs::read(&source).unwrap());
    drop(entry);
    let mut manifest = String::new();
    archive
        .by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let mut db = Vec::new();
    archive
        .by_name("database.db")
        .unwrap()
        .read_to_end(&mut db)
        .unwrap();
    let db_path = root.path().join("independent-check.db");
    fs::write(&db_path, db).unwrap();
    let hash = hex::encode(Sha256::digest(fs::read(&db_path).unwrap()));
    assert_eq!(Some(hash.as_str()), manifest["database_sha256"].as_str());
    let archive_db = Connection::open(&db_path).unwrap();
    let archive_rows: i64 = archive_db
        .query_row("SELECT count(*) FROM evidence_files", [], |row| row.get(0))
        .unwrap();
    assert_eq!(archive_rows, 1998);
    let new = Workspace::restore_backup(root.path(), &backup).unwrap();
    let restored = Workspace::open_existing(root.path(), &new.id).unwrap();
    assert_eq!(
        restored
            .evidence_list("activity", &activity.id)
            .unwrap()
            .len(),
        1998
    );
    let copied = workspace.duplicate(root.path()).unwrap();
    assert_ne!(copied.id, new.id);

    workspace
        .attach_evidence("activity", &activity.id, &source)
        .unwrap();
    assert_eq!(
        workspace
            .evidence_list("activity", &activity.id)
            .unwrap()
            .len(),
        1999
    );
    let large = root.path().join("packed.zip");
    workspace.create_backup(&large).unwrap();
    let copy = Workspace::restore_backup(root.path(), &large).unwrap();
    let duplicate = workspace.duplicate(root.path()).unwrap();
    for id in [&copy.id, &duplicate.id] {
        let w = Workspace::open_existing(root.path(), id).unwrap();
        let evidence = w.evidence_list("activity", &activity.id).unwrap();
        assert_eq!(evidence.len(), 1999);
        assert!(evidence
            .iter()
            .all(|e| w.verified_evidence(&e.id).unwrap().2 == b"Synthetic audit evidence.\n"));
    }
}

#[test]
fn legacy_import_reports_duplicates_and_sees_committed_wal_changes() {
    let root = tempfile::tempdir().unwrap();
    let original = root.path().join("legacy.db");
    let database = Connection::open(&original).unwrap();
    database.execute_batch("
      CREATE TABLE categories(id INTEGER PRIMARY KEY,name TEXT);
      CREATE TABLE renewal_programs(id INTEGER PRIMARY KEY,name TEXT,provider TEXT,cycle_months INTEGER,annual_minimum_cpe REAL,cycle_minimum_cpe REAL,fee_amount REAL,fee_currency TEXT,fee_cadence TEXT,notes TEXT,source_url TEXT);
      CREATE TABLE credentials(id INTEGER PRIMARY KEY,title TEXT,provider TEXT,kind TEXT,personal_category TEXT,issue_date TEXT,start_date TEXT,end_date TEXT,expiration_date TEXT,credential_id TEXT,certificate_number TEXT,instructor TEXT,delivery_mode TEXT,location TEXT,duration_hours REAL,official_cpe REAL,claimed_cpe REAL,url TEXT,notes TEXT,does_not_expire INTEGER NOT NULL DEFAULT 0,renewable INTEGER NOT NULL DEFAULT 0,evidence_required INTEGER DEFAULT 1,archived INTEGER NOT NULL DEFAULT 0,renewal_program_id INTEGER,related_credential_id INTEGER);
      CREATE TABLE payments(id INTEGER PRIMARY KEY,credential_id INTEGER,due_date TEXT,paid_date TEXT,amount_due REAL,amount_paid REAL,currency TEXT,reference TEXT,notes TEXT);
      CREATE TABLE cpe_allocations(id INTEGER PRIMARY KEY);
      CREATE TABLE evidence_attachments(id INTEGER PRIMARY KEY);
      INSERT INTO credentials(id,title,kind,does_not_expire) VALUES(1,'Imported fixture','non_expiring_certificate',1);
    ").unwrap();
    drop(database);
    let before = fs::read(&original).unwrap();
    let first = legacy::migration::import_with_evidence(root.path(), &original, None)
        .unwrap()
        .records;
    let second = legacy::migration::import_with_evidence(root.path(), &original, None).unwrap_err();
    assert!(second.contains("already imported"));
    let preview = legacy::migration::inspect(root.path(), &original).unwrap();
    assert_eq!(preview.previous_profiles, vec![first.name]);
    assert_eq!((preview.certifications, preview.activities), (1, 0));
    assert_eq!(fs::read(&original).unwrap(), before);
    let writer = Connection::open(&original).unwrap();
    writer.pragma_update(None, "journal_mode", "WAL").unwrap();
    writer
        .execute(
            "UPDATE credentials SET title='Second revision' WHERE id=1",
            [],
        )
        .unwrap();
    assert!(legacy::migration::inspect(root.path(), &original)
        .unwrap()
        .previous_profiles
        .is_empty());
    let changed = legacy::migration::import_with_evidence(root.path(), &original, None).unwrap();
    assert_ne!(first.id, changed.records.id);
}

#[test]
fn migrations_preserve_workspace_identity_and_categories_v1_through_v11() {
    let schemas = [
        include_str!("../src/schema_v1.sql"),
        include_str!("../src/schema_v2.sql"),
        include_str!("../src/schema_v3.sql"),
        include_str!("../src/schema_v4.sql"),
        include_str!("../src/schema_v5.sql"),
        include_str!("../src/schema_v6.sql"),
        include_str!("../src/schema_v7.sql"),
        include_str!("../src/schema_v8.sql"),
        include_str!("../src/schema_v9.sql"),
        include_str!("../src/schema_v10.sql"),
        include_str!("../src/schema_v11.sql"),
    ];
    let id = "525423b6-ab42-4218-a291-a40b6201b9ed";
    for from in 1..=schemas.len() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("workspaces").join(id);
        fs::create_dir_all(directory.join("evidence")).unwrap();
        let path = directory.join("certtally.db");
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        for schema in schemas.iter().take(from) {
            db.execute_batch(schema).unwrap();
        }
        db.pragma_update(None, "application_id", 0x4354_544c)
            .unwrap();
        db.pragma_update(None, "user_version", i64::try_from(from).unwrap())
            .unwrap();
        db.execute(
            "INSERT INTO workspace_metadata(id,workspace_id,display_name) VALUES(1,?1,?2)",
            params![id, "Synthetic migration"],
        )
        .unwrap();
        db.execute("INSERT INTO categories(name) VALUES(?1)", ["Retained"])
            .unwrap();
        drop(db);
        let workspace = Workspace::open_existing(root.path(), id).unwrap();
        assert_eq!(workspace.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(workspace.name().unwrap(), "Synthetic migration");
        assert_eq!(workspace.categories().unwrap()[0].name, "Retained");
        let inspect = Connection::open(&path).unwrap();
        let integrity: String = inspect
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        assert!(!inspect
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
    }
}

#[test]
fn draft_attachments_commit_with_the_new_record_and_roll_back_on_failure() {
    let root = tempfile::tempdir().unwrap();
    let w = Workspace::open_default(root.path()).unwrap();
    let path = root.path().join("course.txt");
    fs::write(&path, b"Original").unwrap();
    let draft =
        certtally_storage::evidence::DraftEvidence::select(std::slice::from_ref(&path)).unwrap();
    fs::write(&path, b"Changed after selection").unwrap();
    let record = ActivityRecord {
        title: "Draft".into(),
        kind: "course".into(),
        status: "unknown".into(),
        ..Default::default()
    };
    let missing = root.path().join("missing.txt");
    assert!(w
        .create_activity_with_files(record.clone(), &[draft.paths()[0].clone(), missing])
        .is_err());
    assert!(w.activities().unwrap().is_empty());
    let activity = w.create_activity_with_files(record, draft.paths()).unwrap();
    let evidence = w.evidence_list("activity", &activity.id).unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(w.verified_evidence(&evidence[0].id).unwrap().2, b"Original");
}

#[test]
fn combined_backup_restores_the_profile_and_catalogue_independently() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open_default(root.path()).unwrap();
    workspace
        .create_category("Retained in the profile")
        .unwrap();
    let mut catalogue = TemplateCatalog::open(root.path()).unwrap();
    let fixture = include_bytes!("../../../templates/examples/example-pack.json");
    let pack = TemplatePack::from_json(fixture).unwrap();
    assert_eq!(catalogue.import_json(fixture).unwrap().added, 2);
    let mut second = pack.clone();
    second.templates.truncate(1);
    second.templates[0].revision = 2;
    second.templates[0].title = "Second revision in the bundle".into();
    assert_eq!(
        catalogue
            .import_json(&second.to_json().unwrap())
            .unwrap()
            .added,
        1
    );

    let zip = root.path().join("combined.zip");
    workspace
        .backup_with_catalogue(&zip, Some(&catalogue))
        .unwrap();
    let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
    assert_eq!(archive.len(), 4);
    let manifest: serde_json::Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["format_version"], 3);
    let catalogue_hash = stream_sha256(archive.by_name("catalogue.json").unwrap());
    assert_eq!(manifest["catalogue_sha256"], catalogue_hash);
    drop(archive);

    let fresh = tempfile::tempdir().unwrap();
    let restored = Workspace::restore_backup(fresh.path(), &zip).unwrap();
    let restored_workspace = Workspace::open_existing(fresh.path(), &restored.id).unwrap();
    assert_eq!(
        restored_workspace.categories().unwrap()[0].name,
        "Retained in the profile"
    );
    let mut target = TemplateCatalog::open(fresh.path()).unwrap();
    assert!(target.list_latest().unwrap().is_empty());
    let first = target.restore_catalogue(&zip).unwrap();
    assert_eq!((first.added, first.unchanged), (3, 0));
    let repeat = target.restore_catalogue(&zip).unwrap();
    assert_eq!((repeat.added, repeat.unchanged), (0, 3));
    for expected in pack.templates.iter().chain(&second.templates) {
        assert_eq!(
            target.get(&expected.id, expected.revision).unwrap(),
            *expected
        );
    }

    let conflict_root = tempfile::tempdir().unwrap();
    let mut conflict_target = TemplateCatalog::open(conflict_root.path()).unwrap();
    let mut conflict = pack.clone();
    conflict.templates.remove(0);
    let conflicting = &mut conflict.templates[0];
    conflicting.title = "Existing local revision".into();
    conflict_target
        .import_json(&conflict.to_json().unwrap())
        .unwrap();
    let conflicting = &conflict.templates[0];
    let error = conflict_target.restore_catalogue(&zip).unwrap_err();
    assert!(error.contains(&conflicting.id));
    assert_eq!(
        conflict_target.list_latest().unwrap(),
        vec![(conflicting.id.clone(), conflicting.revision)]
    );
    assert_eq!(
        conflict_target
            .get(&conflicting.id, conflicting.revision)
            .unwrap(),
        *conflicting
    );
    assert!(conflict_target
        .list_revisions(&pack.templates[0].id)
        .unwrap()
        .is_empty());
}

fn stream_sha256(mut input: impl Read) -> String {
    let mut hasher = Sha256::new();
    io::copy(&mut input, &mut hasher).unwrap();
    hex::encode(hasher.finalize())
}

#[test]
#[ignore = "large archive round trip uses several GiB of temporary disk space"]
fn packed_backup_restores_a_profile_over_one_gib_with_a_database_over_256_mib() {
    const MIB: u64 = 1024 * 1024;
    const ROWS: i64 = 7500;
    const NOTE_CHARS: usize = 19_000;
    const FILES: u8 = 14;
    const FILE_BYTES: u64 = 56 * MIB;
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open_default(root.path()).unwrap();
    let activity = workspace
        .create_activity_checked(ActivityRecord {
            title: "Large backup evidence owner".into(),
            kind: "course".into(),
            status: "unknown".into(),
            ..ActivityRecord::default()
        })
        .unwrap();

    let db_path = workspace.database_path();
    let writer = Connection::open(&db_path).unwrap();
    writer
        .execute(
            "WITH RECURSIVE sequence(n) AS (
                SELECT 1 UNION ALL SELECT n + 1 FROM sequence WHERE n < ?1
            )
            INSERT INTO activities(id, title, kind, notes)
            SELECT printf('00000001-0000-4000-8000-%012d', n), printf('Activity %d', n), 'course', ?2
            FROM sequence",
            params![ROWS, "ą".repeat(NOTE_CHARS)],
        )
        .unwrap();
    writer
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    drop(writer);
    assert!(fs::metadata(&db_path).unwrap().len() > 256 * MIB);

    let source = root.path().join("large-evidence.bin");
    let mut expected = Vec::new();
    for marker in 1..=FILES {
        let mut file = File::create(&source).unwrap();
        assert_eq!(
            io::copy(&mut io::repeat(marker).take(FILE_BYTES), &mut file).unwrap(),
            FILE_BYTES
        );
        drop(file);
        let hash = stream_sha256(File::open(&source).unwrap());
        let evidence = workspace
            .attach_evidence("activity", &activity.id, &source)
            .unwrap();
        assert_eq!(evidence.size_bytes, FILE_BYTES);
        assert_eq!(evidence.sha256, hash);
        expected.push((evidence.id, evidence.extension, hash));
    }
    expected.sort_unstable();

    let zip = root.path().join("large.zip");
    workspace.create_backup(&zip).unwrap();
    let archive_size = fs::metadata(&zip).unwrap().len();
    assert!(archive_size > 1024 * MIB);
    let mut archive = zip::ZipArchive::new(File::open(&zip).unwrap()).unwrap();
    assert_eq!(archive.len(), 3);
    let manifest: serde_json::Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["format_version"], 2);
    let archived_database = archive.by_name("database.db").unwrap();
    let db_size = archived_database.size();
    assert!(db_size > 256 * MIB);
    assert_eq!(
        manifest["database_sha256"],
        stream_sha256(archived_database)
    );
    let mut payload = archive.by_name("evidence.bin").unwrap();
    assert_eq!(payload.size(), u64::from(FILES) * FILE_BYTES);
    for (_, _, hash) in &expected {
        assert_eq!(stream_sha256((&mut payload).take(FILE_BYTES)), *hash);
    }
    assert_eq!(payload.read(&mut [0]).unwrap(), 0);
    drop(payload);
    drop(archive);

    let fresh = tempfile::tempdir().unwrap();
    let restored = Workspace::restore_backup(fresh.path(), &zip).unwrap();
    let target = Workspace::open_existing(fresh.path(), &restored.id).unwrap();
    let restored_db = target.database_path();
    assert!(fs::metadata(&restored_db).unwrap().len() > 256 * MIB);
    let inspect = Connection::open(&restored_db).unwrap();
    let records: (i64, i64) = inspect
        .query_row(
            "SELECT count(*),sum(length(notes)) FROM activities",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        records,
        (ROWS + 1, ROWS * i64::try_from(NOTE_CHARS).unwrap())
    );
    let evidence: (i64, i64) = inspect
        .query_row(
            "SELECT count(*),sum(size_bytes) FROM evidence_files WHERE activity_id=?1",
            [&activity.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        evidence,
        (
            i64::from(FILES),
            i64::try_from(u64::from(FILES) * FILE_BYTES).unwrap()
        )
    );
    let integrity: String = inspect
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    assert!(!inspect
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());

    let evidence_dir = restored_db.parent().unwrap().join("evidence");
    assert_eq!(
        fs::read_dir(&evidence_dir).unwrap().count(),
        usize::from(FILES)
    );
    for (id, extension, hash) in expected {
        let file = File::open(evidence_dir.join(format!("{id}.{extension}"))).unwrap();
        assert_eq!(file.metadata().unwrap().len(), FILE_BYTES);
        assert_eq!(stream_sha256(file), hash);
    }
    println!(
        "Restored {archive_size} archive bytes, {db_size} SQLite bytes, {} activities and {FILES} attachments",
        ROWS + 1
    );
}
