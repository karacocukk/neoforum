use crate::db::{Db, DoctorSummary};
use chrono::Utc;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct BackupBundleSummary {
    pub archive_path: PathBuf,
    pub db_bytes: u64,
    pub upload_files: usize,
    pub upload_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RestoreBundleSummary {
    pub safety_backup: Option<PathBuf>,
    pub restored_upload_files: usize,
}

#[derive(Serialize)]
struct BundleManifest {
    format_version: u32,
    created_at: String,
    schema_version: i64,
    db_bytes: u64,
    upload_files: usize,
    upload_bytes: u64,
}

pub fn resolve_uploads_dir(db_path: &str, explicit: Option<&str>) -> PathBuf {
    if let Some(dir) = explicit.map(str::trim).filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    if db_path == ":memory:" {
        return PathBuf::from("static/uploads");
    }
    let parent = Path::new(db_path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join("uploads")
}

pub fn is_bundle_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        return true;
    }
    if let Ok(mut f) = File::open(path) {
        let mut magic = [0u8; 2];
        if f.read_exact(&mut magic).is_ok() && magic == [0x1f, 0x8b] {
            return true;
        }
    }
    false
}

pub fn uploads_summary(uploads_dir: &Path) -> (usize, u64) {
    let mut files = Vec::new();
    collect_upload_files(uploads_dir, uploads_dir, &mut files);
    let total_bytes = files
        .iter()
        .filter_map(|(_, abs)| fs::metadata(abs).ok().map(|m| m.len()))
        .sum();
    (files.len(), total_bytes)
}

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

pub fn backup_bundle(
    db_path: &str,
    uploads_dir: &Path,
    dest_path: &str,
) -> Result<BackupBundleSummary, String> {
    let dest = PathBuf::from(dest_path);
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create backup directory: {e}"))?;
        }
    }

    let stamp = Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let tmp_db = dest.with_file_name(format!(".neoforum-bundle-db-{stamp}.db"));
    let tmp_tar = dest.with_file_name(format!(".neoforum-bundle-{stamp}.tar.gz"));

    backup_database(
        db_path,
        tmp_db
            .to_str()
            .ok_or_else(|| "non-UTF8 temp database path".to_string())?,
    )?;

    let write_result = (|| -> Result<(u64, usize, u64), String> {
        let db_report = run_doctor(
            tmp_db
                .to_str()
                .ok_or_else(|| "non-UTF8 temp database path".to_string())?,
        )?;
        let db_bytes = fs::metadata(&tmp_db)
            .map_err(|e| format!("failed to stat snapshot database: {e}"))?
            .len();

        let mut upload_entries = Vec::new();
        collect_upload_files(uploads_dir, uploads_dir, &mut upload_entries);
        upload_entries.sort_by(|a, b| a.0.cmp(&b.0));

        let mut upload_bytes = 0u64;
        for (_, abs) in &upload_entries {
            if let Ok(meta) = fs::metadata(abs) {
                upload_bytes += meta.len();
            }
        }

        let manifest = BundleManifest {
            format_version: 1,
            created_at: Utc::now().to_rfc3339(),
            schema_version: db_report.schema_version,
            db_bytes,
            upload_files: upload_entries.len(),
            upload_bytes,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| format!("failed to serialize backup manifest: {e}"))?;

        let out_file =
            File::create(&tmp_tar).map_err(|e| format!("failed to create backup archive: {e}"))?;
        let mut gz = GzEncoder::new(out_file, Compression::default());

        write_tar_bytes(&mut gz, "manifest.json", &manifest_bytes)?;
        write_tar_file(&mut gz, "neo_forum.db", &tmp_db)?;
        for (rel, abs) in &upload_entries {
            let archive_name = format!("uploads/{rel}");
            write_tar_file(&mut gz, &archive_name, abs)?;
        }

        // Standard tar end-of-archive marker (two 512-byte zero blocks)
        gz.write_all(&[0u8; 1024])
            .map_err(|e| format!("failed to finalize tar stream: {e}"))?;
        gz.finish()
            .map_err(|e| format!("failed to finish gzip stream: {e}"))?;

        Ok((db_bytes, upload_entries.len(), upload_bytes))
    })();

    let _ = fs::remove_file(&tmp_db);
    remove_sqlite_sidecars(&tmp_db);

    let (db_bytes, upload_files, upload_bytes) = match write_result {
        Ok(stats) => stats,
        Err(err) => {
            let _ = fs::remove_file(&tmp_tar);
            return Err(err);
        }
    };

    fs::rename(&tmp_tar, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp_tar);
        format!("failed to finalize backup archive: {e}")
    })?;

    Ok(BackupBundleSummary {
        archive_path: dest,
        db_bytes,
        upload_files,
        upload_bytes,
    })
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

pub fn restore_bundle(
    archive_path: &str,
    db_path: &str,
    uploads_dir: &Path,
) -> Result<RestoreBundleSummary, String> {
    let src = Path::new(archive_path);
    if !src.is_file() {
        return Err(format!("backup archive not found: {}", src.display()));
    }

    let target_db = Path::new(db_path);
    let base_parent = target_db
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(base_parent)
        .map_err(|e| format!("failed to create database directory: {e}"))?;

    let stamp_ns = Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let staging_dir = base_parent.join(format!(".neoforum-restore-staging-{stamp_ns}"));
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("failed to create restore staging directory: {e}"))?;

    let extract_result = extract_bundle_to_staging(src, &staging_dir);
    let restored_upload_files = match extract_result {
        Ok(count) => count,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let staged_db = staging_dir.join("neo_forum.db");
    if !staged_db.is_file() {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err("backup archive does not contain neo_forum.db".to_string());
    }

    let staged_db_str = staged_db
        .to_str()
        .ok_or_else(|| "non-UTF8 staged database path".to_string())?;
    let verify_result = (|| -> Result<(), String> {
        let verify_db =
            Db::open(staged_db_str).map_err(|e| format!("invalid database in archive: {e}"))?;
        let report = verify_db
            .doctor_summary()
            .map_err(|e| format!("archive database integrity check failed: {e}"))?;
        if report.integrity != "ok" {
            return Err(format!(
                "refusing to restore corrupted archive database: {}",
                report.integrity
            ));
        }
        Ok(())
    })();
    remove_sqlite_sidecars(&staged_db);
    if let Err(err) = verify_result {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let mut safety_backup = None;
    if target_db.exists() {
        let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
        let bak_path = PathBuf::from(format!("{db_path}.pre-restore-{stamp}.tar.gz"));
        let bak_str = bak_path
            .to_str()
            .ok_or_else(|| "non-UTF8 safety backup path".to_string())?;
        if let Err(err) = backup_bundle(db_path, uploads_dir, bak_str) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(format!(
                "failed to create pre-restore rollback archive: {err}"
            ));
        }
        safety_backup = Some(bak_path);
    }

    remove_sqlite_sidecars(target_db);
    if let Err(err) = fs::copy(&staged_db, target_db) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(format!("failed to restore database file: {err}"));
    }

    let staged_uploads = staging_dir.join("uploads");
    if let Err(err) = replace_uploads_directory(&staged_uploads, uploads_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    let _ = fs::remove_dir_all(&staging_dir);

    let post_report = run_doctor(db_path)?;
    if post_report.integrity != "ok" {
        return Err(format!(
            "post-restore integrity check failed: {}",
            post_report.integrity
        ));
    }

    Ok(RestoreBundleSummary {
        safety_backup,
        restored_upload_files,
    })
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

fn collect_upload_files(root: &Path, current: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if file_type.is_dir() {
            collect_upload_files(root, &path, out);
        } else if file_type.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let parts: Option<Vec<&str>> = rel
                    .components()
                    .map(|c| match c {
                        Component::Normal(os) => os.to_str(),
                        _ => None,
                    })
                    .collect();
                if let Some(parts) = parts {
                    let rel_posix = parts.join("/");
                    if !rel_posix.is_empty() && rel_posix.len() <= 240 {
                        out.push((rel_posix, path));
                    }
                }
            }
        }
    }
}

fn replace_uploads_directory(staged_uploads: &Path, target_uploads: &Path) -> Result<(), String> {
    if target_uploads.exists() {
        fs::remove_dir_all(target_uploads)
            .map_err(|e| format!("failed to clear existing uploads directory: {e}"))?;
    }
    fs::create_dir_all(target_uploads)
        .map_err(|e| format!("failed to create uploads directory: {e}"))?;
    if staged_uploads.is_dir() {
        copy_dir_recursive(staged_uploads, target_uploads)?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create directory {}: {e}", dst.display()))?;
    let entries = fs::read_dir(src)
        .map_err(|e| format!("failed to read directory {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("failed to read directory entry: {e}"))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("failed to read file type: {e}"))?;
        if file_type.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "failed to restore file {} -> {}: {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
        }
    }
    Ok(())
}

fn write_tar_file<W: Write>(writer: &mut W, name: &str, path: &Path) -> Result<(), String> {
    let mut file = File::open(path)
        .map_err(|e| format!("failed to open {} for backup: {e}", path.display()))?;
    let size = file
        .metadata()
        .map_err(|e| format!("failed to stat {}: {e}", path.display()))?
        .len();
    let header = build_ustar_header(name, size)?;
    writer
        .write_all(&header)
        .map_err(|e| format!("failed to write tar header for {name}: {e}"))?;
    let copied = io::copy(&mut file, writer)
        .map_err(|e| format!("failed to stream {name} into backup archive: {e}"))?;
    if copied != size {
        return Err(format!(
            "file {name} changed size during backup ({copied} != {size})"
        ));
    }
    write_tar_padding(writer, size)
}

fn write_tar_bytes<W: Write>(writer: &mut W, name: &str, data: &[u8]) -> Result<(), String> {
    let size = data.len() as u64;
    let header = build_ustar_header(name, size)?;
    writer
        .write_all(&header)
        .map_err(|e| format!("failed to write tar header for {name}: {e}"))?;
    writer
        .write_all(data)
        .map_err(|e| format!("failed to write {name} into backup archive: {e}"))?;
    write_tar_padding(writer, size)
}

fn write_tar_padding<W: Write>(writer: &mut W, size: u64) -> Result<(), String> {
    let rem = (size % 512) as usize;
    if rem != 0 {
        let pad = [0u8; 512];
        writer
            .write_all(&pad[..512 - rem])
            .map_err(|e| format!("failed to write tar padding: {e}"))?;
    }
    Ok(())
}

fn build_ustar_header(path: &str, size: u64) -> Result<[u8; 512], String> {
    let (prefix, name) = split_ustar_path(path)?;
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    write_octal(&mut header[100..108], 0o644);
    write_octal(&mut header[108..116], 0);
    write_octal(&mut header[116..124], 0);
    write_octal(&mut header[124..136], size);
    let mtime = Utc::now().timestamp().max(0) as u64;
    write_octal(&mut header[136..148], mtime);
    header[148..156].fill(b' ');
    header[156] = b'0'; // regular file
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    let chk_str = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(chk_str.as_bytes());
    Ok(header)
}

fn split_ustar_path(path: &str) -> Result<(&str, &str), String> {
    if path.len() <= 100 {
        return Ok(("", path));
    }
    for (idx, ch) in path.char_indices() {
        if ch == '/' {
            let prefix = &path[..idx];
            let name = &path[idx + 1..];
            if prefix.len() <= 155 && !name.is_empty() && name.len() <= 100 {
                return Ok((prefix, name));
            }
        }
    }
    Err(format!("archive path exceeds POSIX ustar limits: {path}"))
}

fn write_octal(dest: &mut [u8], value: u64) {
    let width = dest.len() - 1;
    let encoded = format!("{value:0width$o}");
    let bytes = encoded.as_bytes();
    let start = bytes.len().saturating_sub(width);
    let slice = &bytes[start..];
    let offset = width.saturating_sub(slice.len());
    dest[..width].fill(b'0');
    dest[offset..width].copy_from_slice(slice);
    dest[width] = 0;
}

fn extract_bundle_to_staging(archive: &Path, staging_dir: &Path) -> Result<usize, String> {
    let file = File::open(archive).map_err(|e| format!("failed to open backup archive: {e}"))?;
    let mut decoder = GzDecoder::new(file);
    let mut upload_count = 0usize;
    let mut header = [0u8; 512];

    loop {
        if !read_exact_or_eof(&mut decoder, &mut header)? {
            break;
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }

        verify_tar_checksum(&header)?;
        let typeflag = header[156];
        let name_part = read_cstr(&header[..100])?;
        let prefix_part = read_cstr(&header[345..500])?;
        let full_name = if prefix_part.is_empty() {
            name_part
        } else {
            format!("{prefix_part}/{name_part}")
        };
        let size = parse_octal(&header[124..136])?;
        let padded_skip = (512 - (size % 512)) % 512;

        if typeflag == b'5' {
            // Directory entry: validate path and ignore payload
            let _ = validate_archive_rel_path(&full_name, true)?;
            continue;
        }
        if typeflag != b'0' && typeflag != 0 {
            return Err(format!(
                "unsupported non-regular tar entry '{full_name}' (type '{}')",
                typeflag as char
            ));
        }

        let safe_rel = validate_archive_rel_path(&full_name, false)?;
        let dest_path = staging_dir.join(&safe_rel);
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create staging parent dir: {e}"))?;
        }
        let mut out = File::create(&dest_path)
            .map_err(|e| format!("failed to create staged file {}: {e}", dest_path.display()))?;
        let mut limited = (&mut decoder).take(size);
        let copied = io::copy(&mut limited, &mut out)
            .map_err(|e| format!("failed to extract {full_name}: {e}"))?;
        if copied != size {
            return Err(format!("truncated archive entry: {full_name}"));
        }
        if padded_skip > 0 {
            let mut discard = vec![0u8; padded_skip as usize];
            decoder
                .read_exact(&mut discard)
                .map_err(|e| format!("truncated tar padding after {full_name}: {e}"))?;
        }

        if safe_rel.starts_with("uploads") {
            upload_count += 1;
        }
    }

    Ok(upload_count)
}

fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> Result<bool, String> {
    let mut read_total = 0;
    while read_total < buf.len() {
        let n = reader
            .read(&mut buf[read_total..])
            .map_err(|e| format!("failed to read backup archive: {e}"))?;
        if n == 0 {
            if read_total == 0 {
                return Ok(false);
            }
            return Err("unexpected EOF in backup archive header".to_string());
        }
        read_total += n;
    }
    Ok(true)
}

fn verify_tar_checksum(header: &[u8; 512]) -> Result<(), String> {
    let expected = parse_octal(&header[148..156])?;
    let mut computed = 0u64;
    for (idx, &byte) in header.iter().enumerate() {
        if (148..156).contains(&idx) {
            computed += u64::from(b' ');
        } else {
            computed += u64::from(byte);
        }
    }
    if computed != expected {
        return Err("corrupted tar header checksum in backup archive".to_string());
    }
    Ok(())
}

fn read_cstr(bytes: &[u8]) -> Result<String, String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end])
        .map(|s| s.to_string())
        .map_err(|_| "non-UTF8 filename in backup archive".to_string())
}

fn parse_octal(bytes: &[u8]) -> Result<u64, String> {
    let text = read_cstr(bytes)?;
    let trimmed = text.trim_matches(|c: char| c == ' ' || c == '\0');
    if trimmed.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(trimmed, 8)
        .map_err(|_| format!("invalid octal value '{trimmed}' in backup archive"))
}

fn validate_archive_rel_path(raw: &str, allow_dir: bool) -> Result<PathBuf, String> {
    let trimmed = raw.trim_start_matches("./");
    let trimmed = if allow_dir {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    };
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(format!("unsafe archive entry path: {raw}"));
    }

    let mut clean = PathBuf::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => {
                let s = part
                    .to_str()
                    .ok_or_else(|| format!("non-UTF8 archive path: {raw}"))?;
                if s.is_empty() || s == "." || s == ".." {
                    return Err(format!("unsafe archive entry path: {raw}"));
                }
                clean.push(s);
            }
            _ => return Err(format!("unsafe archive entry path: {raw}")),
        }
    }

    let allowed = clean == Path::new("manifest.json")
        || clean == Path::new("neo_forum.db")
        || clean == Path::new("uploads")
        || clean.starts_with("uploads");
    if !allowed {
        return Err(format!("unexpected file in backup archive: {raw}"));
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::{
        backup_bundle, backup_database, build_ustar_header, restore_bundle, restore_database,
        run_doctor, uploads_summary,
    };
    use crate::db::Db;
    use flate2::{write::GzEncoder, Compression};
    use std::{env, fs, io::Write};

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

    #[test]
    fn backup_and_restore_bundle_preserves_database_and_uploads() {
        let tmp_dir = env::temp_dir().join(format!(
            "neoforum_bundle_test_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let uploads_dir = tmp_dir.join("uploads");
        fs::create_dir_all(uploads_dir.join("avatars")).unwrap();
        fs::create_dir_all(uploads_dir.join("assets")).unwrap();
        fs::write(uploads_dir.join("avatars/admin.png"), b"fake-avatar-bytes").unwrap();
        fs::write(uploads_dir.join("assets/logo.png"), b"fake-logo-bytes").unwrap();

        let db_file = tmp_dir.join("forum.db");
        let archive_file = tmp_dir.join("full_backup.tar.gz");
        let db_str = db_file.to_str().unwrap();
        let archive_str = archive_file.to_str().unwrap();

        {
            let db = Db::open(db_str).unwrap();
            db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
                .unwrap();
            let cat = db.create_category("General", "General talk").unwrap();
            db.create_thread(cat, 1, "Bundle test", None, "Important thread", false)
                .unwrap();
        }

        let (count, bytes) = uploads_summary(&uploads_dir);
        assert_eq!(count, 2);
        assert_eq!(bytes, 32);

        let summary = backup_bundle(db_str, &uploads_dir, archive_str).unwrap();
        assert!(summary.archive_path.is_file());
        assert_eq!(summary.upload_files, 2);
        assert!(summary.db_bytes > 0);

        // Mutate both live database and live uploads after backup
        {
            let db = Db::open(db_str).unwrap();
            db.delete_thread(1, 1).unwrap();
            assert_eq!(db.get_stats().unwrap().total_threads, 0);
        }
        fs::remove_file(uploads_dir.join("avatars/admin.png")).unwrap();
        fs::write(uploads_dir.join("stale.png"), b"should-be-removed").unwrap();

        let restored = restore_bundle(archive_str, db_str, &uploads_dir).unwrap();
        assert_eq!(restored.restored_upload_files, 2);
        assert!(restored.safety_backup.as_ref().is_some_and(|p| p.is_file()));

        let report = run_doctor(db_str).unwrap();
        assert_eq!(report.integrity, "ok");
        assert_eq!(report.thread_count, 1);
        assert_eq!(
            fs::read(uploads_dir.join("avatars/admin.png")).unwrap(),
            b"fake-avatar-bytes"
        );
        assert_eq!(
            fs::read(uploads_dir.join("assets/logo.png")).unwrap(),
            b"fake-logo-bytes"
        );
        assert!(!uploads_dir.join("stale.png").exists());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn restore_bundle_rejects_path_traversal_entries() {
        let tmp_dir = env::temp_dir().join(format!(
            "neoforum_bundle_traversal_{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let bad_archive = tmp_dir.join("evil.tar.gz");
        let db_file = tmp_dir.join("forum.db");
        let uploads_dir = tmp_dir.join("uploads");

        {
            let f = fs::File::create(&bad_archive).unwrap();
            let mut gz = GzEncoder::new(f, Compression::default());
            let payload = b"pwned";
            let hdr = build_ustar_header("../escape.txt", payload.len() as u64).unwrap();
            gz.write_all(&hdr).unwrap();
            gz.write_all(payload).unwrap();
            gz.write_all(&vec![0u8; 512 - payload.len()]).unwrap();
            gz.write_all(&[0u8; 1024]).unwrap();
            gz.finish().unwrap();
        }

        let err = restore_bundle(
            bad_archive.to_str().unwrap(),
            db_file.to_str().unwrap(),
            &uploads_dir,
        )
        .unwrap_err();
        assert!(err.contains("unsafe archive entry path"));
        assert!(!tmp_dir.join("escape.txt").exists());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
