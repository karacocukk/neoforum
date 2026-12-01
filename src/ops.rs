use crate::db::{Db, DoctorSummary};
use chrono::Utc;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn backup_database(db_path: &str, dest_path: &str) -> Result<PathBuf, String> {
    let dest = PathBuf::from(dest_path);
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create backup directory: {e}"))?;
        }
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        dest.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("neoforum_backup"),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let tmp_path = dest.with_file_name(tmp_name);
    if tmp_path.exists() {
        let _ = fs::remove_file(&tmp_path);
    }

    let db = Db::open(db_path).map_err(|e| format!("failed to open source database: {e}"))?;
    db.backup_to(&tmp_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("SQLite VACUUM INTO backup failed: {e}")
    })?;

    // Verify the generated snapshot before moving into place
    let verify_db = Db::open(
        tmp_path
            .to_str()
            .ok_or_else(|| "non-UTF8 temp path".to_string())?,
    )
    .map_err(|e| format!("failed to open backup for verification: {e}"))?;
    let report = verify_db
        .doctor_summary()
        .map_err(|e| format!("failed to verify backup integrity: {e}"))?;
    drop(verify_db);
    if report.integrity != "ok" {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "backup integrity check failed: {}",
            report.integrity
        ));
    }

    // Clean any temporary WAL/SHM created during verification before atomic rename
    remove_sqlite_sidecars(&tmp_path);
    fs::rename(&tmp_path, &dest).map_err(|e| format!("failed to finalize backup file: {e}"))?;
    Ok(dest)
}

pub fn restore_database(backup_path: &str, db_path: &str) -> Result<Option<PathBuf>, String> {
    let src = Path::new(backup_path);
    if !src.is_file() {
        return Err(format!("backup file not found: {}", src.display()));
    }
    let verify_src =
        Db::open(backup_path).map_err(|e| format!("invalid backup SQLite file: {e}"))?;
    let src_report = verify_src
        .doctor_summary()
        .map_err(|e| format!("backup integrity check failed: {e}"))?;
    drop(verify_src);
    if src_report.integrity != "ok" {
        return Err(format!(
            "refusing to restore corrupted backup: {}",
            src_report.integrity
        ));
    }
    remove_sqlite_sidecars(src);

    let target = Path::new(db_path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create database directory: {e}"))?;
        }
    }

    let mut safety_copy = None;
    if target.exists() {
        let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
        let bak_path = PathBuf::from(format!("{db_path}.pre-restore-{stamp}.bak"));
        backup_database(db_path, bak_path.to_str().unwrap_or("pre-restore.bak"))?;
        safety_copy = Some(bak_path);
    }

    remove_sqlite_sidecars(target);
    fs::copy(src, target).map_err(|e| format!("failed to copy backup to target: {e}"))?;

    let restored =
        Db::open(db_path).map_err(|e| format!("restored database failed to open: {e}"))?;
    let post_report = restored
        .doctor_summary()
        .map_err(|e| format!("post-restore integrity check failed: {e}"))?;
    if post_report.integrity != "ok" {
        return Err(format!(
            "post-restore integrity check failed: {}",
            post_report.integrity
        ));
    }
    Ok(safety_copy)
}

pub fn run_doctor(db_path: &str) -> Result<DoctorSummary, String> {
    let db = Db::open(db_path).map_err(|e| format!("failed to open database: {e}"))?;
    db.doctor_summary()
        .map_err(|e| format!("doctor query failed: {e}"))
}

fn remove_sqlite_sidecars(db_file: &Path) {
    if let Some(base) = db_file.to_str() {
        let _ = fs::remove_file(format!("{base}-wal"));
        let _ = fs::remove_file(format!("{base}-shm"));
    }
}

#[cfg(test)]
mod tests {
    use super::{backup_database, restore_database, run_doctor};
    use crate::db::Db;
    use std::{env, fs};

    #[test]
    fn backup_restore_and_doctor_roundtrip_on_disk() {
        let tmp_dir = env::temp_dir().join(format!(
            "neoforum_ops_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let db_file = tmp_dir.join("forum.db");
        let bak_file = tmp_dir.join("forum_backup.db");
        let db_str = db_file.to_str().unwrap();
        let bak_str = bak_file.to_str().unwrap();

        {
            let db = Db::open(db_str).unwrap();
            db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
                .unwrap();
            let cat = db.create_category("Rust", "Rust systems").unwrap();
            db.create_thread(cat, 1, "Backup test", None, "Important data", false)
                .unwrap();
        }

        let created = backup_database(db_str, bak_str).unwrap();
        assert!(created.is_file());

        // Mutate live DB after backup
        {
            let db = Db::open(db_str).unwrap();
            db.delete_thread(1, 1).unwrap();
            assert_eq!(db.get_stats().unwrap().total_threads, 0);
        }

        // Restore from backup and verify original thread is back + safety copy exists
        let safety = restore_database(bak_str, db_str).unwrap();
        assert!(safety.as_ref().is_some_and(|p| p.is_file()));

        let report = run_doctor(db_str).unwrap();
        assert_eq!(report.integrity, "ok");
        assert!(report.schema_version >= 3);
        assert_eq!(report.admin_count, 1);
        assert_eq!(report.thread_count, 1);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
