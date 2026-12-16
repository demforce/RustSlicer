//! Explicit, user-initiated printer requests. No discovery, redirects, cookies
//! or authentication persisted in process presets.
use serde_json::{Value, json};
use std::time::Duration;
use ureq::{
    Agent,
    http::{Request, Uri},
};
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Host {
    #[default]
    Moonraker,
    OctoPrint,
    PrusaLink,
}
#[derive(Clone, Default)]
pub struct Connection {
    pub host: Host,
    pub base: String,
    pub key: String,
}
#[derive(Clone, Debug)]
pub enum Action {
    Status,
    Pause,
    Resume,
    Cancel,
    Upload { name: String, data: Vec<u8> },
    Start(String),
}
fn file(name: &str) -> Result<&str, String> {
    if name.len() > 120
        || name.starts_with('.')
        || !name.ends_with(".gcode")
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Usa un nome .gcode semplice, senza spazi o cartelle".into());
    }
    Ok(name)
}
impl Connection {
    fn request(
        &self,
        method: &str,
        path: &str,
        content: &str,
        body: Vec<u8>,
    ) -> Result<Value, String> {
        let base = self.base.trim_end_matches('/');
        let uri = base.parse::<Uri>().map_err(|_| "URL non valido")?;
        if !matches!(uri.scheme_str(), Some("http" | "https"))
            || uri.host().is_none()
            || uri.path() != "/"
            || uri.query().is_some()
            || base.contains(['@', '#'])
        {
            return Err("Indica solo http(s)://host:porta".into());
        }
        #[allow(deprecated)] // Use the portable ring provider on both GNU targets.
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(rustls::crypto::ring::default_provider().into())
            .build();
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        let mut req = Request::builder()
            .method(method)
            .uri(format!("{base}{path}"))
            .header("Accept", "application/json");
        if !self.key.is_empty() {
            req = req.header("X-Api-Key", &self.key)
        }
        if !content.is_empty() {
            req = req.header("Content-Type", content)
        }
        if self.host == Host::PrusaLink && method == "PUT" && path.starts_with("/api/v1/files/") {
            req = req
                .header("Print-After-Upload", "?0")
                .header("Overwrite", "?0")
        }
        let req = req
            .body(body)
            .map_err(|_| "Richiesta o intestazioni non valide")?;
        let mut response = agent.run(req).map_err(|e| match e {
            ureq::Error::StatusCode(c) => format!("HTTP {c}"),
            _ => "Connessione non riuscita, verifica URL e certificato".to_string(),
        })?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let data = response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_to_vec()
            .map_err(|_| "Risposta non valida")?;
        if data.is_empty() {
            return Ok(json!({"ok":true}));
        }
        let v: Value = serde_json::from_slice(&data).map_err(|_| "Risposta diversa da JSON")?;
        if v.get("error").is_some() {
            return Err("Il server ha rifiutato la richiesta".into());
        }
        Ok(v)
    }
    pub fn execute(&self, action: Action) -> Result<Value, String> {
        use Action::*;
        use Host::*;
        let call = |method: &str, path: &str| self.request(method, path, "", vec![]);
        let json_call = |value: Value| {
            self.request(
                "POST",
                "/api/job",
                "application/json",
                value.to_string().into_bytes(),
            )
        };
        match action {
            Status => call(
                "GET",
                match self.host {
                    Moonraker => "/printer/objects/query?print_stats&extruder&heater_bed",
                    OctoPrint => "/api/job",
                    PrusaLink => "/api/v1/status",
                },
            ),
            Upload { name, data } => {
                let name = file(&name)?;
                if data.is_empty()
                    || data.len() > 64 * 1024 * 1024
                    || data.contains(&0)
                    || [
                        "ORCA RUST PROCESS",
                        "ORCA_RUST_A1_MODEL_BEGIN",
                        "Orca Rust A1 experimental",
                        "SIMULATION ONLY",
                    ]
                    .iter()
                    .any(|id| data.windows(id.len()).any(|w| w == id.as_bytes()))
                    || name.ends_with(".simulation.gcode")
                    || name.ends_with(".experimental.gcode")
                {
                    return Err("Usa solo file macchina esterni già verificati".into());
                }
                if self.host == PrusaLink {
                    return self.request(
                        "PUT",
                        &format!("/api/v1/files/usb/{name}"),
                        "text/x.gcode",
                        data,
                    );
                }
                let boundary = "OrcaRustForm548120";
                if data
                    .windows(boundary.len())
                    .any(|v| v == boundary.as_bytes())
                {
                    return Err("Contenuto multipart ambiguo".into());
                }
                let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
                body.extend(data);
                body.extend(format!("\r\n--{boundary}--\r\n").bytes());
                self.request(
                    "POST",
                    if self.host == Moonraker {
                        "/server/files/upload"
                    } else {
                        "/api/files/local"
                    },
                    &format!("multipart/form-data; boundary={boundary}"),
                    body,
                )
            }
            Start(name) => {
                let name = file(&name)?;
                match self.host {
                    Moonraker => call("POST", &format!("/printer/print/start?filename={name}")),
                    OctoPrint => self.request(
                        "POST",
                        &format!("/api/files/local/{name}"),
                        "application/json",
                        br#"{"command":"select","print":true}"#.to_vec(),
                    ),
                    PrusaLink => call("POST", &format!("/api/v1/files/usb/{name}")),
                }
            }
            Pause | Resume | Cancel => {
                let op = match action {
                    Pause => "pause",
                    Resume => "resume",
                    _ => "cancel",
                };
                match self.host {
                    Moonraker => call("POST", &format!("/printer/print/{op}")),
                    OctoPrint => json_call(if op == "cancel" {
                        json!({"command":"cancel"})
                    } else {
                        json!({"command":"pause","action":op})
                    }),
                    PrusaLink => {
                        let job = call("GET", "/api/v1/job")?;
                        let id = job["id"].as_u64().ok_or("ID lavoro PrusaLink assente")?;
                        if op == "cancel" {
                            call("DELETE", &format!("/api/v1/job/{id}"))
                        } else {
                            call("PUT", &format!("/api/v1/job/{id}/{op}"))
                        }
                    }
                }
            }
        }
    }
}
