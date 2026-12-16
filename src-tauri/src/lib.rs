use base64::{Engine as _, engine::general_purpose};
use lettre::{
    message::{header::ContentType, Mailbox},
    AsyncSmtpTransport, AsyncTransport, Message,
    Tokio1Executor,
    transport::smtp::authentication::Credentials,
};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

// ---- Auth verify ----

#[derive(Serialize, Deserialize)]
struct VerifyResult {
    email: String,
    tier: String,
}

#[tauri::command]
async fn verify_license(server_url: String, api_key: String) -> Result<VerifyResult, String> {
    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/api/auth/verify", server_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    match resp.status() {
        reqwest::StatusCode::UNAUTHORIZED => return Err("401: Ogiltig API-nyckel".to_string()),
        reqwest::StatusCode::PAYMENT_REQUIRED => {
            return Err("402: Prenumerationen har gått ut".to_string())
        }
        s if !s.is_success() => return Err(format!("Serverfel: {}", s)),
        _ => {}
    }

    resp.json::<VerifyResult>().await.map_err(|e| e.to_string())
}

// ---- Manifest check ----

#[derive(Deserialize)]
struct ManifestFileEntry {
    name: String,
    size: i64,
    sha256: String,
}

#[derive(Deserialize)]
struct ManifestResponse {
    files: HashMap<String, ManifestFileEntry>,
}

#[derive(Serialize)]
struct DbFileInfo {
    name: String,
    size: i64,
    sha256: String,
}

#[derive(Serialize)]
struct ManifestCheckResult {
    needs_update: bool,
    file: Option<DbFileInfo>,
    etag: String,
}

fn tier_to_manifest_key(tier: &str) -> &str {
    match tier {
        "desktop" | "demo" => "pro",
        t => t,
    }
}

#[tauri::command]
fn file_exists(path: String) -> bool {
    std::path::Path::new(&path).exists()
}

#[tauri::command]
async fn check_manifest(
    server_url: String,
    tier: String,
    current_etag: String,
    current_sha256: String,
) -> Result<ManifestCheckResult, String> {
    let client = reqwest::Client::new();
    let mut req = client.get(format!("{}/api/manifest", server_url));
    if !current_etag.is_empty() {
        req = req.header("If-None-Match", current_etag.clone());
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;

    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(ManifestCheckResult {
            needs_update: false,
            file: None,
            etag: current_etag,
        });
    }

    if !resp.status().is_success() {
        return Err(format!("Serverfel: {}", resp.status()));
    }

    let etag = resp
        .headers()
        .get("ETag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let manifest: ManifestResponse = resp.json().await.map_err(|e| e.to_string())?;
    let key = tier_to_manifest_key(&tier);
    let entry = manifest
        .files
        .get(key)
        .ok_or_else(|| format!("Ingen fil tillgänglig för tier '{}'", tier))?;

    let needs_update = entry.sha256 != current_sha256;

    Ok(ManifestCheckResult {
        needs_update,
        file: if needs_update {
            Some(DbFileInfo {
                name: entry.name.clone(),
                size: entry.size,
                sha256: entry.sha256.clone(),
            })
        } else {
            None
        },
        etag,
    })
}

// ---- Download ----

#[derive(Serialize, Clone)]
struct DownloadProgress {
    downloaded: u64,
    total: u64,
}

#[tauri::command]
async fn download_db(
    app: AppHandle,
    server_url: String,
    api_key: String,
    expected_sha256: String,
    file_name: String,
) -> Result<String, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tokio::fs::create_dir_all(&data_dir)
        .await
        .map_err(|e| e.to_string())?;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/download", server_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    match resp.status() {
        reqwest::StatusCode::UNAUTHORIZED => return Err("401: Ogiltig API-nyckel".to_string()),
        reqwest::StatusCode::PAYMENT_REQUIRED => {
            return Err("402: Prenumerationen har gått ut".to_string())
        }
        s if !s.is_success() => return Err(format!("Serverfel: {}", s)),
        _ => {}
    }

    let total = resp.content_length().unwrap_or(0);
    let temp_path = data_dir.join("download.tmp");
    let mut out_file = tokio::fs::File::create(&temp_path)
        .await
        .map_err(|e| e.to_string())?;
    let mut downloaded = 0u64;
    let mut hasher = sha2::Sha256::new();
    let mut response = resp;

    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        out_file
            .write_all(&chunk)
            .await
            .map_err(|e| e.to_string())?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        let _ = app.emit(
            "download-progress",
            DownloadProgress { downloaded, total },
        );
    }

    let computed = format!("{:x}", hasher.finalize());
    if computed != expected_sha256 {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err("SHA256-kontroll misslyckades – filen kan vara skadad".to_string());
    }

    let final_path = if file_name.ends_with(".zip") {
        let out_path = data_dir.join("foretagsdatabasen.sqlite");
        let tmp = temp_path.clone();
        let out = out_path.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let f = std::fs::File::open(&tmp).map_err(|e| e.to_string())?;
            let mut archive = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
                let name = entry.name().to_string();
                if name.ends_with(".sqlite") || name.ends_with(".db") {
                    let mut dst =
                        std::fs::File::create(&out).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut dst).map_err(|e| e.to_string())?;
                    return Ok(());
                }
            }
            Err("Ingen .sqlite-fil hittades i zip-arkivet".to_string())
        })
        .await
        .map_err(|e| e.to_string())??;
        let _ = tokio::fs::remove_file(&temp_path).await;
        out_path
    } else {
        let out_path = data_dir.join("foretagsdatabasen.sqlite");
        let _ = tokio::fs::remove_file(&out_path).await;
        tokio::fs::rename(&temp_path, &out_path)
            .await
            .map_err(|e| e.to_string())?;
        out_path
    };

    final_path
        .to_str()
        .ok_or_else(|| "Ogiltig sökväg".to_string())
        .map(|s| s.to_string())
}

// ---- SNI-synonymer ----

#[derive(serde::Serialize)]
struct SniSynonym {
    kod: String,
    benamning: String,
    synonymer: String,
}

// Läser sni_synonymer-tabellen (AI-genererade vardagsord→SNI-kod-synonymer,
// se foretagsregistret-dev-skillens sni-synonym-generation.md) från den
// exporterade SQLite-filen. Äldre nedladdad databas kan sakna tabellen —
// då returneras en tom lista (anropande kod degraderar tyst, se loadSniCodes
// för samma mönster).
#[tauri::command]
async fn get_sni_synonyms(db_path: String) -> Result<Vec<SniSynonym>, String> {
    tokio::task::spawn_blocking(move || {
        let conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
        let mut stmt = match conn.prepare("SELECT kod, benamning, synonymer FROM sni_synonymer") {
            Ok(s) => s,
            Err(_) => return Ok(Vec::new()),
        };
        let rows = stmt
            .query_map([], |row| {
                Ok(SniSynonym {
                    kod: row.get(0)?,
                    benamning: row.get(1)?,
                    synonymer: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- Schema ----

#[tauri::command]
async fn get_schema(app: AppHandle, db_path: String) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    tokio::task::spawn_blocking(move || {
        let conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .map_err(|e| e.to_string())?;
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .filter(|t| t != "ai_expl")
            .collect();

        let mut schema = std::collections::HashMap::new();
        for table in tables {
            let mut col_stmt = conn
                .prepare(&format!("PRAGMA table_info(\"{}\")", table))
                .map_err(|e| e.to_string())?;
            let cols: Vec<String> = col_stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            schema.insert(table, cols);
        }

        // Exponera crm_bolag (lagrad i separata mailutskick.db, se query_db som
        // ATTACHar samma fil) i schemat så AI-sökningen känner till het/kall/
        // återkomst-statusar och kan föreslå JOIN mot dem.
        if let Ok(mail_path) = get_mail_db_path(&app) {
            if let Ok(mail_conn) = open_mail_db(&mail_path) {
                if let Ok(mut col_stmt) = mail_conn.prepare("PRAGMA table_info(\"crm_bolag\")") {
                    let cols: Vec<String> = col_stmt
                        .query_map([], |row| row.get::<_, String>(1))
                        .map_err(|e| e.to_string())?
                        .filter_map(|r| r.ok())
                        .collect();
                    if !cols.is_empty() {
                        schema.insert("crm_bolag".to_string(), cols);
                    }
                }
            }
        }
        Ok(schema)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_ai_explanations(db_path: String) -> Result<std::collections::HashMap<String, std::collections::HashMap<String, String>>, String> {
    tokio::task::spawn_blocking(move || {
        let conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
        let exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='ai_expl'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !exists {
            return Ok(std::collections::HashMap::new());
        }
        let mut stmt = conn
            .prepare("SELECT tabell, kolumn, beskrivning FROM ai_expl")
            .map_err(|e| e.to_string())?;
        let mut result: std::collections::HashMap<String, std::collections::HashMap<String, String>> = std::collections::HashMap::new();
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows.filter_map(|r| r.ok()) {
            result.entry(row.0).or_default().insert(row.1, row.2);
        }
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- Query DB ----

#[derive(Serialize)]
struct QueryResult {
    columns: Vec<String>,
    rows: Vec<Vec<serde_json::Value>>,
    truncated: bool,
}

const MAX_ROWS: usize = 50_000;

#[tauri::command]
fn register_ulow(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "ulow", 1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx: &rusqlite::functions::Context| {
            // Många kolumner AI-genererad SQL kör ulow() på (verksamhet,
            // sni_1_namn, sateslän, ...) är NULL för en stor andel rader —
            // särskilt vanligt för enskilda firmor som ofta saknar SNI-data.
            // ctx.get::<String>(0) panikerar/felar på SQL NULL ("Invalid
            // function parameter type Null at index 0"), så hantera NULL
            // explicit och returnera NULL tillbaka (matchar SQL-semantik:
            // LOWER(NULL) är också NULL i SQLite) istället för att låta
            // hela frågan krascha.
            let value = ctx.get_raw(0);
            match value {
                rusqlite::types::ValueRef::Null => Ok(None),
                _ => {
                    let s: String = ctx.get(0)?;
                    Ok(Some(s.to_lowercase()))
                }
            }
        },
    )
}

#[tauri::command]
async fn query_db(app: AppHandle, db_path: String, sql: String) -> Result<QueryResult, String> {
    tokio::task::spawn_blocking(move || {
        let conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
        register_ulow(&conn).map_err(|e| e.to_string())?;

        // ATTACHa mailutskick.db som "crm" så AI-genererad SQL kan JOIN:a
        // bolag mot crm_bolag (het/kall/återkomst) trots att CRM-statusen
        // lever i en helt separat databasfil. open_mail_db säkerställer att
        // crm_bolag-tabellen finns innan ATTACH (annars misslyckas JOIN mot
        // en tom/nyskapad fil). Misslyckas detta (t.ex. ingen mailutskick.db
        // än) är det inte fatalt — vanliga bolag-sökningar funkar ändå.
        if let Ok(mail_path) = get_mail_db_path(&app) {
            if open_mail_db(&mail_path).is_ok() {
                if let Some(mail_path_str) = mail_path.to_str() {
                    let _ = conn.execute("ATTACH DATABASE ?1 AS crm", [mail_path_str]);
                }
            }
        }

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let columns: Vec<String> = stmt.column_names().iter().map(|&s| s.to_string()).collect();
        let col_count = columns.len();

        let mut rows: Vec<Vec<serde_json::Value>> = Vec::new();
        let mut raw = stmt.query([]).map_err(|e| e.to_string())?;
        let mut truncated = false;

        while let Some(row) = raw.next().map_err(|e| e.to_string())? {
            if rows.len() >= MAX_ROWS {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(col_count);
            for i in 0..col_count {
                let val = match row.get_ref(i).map_err(|e| e.to_string())? {
                    rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                    rusqlite::types::ValueRef::Integer(n) => serde_json::json!(n),
                    rusqlite::types::ValueRef::Real(f) => {
                        serde_json::Number::from_f64(f)
                            .map(serde_json::Value::Number)
                            .unwrap_or_else(|| serde_json::Value::String(f.to_string()))
                    }
                    rusqlite::types::ValueRef::Text(s) => {
                        serde_json::Value::String(String::from_utf8_lossy(s).to_string())
                    }
                    rusqlite::types::ValueRef::Blob(b) => {
                        serde_json::Value::String(format!("<blob {} bytes>", b.len()))
                    }
                };
                values.push(val);
            }
            rows.push(values);
        }

        Ok(QueryResult { columns, rows, truncated })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_file(filename: String, content: String, extension: Option<String>) -> Result<(), String> {
    let ext = extension.as_deref().unwrap_or("json");
    let filter_name = match ext { "csv" => "CSV", _ => "JSON" };
    let path = rfd::AsyncFileDialog::new()
        .set_file_name(&filename)
        .add_filter(filter_name, &[ext])
        .save_file()
        .await
        .ok_or_else(|| "Avbruten".to_string())?;
    tokio::fs::write(path.path(), content.as_bytes())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_file_binary(filename: String, data: String) -> Result<(), String> {
    let bytes = general_purpose::STANDARD.decode(&data).map_err(|e| e.to_string())?;
    let ext = filename.rsplit('.').next().unwrap_or("bin");
    let filter_name = match ext { "xlsx" => "Excel", _ => "Fil" };
    let path = rfd::AsyncFileDialog::new()
        .set_file_name(&filename)
        .add_filter(filter_name, &[ext])
        .save_file()
        .await
        .ok_or_else(|| "Avbruten".to_string())?;
    tokio::fs::write(path.path(), bytes)
        .await
        .map_err(|e| e.to_string())
}

// ---- Claude-proxy ----

const AI_PROXY_URL: &str = "https://fr-ai-proxy.tubbs.workers.dev";
const AI_PROXY_SECRET: &str = "MiffPiffRufsig23Katt";

#[derive(serde::Serialize)]
struct DbStats {
    total: i64,
    med_email: i64,
    med_webbadress: i64,
    med_arsredovisning: i64,
    med_koordinater: i64,
    saknar_lan: i64,
    generated_at: String,
}

#[tauri::command]
fn get_db_stats(db_path: String) -> Result<DbStats, String> {
    let conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
    let mut s = DbStats {
        total: 0, med_email: 0, med_webbadress: 0,
        med_arsredovisning: 0, med_koordinater: 0, saknar_lan: 0, generated_at: String::new(),
    };
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1", [], |r| r.get(0)).map(|v| s.total = v).ok();
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1 AND email != ''", [], |r| r.get(0)).map(|v| s.med_email = v).ok();
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1 AND webbadress != ''", [], |r| r.get(0)).map(|v| s.med_webbadress = v).ok();
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1 AND ar_year IS NOT NULL", [], |r| r.get(0)).map(|v| s.med_arsredovisning = v).ok();
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1 AND lat IS NOT NULL AND lat != 0", [], |r| r.get(0)).map(|v| s.med_koordinater = v).ok();
    // sateslän finns bara i Pro-tier-exporten — saknas kolumnen (Free/Standard)
    // misslyckas query_row tyst via .ok(), saknar_lan blir kvar på 0 (länfiltret
    // existerar inte för de tiersen så varningen är irrelevant där ändå).
    conn.query_row("SELECT COUNT(*) FROM bolag WHERE aktiv = 1 AND (sateslän IS NULL OR sateslän = '')", [], |r| r.get(0)).map(|v| s.saknar_lan = v).ok();
    conn.query_row("SELECT generated_at FROM metadata LIMIT 1", [], |r| r.get(0)).map(|v| s.generated_at = v).ok();
    Ok(s)
}

#[tauri::command]
fn get_os() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

// ---- Mail DB ----

fn sanitize_email(email: &str) -> String {
    // Strip anything after the first non-email character (e.g. scraped HTML like {"target":"_blank"})
    email.trim().chars().take_while(|&c| !matches!(c, '{' | '}' | '<' | '>' | ' ' | '\t' | '\n')).collect()
}

fn get_mail_db_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(data_dir.join("mailutskick.db"))
}

fn open_mail_db(path: &std::path::Path) -> Result<rusqlite::Connection, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let conn = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    conn.execute_batch("
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS sackar (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            namn TEXT NOT NULL,
            skapad TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS sackar_bolag (
            sack_id INTEGER NOT NULL REFERENCES sackar(id) ON DELETE CASCADE,
            orgnr TEXT NOT NULL,
            orgnamn TEXT NOT NULL DEFAULT '',
            email TEXT NOT NULL DEFAULT '',
            reklamsparr TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (sack_id, orgnr)
        );
        CREATE TABLE IF NOT EXISTS sackar_bolag_extra_email (
            sack_id INTEGER NOT NULL REFERENCES sackar(id) ON DELETE CASCADE,
            orgnr TEXT NOT NULL,
            email TEXT NOT NULL,
            PRIMARY KEY (sack_id, orgnr, email)
        );
        CREATE TABLE IF NOT EXISTS crm_bolag (
            orgnr TEXT PRIMARY KEY,
            orgnamn TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL,
            notis TEXT NOT NULL DEFAULT '',
            aterkom_datum TEXT,
            uppdaterad TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS crm_kontakt (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            orgnr TEXT NOT NULL,
            typ TEXT NOT NULL CHECK (typ IN ('telefon', 'email')),
            varde TEXT NOT NULL,
            skapad TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE INDEX IF NOT EXISTS idx_crm_kontakt_orgnr ON crm_kontakt(orgnr);
        CREATE TABLE IF NOT EXISTS templates (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            namn TEXT NOT NULL,
            amne TEXT NOT NULL DEFAULT '',
            brodtext TEXT NOT NULL DEFAULT '',
            skapad TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS utskick (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            sack_id INTEGER NOT NULL REFERENCES sackar(id),
            template_id INTEGER NOT NULL REFERENCES templates(id),
            skapad TEXT NOT NULL DEFAULT (datetime('now')),
            status TEXT NOT NULL DEFAULT 'utkast',
            fordrojning_sek INTEGER NOT NULL DEFAULT 30
        );
        CREATE TABLE IF NOT EXISTS utskick_logg (
            utskick_id INTEGER NOT NULL REFERENCES utskick(id) ON DELETE CASCADE,
            orgnr TEXT NOT NULL,
            skickad_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (utskick_id, orgnr)
        );
    ").map_err(|e| e.to_string())?;
    conn.execute_batch("ALTER TABLE sackar_bolag ADD COLUMN reklamsparr TEXT NOT NULL DEFAULT ''").ok();
    conn.execute_batch("ALTER TABLE templates ADD COLUMN content_type TEXT NOT NULL DEFAULT 'text'").ok();
    Ok(conn)
}

#[derive(Serialize)]
struct Sack {
    id: i64,
    namn: String,
    skapad: String,
    antal: i64,
}

#[tauri::command]
async fn list_sackar(app: AppHandle) -> Result<Vec<Sack>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT s.id, s.namn, s.skapad, COUNT(sb.orgnr) as antal
            FROM sackar s LEFT JOIN sackar_bolag sb ON sb.sack_id = s.id
            GROUP BY s.id ORDER BY s.skapad DESC
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([], |row| Ok(Sack {
            id: row.get(0)?,
            namn: row.get(1)?,
            skapad: row.get(2)?,
            antal: row.get(3)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_sack(app: AppHandle, namn: String) -> Result<i64, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("INSERT INTO sackar (namn) VALUES (?1)", [&namn])
            .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_sack(app: AppHandle, id: i64) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("DELETE FROM sackar WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct SackBolag {
    orgnr: String,
    orgnamn: String,
    email: String,
}

#[tauri::command]
async fn list_sack_bolag(app: AppHandle, sack_id: i64) -> Result<Vec<SackBolag>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT orgnr, orgnamn, email FROM sackar_bolag WHERE sack_id = ?1 ORDER BY orgnamn
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([sack_id], |row| Ok(SackBolag {
            orgnr: row.get(0)?,
            orgnamn: row.get(1)?,
            email: row.get(2)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn add_bolag_to_sack(app: AppHandle, sack_id: i64, orgnr: String, orgnamn: String, email: String, reklamsparr: String) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    let email = sanitize_email(&email);
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "INSERT OR IGNORE INTO sackar_bolag (sack_id, orgnr, orgnamn, email, reklamsparr) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![sack_id, orgnr, orgnamn, email, reklamsparr],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

// Lägg till en kontakts e-post i en säck. Om bolaget (orgnr) redan finns i
// säcken med en ANNAN e-post sparas den nya som en extra mottagare
// (sackar_bolag_extra_email) istället för att skriva över huvudmailet —
// huvudutskicket går till sackar_bolag.email, extra-mottagare får samma
// mail skickat separat i post_utskick.
#[derive(Serialize)]
enum AddContactEmailResult {
    #[serde(rename = "primary")]
    Primary,
    #[serde(rename = "extra")]
    Extra,
    #[serde(rename = "exists")]
    Exists,
}

#[tauri::command]
async fn add_contact_email_to_sack(app: AppHandle, sack_id: i64, orgnr: String, orgnamn: String, email: String) -> Result<AddContactEmailResult, String> {
    let path = get_mail_db_path(&app)?;
    let email = sanitize_email(&email);
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO sackar_bolag (sack_id, orgnr, orgnamn, email, reklamsparr) VALUES (?1, ?2, ?3, ?4, '')",
            rusqlite::params![sack_id, orgnr, orgnamn, email],
        ).map_err(|e| e.to_string())?;
        if changed > 0 {
            return Ok(AddContactEmailResult::Primary);
        }
        let existing_email: String = conn.query_row(
            "SELECT email FROM sackar_bolag WHERE sack_id = ?1 AND orgnr = ?2",
            rusqlite::params![sack_id, orgnr],
            |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        if existing_email == email {
            return Ok(AddContactEmailResult::Exists);
        }
        let changed = conn.execute(
            "INSERT OR IGNORE INTO sackar_bolag_extra_email (sack_id, orgnr, email) VALUES (?1, ?2, ?3)",
            rusqlite::params![sack_id, orgnr, email],
        ).map_err(|e| e.to_string())?;
        if changed > 0 {
            Ok(AddContactEmailResult::Extra)
        } else {
            Ok(AddContactEmailResult::Exists)
        }
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn remove_bolag_from_sack(app: AppHandle, sack_id: i64, orgnr: String) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "DELETE FROM sackar_bolag WHERE sack_id = ?1 AND orgnr = ?2",
            rusqlite::params![sack_id, orgnr],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

// ---- CRM (het/kall/återkomst) ----
// Lagras lokalt i mailutskick.db (inte i den nedladdade bolagsdatabasen),
// kopplat enbart via orgnr — överlever databas-uppdateringar precis som
// brevsäckarna. En status i taget per bolag (ersätter varandra).

#[derive(Serialize, Clone)]
struct CrmBolag {
    orgnr: String,
    orgnamn: String,
    status: String,
    notis: String,
    aterkom_datum: Option<String>,
    uppdaterad: String,
}

#[tauri::command]
async fn list_crm_bolag(app: AppHandle) -> Result<Vec<CrmBolag>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT orgnr, orgnamn, status, notis, aterkom_datum, uppdaterad
            FROM crm_bolag
            ORDER BY uppdaterad DESC
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([], |row| Ok(CrmBolag {
            orgnr: row.get(0)?,
            orgnamn: row.get(1)?,
            status: row.get(2)?,
            notis: row.get(3)?,
            aterkom_datum: row.get(4)?,
            uppdaterad: row.get(5)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_crm_status(
    app: AppHandle,
    orgnr: String,
    orgnamn: String,
    status: String,
    notis: String,
    aterkom_datum: Option<String>,
) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "INSERT INTO crm_bolag (orgnr, orgnamn, status, notis, aterkom_datum, uppdaterad)
             VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))
             ON CONFLICT(orgnr) DO UPDATE SET
                orgnamn = excluded.orgnamn,
                status = excluded.status,
                notis = excluded.notis,
                aterkom_datum = excluded.aterkom_datum,
                uppdaterad = datetime('now')",
            rusqlite::params![orgnr, orgnamn, status, notis, aterkom_datum],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn remove_crm_bolag(app: AppHandle, orgnr: String) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("DELETE FROM crm_bolag WHERE orgnr = ?1", [orgnr])
            .map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

// Räknar "återkomst senare"-poster vars datum har passerat (<= idag) —
// används för badgen vid appstart. SQLite date()-jämförelse funkar direkt
// på ISO-datumsträngar (YYYY-MM-DD).
#[tauri::command]
async fn count_crm_forfallna(app: AppHandle) -> Result<i64, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM crm_bolag
             WHERE status = 'aterkom' AND aterkom_datum IS NOT NULL AND date(aterkom_datum) <= date('now')",
            [], |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        Ok(count)
    }).await.map_err(|e| e.to_string())?
}

// Samma urval som count_crm_forfallna men med full data — används för
// startup-notisen som listar VILKA bolag som är förfallna, inte bara antal.
#[tauri::command]
async fn list_crm_forfallna(app: AppHandle) -> Result<Vec<CrmBolag>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT orgnr, orgnamn, status, notis, aterkom_datum, uppdaterad
            FROM crm_bolag
            WHERE status = 'aterkom' AND aterkom_datum IS NOT NULL AND date(aterkom_datum) <= date('now')
            ORDER BY aterkom_datum ASC
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([], |row| Ok(CrmBolag {
            orgnr: row.get(0)?,
            orgnamn: row.get(1)?,
            status: row.get(2)?,
            notis: row.get(3)?,
            aterkom_datum: row.get(4)?,
            uppdaterad: row.get(5)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

// ---- CRM — egna tillagda telefonnummer/mejladresser ----
// Separat från det scrapade bolag.telefon/bolag.email (read-only, byts ut
// vid varje download_db). Flera per bolag tillåts (t.ex. en växel + en
// direktlinje), till skillnad från crm_bolag som har en status i taget.

#[derive(Serialize, Clone)]
struct CrmKontakt {
    id: i64,
    orgnr: String,
    typ: String,
    varde: String,
}

#[tauri::command]
async fn list_crm_kontakter(app: AppHandle, orgnr: String) -> Result<Vec<CrmKontakt>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare(
            "SELECT id, orgnr, typ, varde FROM crm_kontakt WHERE orgnr = ?1 ORDER BY id"
        ).map_err(|e| e.to_string())?;
        let result = stmt.query_map([orgnr], |row| Ok(CrmKontakt {
            id: row.get(0)?,
            orgnr: row.get(1)?,
            typ: row.get(2)?,
            varde: row.get(3)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn add_crm_kontakt(app: AppHandle, orgnr: String, typ: String, varde: String) -> Result<i64, String> {
    if typ != "telefon" && typ != "email" {
        return Err("Ogiltig typ".to_string());
    }
    let varde = varde.trim().to_string();
    if varde.is_empty() {
        return Err("Värdet får inte vara tomt".to_string());
    }
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "INSERT INTO crm_kontakt (orgnr, typ, varde) VALUES (?1, ?2, ?3)",
            rusqlite::params![orgnr, typ, varde],
        ).map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn remove_crm_kontakt(app: AppHandle, id: i64) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("DELETE FROM crm_kontakt WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct Template {
    id: i64,
    namn: String,
    amne: String,
    brodtext: String,
    content_type: String,
    skapad: String,
}

#[tauri::command]
async fn list_templates(app: AppHandle) -> Result<Vec<Template>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT id, namn, amne, brodtext, content_type, skapad FROM templates ORDER BY skapad DESC
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([], |row| Ok(Template {
            id: row.get(0)?,
            namn: row.get(1)?,
            amne: row.get(2)?,
            brodtext: row.get(3)?,
            content_type: row.get(4)?,
            skapad: row.get(5)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_template(app: AppHandle, namn: String, amne: String, brodtext: String, content_type: String) -> Result<i64, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "INSERT INTO templates (namn, amne, brodtext, content_type) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![namn, amne, brodtext, content_type],
        ).map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn update_template(app: AppHandle, id: i64, namn: String, amne: String, brodtext: String, content_type: String) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "UPDATE templates SET namn = ?1, amne = ?2, brodtext = ?3, content_type = ?4 WHERE id = ?5",
            rusqlite::params![namn, amne, brodtext, content_type, id],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_template(app: AppHandle, id: i64) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("DELETE FROM templates WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct Utskick {
    id: i64,
    sack_id: i64,
    sack_namn: String,
    template_id: i64,
    template_namn: String,
    skapad: String,
    status: String,
    fordrojning_sek: i64,
}

#[tauri::command]
async fn list_utskick(app: AppHandle) -> Result<Vec<Utskick>, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let mut stmt = conn.prepare("
            SELECT u.id, u.sack_id, s.namn, u.template_id, t.namn, u.skapad, u.status, u.fordrojning_sek
            FROM utskick u
            JOIN sackar s ON s.id = u.sack_id
            JOIN templates t ON t.id = u.template_id
            ORDER BY u.skapad DESC
        ").map_err(|e| e.to_string())?;
        let result = stmt.query_map([], |row| Ok(Utskick {
            id: row.get(0)?,
            sack_id: row.get(1)?,
            sack_namn: row.get(2)?,
            template_id: row.get(3)?,
            template_namn: row.get(4)?,
            skapad: row.get(5)?,
            status: row.get(6)?,
            fordrojning_sek: row.get(7)?,
        })).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_utskick(app: AppHandle, sack_id: i64, template_id: i64, fordrojning_sek: i64) -> Result<i64, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute(
            "INSERT INTO utskick (sack_id, template_id, fordrojning_sek) VALUES (?1, ?2, ?3)",
            rusqlite::params![sack_id, template_id, fordrojning_sek],
        ).map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct UtskickInfo {
    total: i64,
    reklamsparrade: i64,
    skickade: i64,
    fordrojning_sek: i64,
}

#[tauri::command]
async fn get_utskick_info(app: AppHandle, utskick_id: i64) -> Result<UtskickInfo, String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        let fordrojning_sek: i64 = conn.query_row(
            "SELECT fordrojning_sek FROM utskick WHERE id = ?1",
            [utskick_id], |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sackar_bolag sb JOIN utskick u ON u.sack_id = sb.sack_id WHERE u.id = ?1 AND sb.email != ''",
            [utskick_id], |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        let reklamsparrade: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sackar_bolag sb JOIN utskick u ON u.sack_id = sb.sack_id WHERE u.id = ?1 AND sb.email != '' AND sb.reklamsparr = '2'",
            [utskick_id], |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        let skickade: i64 = conn.query_row(
            "SELECT COUNT(*) FROM utskick_logg WHERE utskick_id = ?1",
            [utskick_id], |row| row.get(0),
        ).map_err(|e| e.to_string())?;
        Ok(UtskickInfo { total, reklamsparrade, skickade, fordrojning_sek })
    }).await.map_err(|e| e.to_string())?
}

// Hämtar, per bolag i en säck, hur många ytterligare scrapade kontakt-
// mail (kontakter-tabellen i stora bolagsdatabasen, kategori person/
// mailbox) som skulle kunna skickas till utöver huvudmailet + redan
// manuellt tillagda extra-mottagare (sackar_bolag_extra_email). Används
// dels för förhandsvisning (PostaOverlay-checkboxen "inkludera scrapade
// mail"), dels som delad logik med den faktiska sändningen i post_utskick
// (samma dedupe-regler på båda ställena, annars kan förhandsvisat antal
// och faktiskt skickat antal divergera).
fn scraped_candidates_for_bolag(
    db_conn: &rusqlite::Connection,
    orgnr: &str,
    already_seen_lower: &std::collections::HashSet<String>,
    max_per_bolag: i64,
) -> Result<Vec<String>, String> {
    let mut stmt = db_conn.prepare(
        "SELECT email FROM kontakter \
         WHERE replace(orgnr, '-', '') = replace(?1, '-', '') \
         AND kategori IN ('person', 'mailbox') \
         AND email IS NOT NULL AND email != '' \
         ORDER BY (kategori = 'person') DESC"
    ).map_err(|e| e.to_string())?;
    let candidates: Vec<String> = stmt.query_map([orgnr], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
    let mut seen = already_seen_lower.clone();
    let mut result = Vec::new();
    for c in candidates {
        if result.len() as i64 >= max_per_bolag { break; }
        let key = c.to_lowercase();
        if seen.contains(&key) { continue; }
        seen.insert(key);
        result.push(c);
    }
    Ok(result)
}

#[derive(Serialize)]
struct ScrapePreview {
    bolag_count: i64,
    email_count: i64,
}

#[tauri::command]
async fn preview_scraped_emails(app: AppHandle, db_path: String, sack_id: i64, max_per_bolag: i64) -> Result<ScrapePreview, String> {
    let mail_path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let mail_conn = open_mail_db(&mail_path)?;
        let mut stmt = mail_conn.prepare(
            "SELECT orgnr, email FROM sackar_bolag WHERE sack_id = ?1 AND email != ''"
        ).map_err(|e| e.to_string())?;
        let bolag: Vec<(String, String)> = stmt.query_map([sack_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok()).collect();

        let mut extra_stmt = mail_conn.prepare(
            "SELECT orgnr, email FROM sackar_bolag_extra_email WHERE sack_id = ?1"
        ).map_err(|e| e.to_string())?;
        let extras: Vec<(String, String)> = extra_stmt.query_map([sack_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok()).collect();
        let mut extra_map: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();
        for (o, e) in extras {
            extra_map.entry(o).or_default().insert(e.to_lowercase());
        }

        let db_conn = rusqlite::Connection::open(&db_path).map_err(|e| e.to_string())?;
        let mut bolag_count = 0i64;
        let mut email_count = 0i64;
        for (orgnr, primary_email) in &bolag {
            let mut seen = extra_map.get(orgnr).cloned().unwrap_or_default();
            seen.insert(primary_email.to_lowercase());
            let found = scraped_candidates_for_bolag(&db_conn, orgnr, &seen, max_per_bolag)?;
            if !found.is_empty() {
                bolag_count += 1;
                email_count += found.len() as i64;
            }
        }
        Ok(ScrapePreview { bolag_count, email_count })
    }).await.map_err(|e| e.to_string())?
}

struct CancelSet(std::sync::Mutex<std::collections::HashSet<i64>>);

#[derive(Clone, Serialize)]
struct UtskickProgress {
    utskick_id: i64,
    sent: usize,
    total: usize,
    current_orgnamn: String,
}

#[tauri::command]
async fn cancel_utskick(
    cancel_set: tauri::State<'_, CancelSet>,
    utskick_id: i64,
) -> Result<(), String> {
    cancel_set.0.lock().unwrap().insert(utskick_id);
    Ok(())
}

#[derive(Serialize)]
struct PostUtskickResult {
    sent: usize,
    scraped_sent: usize,
}

#[tauri::command]
async fn post_utskick(
    app: AppHandle,
    cancel_set: tauri::State<'_, CancelSet>,
    utskick_id: i64,
    hoppa_over_reklamsparr: bool,
    inkludera_scrapade: bool,
    max_scrapade_per_bolag: i64,
    db_path: String,
    host: String,
    port: u16,
    encryption: String,
    username: String,
    password: String,
    from_name: String,
    from_email: String,
    reply_to: String,
) -> Result<PostUtskickResult, String> {
    let path = get_mail_db_path(&app)?;

    let (bolag, sack_id, fordrojning_sek, amne, brodtext, content_type) = tokio::task::spawn_blocking({
        let path = path.clone();
        move || {
            let conn = open_mail_db(&path)?;
            let (fordrojning_sek, template_id, sack_id): (i64, i64, i64) = conn.query_row(
                "SELECT fordrojning_sek, template_id, sack_id FROM utskick WHERE id = ?1",
                [utskick_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).map_err(|e| e.to_string())?;
            let (amne, brodtext, content_type): (String, String, String) = conn.query_row(
                "SELECT amne, brodtext, content_type FROM templates WHERE id = ?1",
                [template_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).map_err(|e| e.to_string())?;
            let mut stmt = conn.prepare("
                SELECT sb.orgnr, sb.orgnamn, sb.email, sb.reklamsparr
                FROM sackar_bolag sb
                WHERE sb.sack_id = ?1 AND sb.email != ''
                AND NOT EXISTS (
                    SELECT 1 FROM utskick_logg ul WHERE ul.utskick_id = ?2 AND ul.orgnr = sb.orgnr
                )
                ORDER BY sb.orgnamn
            ").map_err(|e| e.to_string())?;
            let bolag: Vec<(String, String, String, String)> = stmt.query_map(
                rusqlite::params![sack_id, utskick_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, String>(3).unwrap_or_default())),
            ).map_err(|e| e.to_string())?
            .filter_map(|r| r.ok()).collect();
            Ok::<_, String>((bolag, sack_id, fordrojning_sek, amne, brodtext, content_type))
        }
    }).await.map_err(|e| e.to_string())??;

    let bolag: Vec<_> = bolag.into_iter().filter(|(_, _, _, reklamsparr)| {
        !hoppa_over_reklamsparr || reklamsparr != "2"
    }).collect();
    let total = bolag.len();
    let mut scraped_sent: usize = 0;

    let creds = Credentials::new(username.clone(), password.clone());
    let mailer: AsyncSmtpTransport<Tokio1Executor> = match encryption.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&host)
            .map_err(|e| e.to_string())?.port(port).credentials(creds).build(),
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
            .port(port).credentials(creds).build(),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|e| e.to_string())?.port(port).credentials(creds).build(),
    };

    let from_mailbox: Mailbox = format!("{} <{}>", from_name, from_email)
        .parse()
        .map_err(|e| format!("Ogiltig avsändaradress: {e}"))?;
    let reply_to_mailbox: Option<Mailbox> = if !reply_to.is_empty() {
        Some(reply_to.parse().map_err(|e| format!("Ogiltig reply-to: {e}"))?)
    } else {
        None
    };

    for (i, (orgnr, orgnamn, email, _)) in bolag.iter().enumerate() {
        if cancel_set.0.lock().unwrap().remove(&utskick_id) {
            app.emit("utskick-avbruten", utskick_id).ok();
            return Ok(PostUtskickResult { sent: i, scraped_sent });
        }

        let email = sanitize_email(email);
        let fill = |s: &str| s
            .replace("{{orgnamn}}", orgnamn)
            .replace("{{orgnr}}", orgnr)
            .replace("{{email}}", &email);

        let to_mailbox: Mailbox = match email.parse() {
            Ok(m) => m,
            Err(e) => {
                app.emit("utskick-fel", format!("Hoppar över {orgnamn}: ogiltig e-post ({email}): {e}")).ok();
                continue;
            }
        };
        let mut builder = Message::builder()
            .from(from_mailbox.clone())
            .to(to_mailbox);
        if let Some(ref rt) = reply_to_mailbox {
            builder = builder.reply_to(rt.clone());
        }
        let msg = match builder
            .subject(fill(&amne))
            .header(if content_type == "html" { ContentType::TEXT_HTML } else { ContentType::TEXT_PLAIN })
            .body(fill(&brodtext))
        {
            Ok(m) => m,
            Err(e) => {
                app.emit("utskick-fel", format!("Hoppar över {orgnamn}: kunde inte bygga mail: {e}")).ok();
                continue;
            }
        };
        if let Err(e) = mailer.send(msg).await {
            app.emit("utskick-fel", format!("Kunde inte skicka till {orgnamn} ({email}): {e}")).ok();
            continue;
        }

        // Extra mottagare för samma bolag: dels manuellt tillagda
        // (sackar_bolag_extra_email, en kontakt i taget via KontakterPanel),
        // dels — om inkludera_scrapade är ikryssat — ytterligare scrapade
        // kontaktmail (kontakter-tabellen i dbPath) upp till
        // max_scrapade_per_bolag st, deduplicerat mot huvudmailet och de
        // manuella extra-mottagarna. Alla får samma mail skickat separat,
        // men bolaget loggas bara en gång i utskick_logg (huvudmailet
        // räknas som "bolaget klart").
        let orgnr_extra = orgnr.clone();
        let orgnr_scrape = orgnr.clone();
        let path_extra = path.clone();
        let db_path_c = db_path.clone();
        let primary_email_lower = email.to_lowercase();
        let manual_extra_emails: Vec<String> = tokio::task::spawn_blocking(move || {
            let conn = open_mail_db(&path_extra)?;
            let mut stmt = conn.prepare(
                "SELECT email FROM sackar_bolag_extra_email WHERE sack_id = ?1 AND orgnr = ?2"
            ).map_err(|e| e.to_string())?;
            let emails: Vec<String> = stmt.query_map(
                rusqlite::params![sack_id, orgnr_extra],
                |row| row.get(0),
            ).map_err(|e| e.to_string())?
            .filter_map(|r| r.ok()).collect();
            Ok::<_, String>(emails)
        }).await.map_err(|e| e.to_string())??;

        let scraped_emails: Vec<String> = if inkludera_scrapade {
            let mut seen: std::collections::HashSet<String> = manual_extra_emails.iter().map(|e| e.to_lowercase()).collect();
            seen.insert(primary_email_lower);
            tokio::task::spawn_blocking(move || {
                let db_conn = rusqlite::Connection::open(&db_path_c).map_err(|e| e.to_string())?;
                scraped_candidates_for_bolag(&db_conn, &orgnr_scrape, &seen, max_scrapade_per_bolag)
            }).await.map_err(|e| e.to_string())??
        } else {
            Vec::new()
        };
        scraped_sent += scraped_emails.len();

        let extra_emails: Vec<String> = manual_extra_emails.into_iter().chain(scraped_emails).collect();

        for extra_email in extra_emails {
            let extra_email = sanitize_email(&extra_email);
            let extra_to_mailbox: Mailbox = match extra_email.parse() {
                Ok(m) => m,
                Err(e) => {
                    app.emit("utskick-fel", format!("Hoppar över extra mottagare för {orgnamn}: ogiltig e-post ({extra_email}): {e}")).ok();
                    continue;
                }
            };
            let mut extra_builder = Message::builder()
                .from(from_mailbox.clone())
                .to(extra_to_mailbox);
            if let Some(ref rt) = reply_to_mailbox {
                extra_builder = extra_builder.reply_to(rt.clone());
            }
            let extra_msg = match extra_builder
                .subject(fill(&amne))
                .header(if content_type == "html" { ContentType::TEXT_HTML } else { ContentType::TEXT_PLAIN })
                .body(fill(&brodtext))
            {
                Ok(m) => m,
                Err(e) => {
                    app.emit("utskick-fel", format!("Hoppar över extra mottagare för {orgnamn}: kunde inte bygga mail: {e}")).ok();
                    continue;
                }
            };
            if let Err(e) = mailer.send(extra_msg).await {
                app.emit("utskick-fel", format!("Kunde inte skicka till extra mottagare för {orgnamn} ({extra_email}): {e}")).ok();
            }
        }

        let orgnr_c = orgnr.clone();
        let path_c = path.clone();
        tokio::task::spawn_blocking(move || {
            let conn = open_mail_db(&path_c)?;
            conn.execute(
                "INSERT OR IGNORE INTO utskick_logg (utskick_id, orgnr) VALUES (?1, ?2)",
                rusqlite::params![utskick_id, orgnr_c],
            ).map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        }).await.map_err(|e| e.to_string())??;

        app.emit("utskick-progress", UtskickProgress {
            utskick_id,
            sent: i + 1,
            total,
            current_orgnamn: orgnamn.clone(),
        }).ok();

        if i + 1 < total {
            tokio::time::sleep(tokio::time::Duration::from_secs(fordrojning_sek as u64)).await;
        }
    }

    let path_c = path.clone();
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path_c)?;
        conn.execute("UPDATE utskick SET status = 'skickat' WHERE id = ?1", [utskick_id])
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(())
    }).await.map_err(|e| e.to_string())??;

    Ok(PostUtskickResult { sent: total, scraped_sent })
}

#[tauri::command]
async fn delete_utskick(app: AppHandle, id: i64) -> Result<(), String> {
    let path = get_mail_db_path(&app)?;
    tokio::task::spawn_blocking(move || {
        let conn = open_mail_db(&path)?;
        conn.execute("DELETE FROM utskick WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_claude_models(_api_key: String) -> Result<Vec<serde_json::Value>, String> {
    let resp = reqwest::Client::new()
        .get(format!("{}/v1/models", AI_PROXY_URL))
        .header("x-app-secret", AI_PROXY_SECRET)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Claude-fel {}: {}", status, body));
    }
    let data: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(data["data"].as_array().cloned().unwrap_or_default())
}

#[tauri::command]
async fn query_claude(_api_key: String, _model: String, prompt: String) -> Result<String, String> {
    let resp = reqwest::Client::new()
        .post(format!("{}/v1/messages", AI_PROXY_URL))
        .header("x-app-secret", AI_PROXY_SECRET)
        .json(&serde_json::json!({
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": prompt}],
        }))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Claude-fel {}: {}", status, body));
    }

    let data: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(data["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string())
}

#[tauri::command]
async fn report_ai_calls(server_url: String, api_key: String, count: u32) -> Result<(), String> {
    if count == 0 || server_url.is_empty() || api_key.is_empty() {
        return Ok(());
    }
    let resp = reqwest::Client::new()
        .post(format!("{}/api/ai-call", server_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&serde_json::json!({ "count": count }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Serverfel: {}", resp.status()));
    }
    Ok(())
}

#[tauri::command]
async fn send_utskick_test(
    host: String,
    port: u16,
    encryption: String,
    username: String,
    password: String,
    from_name: String,
    from_email: String,
    reply_to: String,
    to_email: String,
    amne: String,
    brodtext: String,
    content_type: String,
) -> Result<(), String> {
    let fill = |s: String| -> String {
        s.replace("{{orgnamn}}", "Exempelföretag AB")
         .replace("{{orgnr}}", "556123-4567")
         .replace("{{postort}}", "Stockholm")
         .replace("{{gatuadress}}", "Exempelgatan 1")
         .replace("{{email}}", &to_email)
    };
    let mut builder = Message::builder()
        .from(format!("{} <{}>", from_name, from_email).parse().map_err(|e| format!("Ogiltig avsändaradress: {e}"))?)
        .to(to_email.parse().map_err(|e| format!("Ogiltig mottagaradress: {e}"))?);
    if !reply_to.is_empty() {
        builder = builder.reply_to(reply_to.parse().map_err(|e| format!("Ogiltig reply-to: {e}"))?);
    }
    let email = builder
        .subject(fill(amne))
        .header(if content_type == "html" { ContentType::TEXT_HTML } else { ContentType::TEXT_PLAIN })
        .body(fill(brodtext))
        .map_err(|e| e.to_string())?;
    let creds = Credentials::new(username, password);
    let mailer: AsyncSmtpTransport<Tokio1Executor> = match encryption.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&host)
            .map_err(|e| e.to_string())?.port(port).credentials(creds).build(),
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
            .port(port).credentials(creds).build(),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|e| e.to_string())?.port(port).credentials(creds).build(),
    };
    mailer.send(email).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[tauri::command]
async fn send_test_email(
    host: String,
    port: u16,
    encryption: String, // "starttls" | "tls" | "none"
    username: String,
    password: String,
    from_name: String,
    from_email: String,
    to_email: String,
) -> Result<(), String> {
    let email = Message::builder()
        .from(format!("{} <{}>", from_name, from_email).parse().map_err(|e| format!("Ogiltig avsändaradress: {e}"))?)
        .to(to_email.parse().map_err(|e| format!("Ogiltig mottagaradress: {e}"))?)
        .subject("Testmail från Företagsdatabasen")
        .header(ContentType::TEXT_PLAIN)
        .body("Det här är ett testmail. SMTP-konfigurationen fungerar.".to_string())
        .map_err(|e| e.to_string())?;

    let creds = Credentials::new(username, password);

    let mailer: AsyncSmtpTransport<Tokio1Executor> = match encryption.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&host)
            .map_err(|e| e.to_string())?
            .port(port)
            .credentials(creds)
            .build(),
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
            .port(port)
            .credentials(creds)
            .build(),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|e| e.to_string())?
            .port(port)
            .credentials(creds)
            .build(),
    };

    mailer.send(email).await.map_err(|e| e.to_string())?;
    Ok(())
}

// ---- Messages & Questions ----

#[derive(Serialize, Deserialize)]
struct QuestionItem {
    id: i64,
    body: String,
}

#[derive(Serialize, Deserialize)]
struct QuestionsResult {
    can_message: bool,
    questions: Vec<QuestionItem>,
}

#[tauri::command]
async fn fetch_questions(server_url: String, api_key: String) -> Result<QuestionsResult, String> {
    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/api/questions", server_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Serverfel: {}", resp.status()));
    }
    resp.json::<QuestionsResult>().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_question(server_url: String, api_key: String, question_id: i64, body: String) -> Result<(), String> {
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/questions/{}/respond", server_url, question_id))
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&serde_json::json!({ "body": body }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Serverfel: {}", resp.status()));
    }
    Ok(())
}

#[tauri::command]
async fn send_message(server_url: String, api_key: String, body: String) -> Result<(), String> {
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/messages", server_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&serde_json::json!({ "body": body }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    match resp.status() {
        reqwest::StatusCode::FORBIDDEN => Err("Meddelandegräns nådd".to_string()),
        s if !s.is_success() => Err(format!("Serverfel: {}", s)),
        _ => Ok(()),
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .manage(CancelSet(std::sync::Mutex::new(std::collections::HashSet::new())))
        .setup(|app| {
            use tauri::Manager;
            let version = app.package_info().version.to_string();
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title(&format!("FDB-Desktop v{}", version));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            verify_license,
            get_db_stats,
            check_manifest,
            download_db,
            query_db,
            get_schema,
            get_sni_synonyms,
            get_ai_explanations,
            save_file,
            save_file_binary,
            get_os,
            query_claude,
            report_ai_calls,
            list_claude_models,
            quit,
            send_test_email,
            send_utskick_test,
            list_sackar,
            create_sack,
            delete_sack,
            list_sack_bolag,
            add_bolag_to_sack,
            add_contact_email_to_sack,
            remove_bolag_from_sack,
            list_crm_bolag,
            set_crm_status,
            remove_crm_bolag,
            count_crm_forfallna,
            list_crm_forfallna,
            list_crm_kontakter,
            add_crm_kontakt,
            remove_crm_kontakt,
            list_templates,
            create_template,
            update_template,
            delete_template,
            list_utskick,
            create_utskick,
            delete_utskick,
            get_utskick_info,
            preview_scraped_emails,
            cancel_utskick,
            post_utskick,
            fetch_questions,
            respond_question,
            send_message,
            file_exists
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
