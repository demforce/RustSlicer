//! Offline print host and extension planning. Only fixed labels and counts may
//! leave this module through the report. The plan itself borrows private data.
use super::Profile;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const HOSTS: &[&str] = &[
    "prusalink",
    "prusaconnect",
    "octoprint",
    "crealityprint",
    "duet",
    "ultimaker",
    "flashair",
    "astrobox",
    "repetier",
    "mks",
    "esp3d",
    "obico",
    "flashforge",
    "simplyprint",
    "elegoolink",
    "3dprinteros",
    "moonraker",
];
pub const AUTH: &[&str] = &["key", "user"];
const OVERRIDES: [&str; 3] = [
    "print_plugin_config_overrides",
    "printer_plugin_config_overrides",
    "filament_plugin_config_overrides",
];
pub fn supports(key: &str) -> bool {
    matches!(
        key,
        "host_type"
            | "bbl_use_printhost"
            | "printer_agent"
            | "print_host"
            | "print_host_webui"
            | "printhost_apikey"
            | "flashforge_serial_number"
            | "printhost_port"
            | "printhost_cafile"
            | "printhost_user"
            | "printhost_password"
            | "printhost_ssl_ignore_revoke"
            | "printhost_authorization_type"
            | "plugins"
            | "post_process"
            | "slicing_pipeline_plugin"
    ) || OVERRIDES.contains(&key)
}
pub fn private(key: &str) -> bool {
    supports(key)
        && !matches!(
            key,
            "host_type"
                | "printhost_authorization_type"
                | "bbl_use_printhost"
                | "printhost_ssl_ignore_revoke"
        )
}

pub struct Host<'a> {
    pub kind: &'static str,
    pub address: &'a str,
    pub web_ui: String,
    pub auth: &'static str,
    pub credentials_present: bool,
    pub destination: Option<&'a str>,
    pub serial: Option<&'a str>,
    pub ca_file: Option<&'a str>,
    pub ignore_revocation: bool,
    pub third_party_bbl: bool,
}

fn nonempty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

impl Profile {
    fn integration_string(&self, key: &str) -> Result<&str, String> {
        let Some(value) = self.0.get(key) else {
            return Ok("");
        };
        let text = match value.as_array().map(Vec::as_slice) {
            Some([]) => Some(""),
            Some([v]) => v.as_str(),
            _ => value.as_str(),
        };
        text.filter(|s| !s.chars().any(char::is_control))
            .ok_or_else(|| format!("{key}: attesa una stringa su una riga."))
    }
    fn integration_list(&self, key: &str) -> Result<Vec<&str>, String> {
        let Some(value) = self.0.get(key) else {
            return Ok(Vec::new());
        };
        value
            .as_array()
            .map_or_else(|| std::slice::from_ref(value), Vec::as_slice)
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.contains('\0'))
                    .ok_or_else(|| format!("{key}: attesa una lista di stringhe."))
            })
            .collect()
    }
    fn host(&self) -> Result<Host<'_>, String> {
        let get = |key| self.integration_string(key);
        let flag = |key: &str| match self.0.get(key) {
            None => Ok(false),
            Some(v) => match v
                .as_str()
                .map_or_else(|| v.to_string(), str::to_owned)
                .as_str()
            {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                _ => Err(format!("{key}: atteso 0 o 1.")),
            },
        };
        let choice = |key, choices: &[&'static str], default: &'static str| {
            let value = get(key)?;
            if value.is_empty() {
                return Ok(default);
            }
            choices
                .iter()
                .copied()
                .find(|c| c.eq_ignore_ascii_case(value))
                .ok_or_else(|| format!("{key}: scelta sconosciuta."))
        };
        let kind = choice("host_type", HOSTS, "octoprint")?;
        let requested = choice("printhost_authorization_type", AUTH, "key")?;
        let auth = match kind {
            "ultimaker" => "user",
            "prusalink" => requested,
            "simplyprint" | "3dprinteros" => "external",
            _ => "key",
        };
        let key = get("printhost_apikey")?;
        let user = get("printhost_user")?;
        let password = get("printhost_password")?;
        let credentials_present = match auth {
            "user" => !user.is_empty() && !password.is_empty(),
            "key" => !key.is_empty(),
            _ => false,
        };
        // Defaults set by PhysicalPrinterDialog. Do not write them to the preset.
        let address = match (kind, get("print_host")?) {
            ("prusaconnect", "") => "https://connect.prusa3d.com",
            ("obico", "") => "https://app.obico.io",
            ("simplyprint", _) => "https://simplyprint.io/panel",
            ("3dprinteros", "") => "https://cloud.3dprinteros.com",
            (_, s) => s,
        };
        let ui = get("print_host_webui")?;
        let url = if ui.is_empty() || kind == "simplyprint" {
            address
        } else {
            ui
        };
        let lower = url.to_ascii_lowercase();
        let web_ui = if url.is_empty() || lower.starts_with("http") || lower.starts_with("file:") {
            url.into()
        } else {
            format!("http://{url}")
        };
        Ok(Host {
            kind,
            address,
            web_ui,
            auth,
            credentials_present,
            destination: nonempty(get("printhost_port")?)
                .filter(|_| matches!(kind, "obico" | "repetier")),
            serial: nonempty(get("flashforge_serial_number")?).filter(|_| kind == "flashforge"),
            ca_file: nonempty(get("printhost_cafile")?)
                .filter(|_| !matches!(kind, "simplyprint" | "ultimaker")),
            ignore_revocation: flag("printhost_ssl_ignore_revoke")? && kind != "simplyprint",
            third_party_bbl: flag("bbl_use_printhost")?,
        })
    }
}

/// A preset override replaces the entire capability configuration, including null.
pub struct Override {
    pub version: String,
    pub config: Value,
}
#[derive(Default)]
pub struct Overrides {
    entries: BTreeMap<(String, String, String), Override>,
    opaque: usize,
    pub malformed: bool,
}
fn capability_type(s: &str) -> String {
    let t = s.to_ascii_lowercase();
    match t.as_str() {
        "printer-connection" | "pages" | "analysis" | "importer" | "exporter" | "visualization"
        | "script" | "slicing-pipeline" | "resource-texture" => t,
        _ => String::new(),
    }
}
impl Overrides {
    fn parse(raw: &str) -> Self {
        let mut result = Self::default();
        if raw.is_empty() {
            return result;
        }
        let Ok(Value::Array(entries)) = serde_json::from_str(raw) else {
            result.malformed = true;
            return result;
        };
        for mut entry in entries {
            let field = |k: &str| entry[k].as_str().unwrap_or_default().to_owned();
            let plugin = field("plugin_key");
            let name = field("capability");
            if plugin.is_empty() || name.is_empty() {
                result.opaque += 1;
                continue;
            }
            let kind = capability_type(&field("capability_type"));
            let version = field("plugin_version");
            let config = entry
                .get_mut("cap_config")
                .map(Value::take)
                .unwrap_or_else(|| json!({}));
            result
                .entries
                .insert((plugin, name, kind), Override { version, config });
        }
        result
    }
    pub fn find(&self, plugin: &str, name: &str, kind: &str) -> Option<&Override> {
        let mut key = (plugin.to_owned(), name.to_owned(), capability_type(kind));
        self.entries.get(&key).or_else(|| {
            key.2.clear();
            self.entries.get(&key)
        })
    }
    fn summary(&self) -> Value {
        json!({"entries":self.entries.len(),"opaque":self.opaque,"malformed":self.malformed})
    }
}
pub struct Capability<'a> {
    pub name: &'a str,
    pub plugin_key: Option<&'a str>,
}
pub struct Plan<'a> {
    pub host: Host<'a>,
    pub process: Overrides,
    pub printer: Overrides,
    pub filament: Overrides,
    pub agent: Option<Capability<'a>>,
    pub pipeline: Vec<Capability<'a>>,
    pub scripts: Vec<&'a str>,
    invalid_refs: usize,
}
impl Plan<'_> {
    /// Only refer to capabilities selected by the preset. The manifest alone
    /// does not enable them, nor does a match prove that a plugin is installed.
    pub fn report(&self) -> Value {
        let describe = |cap: &Capability, doc: &Overrides, kind: &str| {
            let entry = cap.plugin_key.and_then(|key| doc.find(key, cap.name, kind));
            json!({"reference":cap.plugin_key.is_some(),"override":entry.is_some()})
        };
        let h = &self.host;
        json!({
            "offline":true,
            "host":{"type":h.kind,"address":!h.address.is_empty(),"web_ui":!h.web_ui.is_empty(),"auth":h.auth,
                "credentials_present":h.credentials_present,"destination":h.destination.is_some(),"serial":h.serial.is_some(),
                "ca_file":h.ca_file.is_some(),"ignore_revocation":h.ignore_revocation,"third_party_bbl":h.third_party_bbl},
            "overrides":{"process":self.process.summary(),"printer":self.printer.summary(),"filament":self.filament.summary()},
            "invalid_refs":self.invalid_refs,
            "printer_agent":self.agent.as_ref().map(|c|describe(c,&self.printer,"printer-connection")),
            "scripts":self.scripts.len(),
            "pipeline":self.pipeline.iter().map(|c|describe(c,&self.process,"slicing-pipeline")).collect::<Vec<_>>()
        })
    }
    pub(super) fn warnings(&self, out: &mut Vec<String>) {
        if !self.scripts.is_empty() || !self.pipeline.is_empty() {
            out.push("Simulazione offline. Gli script di postprocessing e le estensioni di slicing non vengono eseguiti.".into());
        }
        for (key, doc) in OVERRIDES
            .iter()
            .zip([&self.process, &self.printer, &self.filament])
        {
            if doc.malformed {
                out.push(format!(
                    "{key} ignorato. Serve una stringa contenente un array JSON valido."
                ))
            }
        }
    }
}

impl Profile {
    /// A separately shareable copy omitting host parameters and external code.
    /// Other profile fields such as notes can still contain personal information.
    pub fn without_integrations(&self) -> Result<Self, String> {
        let mut copy = self.clone();
        for key in self.0.keys().filter(|k| supports(k)) {
            copy.edit_project(key, "")?;
        }
        Ok(copy)
    }
    pub fn integrations(&self) -> Result<Plan<'_>, String> {
        let mut refs = BTreeMap::new();
        let mut invalid_refs = 0;
        for value in self.integration_list("plugins")? {
            let Some((plugin, name)) = parse_ref(value) else {
                invalid_refs += 1;
                continue;
            };
            refs.entry(name).or_insert(plugin);
        }
        let capability = |name| Capability {
            name,
            plugin_key: refs.get(name).copied(),
        };
        let pipeline = self
            .integration_list("slicing_pipeline_plugin")?
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(capability)
            .collect();
        let agent = nonempty(self.integration_string("printer_agent")?).map(capability);
        // PostProcessor.cpp splits after deserialization. Semicolons inside
        // array entries (including quoted arguments) belong to the command.
        let scripts = self
            .integration_list("post_process")?
            .into_iter()
            .flat_map(|s| s.split(['\r', '\n']))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let document = |key| match self.0.get(key) {
            None => Ok(Overrides::default()),
            Some(Value::String(raw)) => Ok(Overrides::parse(raw)),
            _ => Err(format!("{key}: attesa una stringa JSON.")),
        };
        Ok(Plan {
            host: self.host()?,
            process: document(OVERRIDES[0])?,
            printer: document(OVERRIDES[1])?,
            filament: document(OVERRIDES[2])?,
            agent,
            pipeline,
            scripts,
            invalid_refs,
        })
    }
}

fn parse_ref(value: &str) -> Option<(&str, &str)> {
    let (name, rest) = value.split_once(';')?;
    let (uuid, capability) = rest.split_once(';')?;
    if name.is_empty() || capability.is_empty() {
        return None;
    }
    Some((nonempty(uuid).unwrap_or(name), capability))
}
