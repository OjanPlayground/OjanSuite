//! Uploads to Google Play (internal track) and App Store Connect (TestFlight).
//! Called only after the user confirms one specific file in the UI.

use regex::Regex;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct PlayEndpoints<'a> {
    pub api: &'a str,
    pub token: &'a str,
}

/// The token URL is fixed, never taken from the JSON file, so a tampered file
/// cannot send the signed assertion elsewhere.
pub const PLAY: PlayEndpoints<'static> = PlayEndpoints {
    api: "https://androidpublisher.googleapis.com",
    token: "https://oauth2.googleapis.com/token",
};

const ALTOOL_TIMEOUT: Duration = Duration::from_secs(60 * 60);

fn matches(re: &str, s: &str) -> bool {
    Regex::new(re).unwrap().is_match(s)
}

pub fn valid_package(p: &str) -> bool {
    matches(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$", p)
}

/// Validates a service-account JSON and returns its e-mail.
pub fn play_account(sa_json: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(sa_json).map_err(|_| "File bukan JSON service account.")?;
    let email = v["client_email"].as_str().filter(|_| v["type"] == "service_account");
    match (email, v["private_key"].as_str()) {
        (Some(e), Some(k)) if k.contains("PRIVATE KEY") => Ok(e.to_string()),
        _ => Err("JSON tidak berisi service account Google (client_email/private_key).".into()),
    }
}

pub fn validate_asc(key_id: &str, issuer: &str, p8: &str) -> Result<(), String> {
    if !matches(r"^[A-Z0-9]{8,16}$", key_id) {
        return Err("Key ID tidak valid (contoh: ABC123DEF4).".into());
    }
    if !matches(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", issuer) {
        return Err("Issuer ID tidak valid (format UUID).".into());
    }
    if !p8.contains("BEGIN PRIVATE KEY") {
        return Err("File bukan kunci .p8 App Store Connect.".into());
    }
    Ok(())
}

fn http_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, r) => {
            let body: Value = r.into_json().unwrap_or(Value::Null);
            let msg = body["error"]["message"].as_str().or(body["error_description"].as_str()).unwrap_or("tanpa pesan");
            format!("Play API {code}: {msg}")
        }
        e => format!("Koneksi ke Play API gagal: {e}"),
    }
}

fn json_of(r: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    r.map_err(http_err)?.into_json().map_err(|e| format!("Respons Play API tidak valid: {e}"))
}

fn play_token(agent: &ureq::Agent, ep: &PlayEndpoints, sa_json: &str) -> Result<String, String> {
    let sa: Value = serde_json::from_str(sa_json).map_err(|e| e.to_string())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let claims = json!({
        "iss": sa["client_email"],
        "scope": "https://www.googleapis.com/auth/androidpublisher",
        "aud": ep.token,
        "iat": now,
        "exp": now + 3600,
    });
    let key = jsonwebtoken::EncodingKey::from_rsa_pem(sa["private_key"].as_str().unwrap_or("").as_bytes())
        .map_err(|e| format!("Private key service account tidak valid: {e}"))?;
    let jwt = jsonwebtoken::encode(&jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256), &claims, &key).map_err(|e| e.to_string())?;
    let v = json_of(agent.post(ep.token).send_form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &jwt)]))?;
    v["access_token"].as_str().map(str::to_string).ok_or_else(|| "Token Google tidak diterima.".into())
}

struct Progress<'a, R> {
    inner: R,
    sent: u64,
    total: u64,
    cb: &'a mut dyn FnMut(u64, u64),
}

impl<R: Read> Read for Progress<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sent += n as u64;
        (self.cb)(self.sent, self.total);
        Ok(n)
    }
}

/// edit → upload AAB → internal track → commit. The edit is deleted on failure.
/// Returns the versionCode Google assigned to the bundle.
pub fn play_upload(
    ep: &PlayEndpoints,
    sa_json: &str,
    package: &str,
    aab: &Path,
    status: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String, String> {
    if !valid_package(package) {
        return Err(format!("Package ID tidak valid: {package}"));
    }
    if status != "completed" && status != "draft" {
        return Err("Status rilis tidak dikenal.".into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(600))
        .timeout_write(Duration::from_secs(600))
        .build();
    let auth = format!("Bearer {}", play_token(&agent, ep, sa_json)?);
    let base = format!("{}/androidpublisher/v3/applications/{package}", ep.api);
    let edit = json_of(agent.post(&format!("{base}/edits")).set("Authorization", &auth).send_json(json!({})))?;
    let id = edit["id"].as_str().filter(|s| matches(r"^[A-Za-z0-9_-]+$", s)).ok_or("Play API tidak mengembalikan edit ID.")?.to_string();

    let result = (|| {
        let f = File::open(aab).map_err(|e| crate::meta::io_message(&e))?;
        let total = f.metadata().map_err(|e| e.to_string())?.len();
        let body = Progress { inner: f, sent: 0, total, cb: progress };
        let up = json_of(
            agent
                .post(&format!("{}/upload/androidpublisher/v3/applications/{package}/edits/{id}/bundles?uploadType=media", ep.api))
                .set("Authorization", &auth)
                .set("Content-Type", "application/octet-stream")
                .set("Content-Length", &total.to_string())
                .send(body),
        )?;
        let vc = up["versionCode"].as_i64().ok_or("Play API tidak mengembalikan versionCode.")?.to_string();
        json_of(
            agent
                .put(&format!("{base}/edits/{id}/tracks/internal"))
                .set("Authorization", &auth)
                .send_json(json!({ "track": "internal", "releases": [{ "versionCodes": [vc], "status": status }] })),
        )?;
        json_of(agent.post(&format!("{base}/edits/{id}:commit")).set("Authorization", &auth).send_json(json!({})))?;
        Ok(vc)
    })();
    if result.is_err() {
        let _ = agent.delete(&format!("{base}/edits/{id}")).set("Authorization", &auth).call();
    }
    result
}

/// Uploads an IPA with `xcrun altool`. The .p8 key exists on disk (0600, in a
/// 0700 folder) only while altool runs.
pub fn testflight_upload(xcrun: &Path, key_id: &str, issuer: &str, p8: &str, ipa: &Path, tmp_root: &Path) -> Result<String, String> {
    validate_asc(key_id, issuer, p8)?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir: PathBuf = tmp_root.join(format!("asc-{nanos}"));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let run = || {
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let key = dir.join(format!("AuthKey_{key_id}.p8"));
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&key)
            .and_then(|mut f| f.write_all(p8.as_bytes()))
            .map_err(|e| e.to_string())?;
        let mut cmd = Command::new(xcrun);
        cmd.args(["altool", "--upload-package"])
            .arg(ipa)
            .args(["--api-key", key_id, "--api-issuer", issuer, "--p8-file-path"])
            .arg(&key)
            .args(["--output-format", "json"]);
        crate::meta::run_with_timeout(cmd, ALTOOL_TIMEOUT)
    };
    let out = run();
    let _ = fs::remove_dir_all(&dir);
    let out = out?;
    let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    Ok(v["success-message"].as_str().unwrap_or("Upload selesai. Build sedang diproses App Store Connect.").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Minimal HTTP/1.1 mock: logs "METHOD path body_len auth" and answers by path.
    fn mock(fail_upload: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(conn) = conn else { break };
                let log = log2.clone();
                std::thread::spawn(move || {
                    let mut w = conn.try_clone().unwrap();
                    let mut r = BufReader::new(conn);
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let mut parts = line.split_whitespace();
                        let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
                        let (mut len, mut chunked, mut auth) = (0usize, false, String::new());
                        loop {
                            let mut h = String::new();
                            r.read_line(&mut h).unwrap();
                            let h = h.trim_end();
                            if h.is_empty() {
                                break;
                            }
                            let (k, v) = h.split_once(':').unwrap();
                            match k.to_ascii_lowercase().as_str() {
                                "content-length" => len = v.trim().parse().unwrap(),
                                "transfer-encoding" => chunked = v.contains("chunked"),
                                "authorization" => auth = v.trim().to_string(),
                                _ => {}
                            }
                        }
                        let mut body_len = 0;
                        if chunked {
                            loop {
                                let mut sz = String::new();
                                r.read_line(&mut sz).unwrap();
                                let n = usize::from_str_radix(sz.trim(), 16).unwrap();
                                let mut b = vec![0; n + 2];
                                r.read_exact(&mut b).unwrap();
                                body_len += n;
                                if n == 0 {
                                    break;
                                }
                            }
                        } else {
                            let mut b = vec![0; len];
                            r.read_exact(&mut b).unwrap();
                            body_len = len;
                        }
                        log.lock().unwrap().push(format!("{method} {path} {body_len} {auth}"));
                        let (code, body) = if path == "/token" {
                            (200, r#"{"access_token":"tok"}"#)
                        } else if path.contains("/bundles") && fail_upload {
                            (403, r#"{"error":{"message":"Version code 107 has already been used."}}"#)
                        } else if path.contains("/bundles") {
                            (200, r#"{"versionCode":107}"#)
                        } else if path.ends_with("/edits") {
                            (200, r#"{"id":"e1"}"#)
                        } else {
                            (200, "{}")
                        };
                        let _ = write!(w, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                    }
                });
            }
        });
        (base, log)
    }

    fn service_account() -> String {
        let out = Command::new("openssl").args(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"]).output().unwrap();
        let pem = String::from_utf8(out.stdout).unwrap();
        json!({ "type": "service_account", "client_email": "ci@x.iam.gserviceaccount.com", "private_key": pem }).to_string()
    }

    #[test]
    fn play_upload_flow_against_mock() {
        let sa = service_account();
        assert_eq!(play_account(&sa).unwrap(), "ci@x.iam.gserviceaccount.com");
        let (base, log) = mock(false);
        let dir = tempfile::tempdir().unwrap();
        let aab = dir.path().join("a.aab");
        fs::write(&aab, vec![7u8; 300_000]).unwrap();
        let token = format!("{base}/token");
        let mut last = (0, 0);
        let vc = play_upload(&PlayEndpoints { api: &base, token: &token }, &sa, "com.abanggas.customer", &aab, "completed", &mut |s, t| last = (s, t)).unwrap();
        assert_eq!(vc, "107");
        assert_eq!(last, (300_000, 300_000));
        let log = log.lock().unwrap().clone();
        let p = "/androidpublisher/v3/applications/com.abanggas.customer";
        assert!(log[0].starts_with("POST /token"));
        assert_eq!(log[1], format!("POST {p}/edits 2 Bearer tok"));
        assert_eq!(log[2], format!("POST /upload{p}/edits/e1/bundles?uploadType=media 300000 Bearer tok"));
        assert!(log[3].starts_with(&format!("PUT {p}/edits/e1/tracks/internal")));
        assert!(log[4].starts_with(&format!("POST {p}/edits/e1:commit")));
        assert_eq!(log.len(), 5);
    }

    #[test]
    fn play_upload_error_deletes_edit() {
        let sa = service_account();
        let (base, log) = mock(true);
        let dir = tempfile::tempdir().unwrap();
        let aab = dir.path().join("a.aab");
        fs::write(&aab, b"x").unwrap();
        let token = format!("{base}/token");
        let err = play_upload(&PlayEndpoints { api: &base, token: &token }, &sa, "com.a.b", &aab, "draft", &mut |_, _| {}).unwrap_err();
        assert!(err.contains("403") && err.contains("already been used"), "{err}");
        assert!(log.lock().unwrap().last().unwrap().starts_with("DELETE /androidpublisher/v3/applications/com.a.b/edits/e1"));
    }

    #[test]
    fn rejects_bad_input() {
        let ep = PlayEndpoints { api: "http://127.0.0.1:1", token: "http://127.0.0.1:1" };
        assert!(play_upload(&ep, "{}", "com/../evil", Path::new("/x"), "completed", &mut |_, _| {}).unwrap_err().contains("Package"));
        assert!(play_account(r#"{"type":"authorized_user"}"#).is_err());
        assert!(validate_asc("abc", "x", "").is_err());
    }

    /// Fixture: fake xcrun checks the args and the key file, which must be gone afterwards.
    #[test]
    fn testflight_via_fake_xcrun() {
        let dir = tempfile::tempdir().unwrap();
        let seen = dir.path().join("seen.txt");
        let xcrun = dir.path().join("xcrun");
        fs::write(
            &xcrun,
            format!(
                "#!/bin/sh\nkey=\"$9\"\necho \"$@\" > '{s}'\nstat -f '%Lp' \"$key\" >> '{s}'\ncat \"$key\" >> '{s}'\necho '{{\"success-message\":\"No errors uploading\"}}'\n",
                s = seen.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&xcrun, fs::Permissions::from_mode(0o755)).unwrap();
        let ipa = dir.path().join("a.ipa");
        fs::write(&ipa, b"PK").unwrap();
        let tmp = dir.path().join("tmp");
        let p8 = "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----\n";
        let msg = testflight_upload(&xcrun, "ABC123DEF4", "57246542-96fe-1a63-e053-0824d011072a", p8, &ipa, &tmp).unwrap();
        assert_eq!(msg, "No errors uploading");
        let s = fs::read_to_string(&seen).unwrap();
        assert!(s.starts_with(&format!("altool --upload-package {} --api-key ABC123DEF4 --api-issuer 57246542", ipa.display())), "{s}");
        assert!(s.contains("AuthKey_ABC123DEF4.p8 --output-format json"));
        assert!(s.contains("\n600\n-----BEGIN PRIVATE KEY"), "{s}");
        assert_eq!(fs::read_dir(&tmp).unwrap().count(), 0, "key folder removed");

        // Failure path still removes the key.
        fs::write(&xcrun, "#!/bin/sh\necho 'Authentication failed' >&2\nexit 1\n").unwrap();
        let err = testflight_upload(&xcrun, "ABC123DEF4", "57246542-96fe-1a63-e053-0824d011072a", p8, &ipa, &tmp).unwrap_err();
        assert!(err.contains("Authentication failed"));
        assert_eq!(fs::read_dir(&tmp).unwrap().count(), 0);
    }
}
