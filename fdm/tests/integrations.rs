use orca_rust_core::profile::{Profile, integrations};
use serde_json::{Value, json};
fn profile(value: Value) -> Profile {
    Profile::from_json(&value.to_string()).unwrap()
}
#[test]
fn selects_local_and_cloud_references_with_distinct_scopes() {
    let p = Profile::from_json(include_str!("../examples/planning/integrations.json")).unwrap();
    let plan = p.integrations().unwrap();
    let agent = plan.agent.as_ref().unwrap();
    assert_eq!(agent.plugin_key, Some("Local"));
    assert_eq!(plan.pipeline[0].plugin_key, Some("demo-id"));
    assert_eq!(plan.pipeline[1].plugin_key, None);
    assert_eq!(
        plan.printer
            .find("Local", "Printer", "printer-connection")
            .unwrap()
            .config,
        json!({"timeout":15})
    );
    assert!(
        plan.process
            .find("Local", "Printer", "printer-connection")
            .is_none()
    );
    assert_eq!(
        plan.process
            .find("demo-id", "Preview", "slicing-pipeline")
            .unwrap()
            .config,
        json!({"verbose":false})
    );
    assert_eq!(plan.report()["pipeline"][1]["reference"], false);
}
#[test]
fn typed_before_legacy_last_override_first_manifest_and_unknown_preserved() {
    let raw=json!([
        {"plugin_key":"A","capability":"p","cap_config":0},
        {"plugin_key":"A","capability":"p","capability_type":"SCRIPT","cap_config":1},
        {"plugin_key":"A","capability":"p","capability_type":"script","plugin_version":"v2","cap_config":null},
        {"plugin_key":"A","capability":"p","capability_type":"new","cap_config":[2]},
        42,{"other":true}
    ]).to_string();
    let p = profile(
        json!({"filament_plugin_config_overrides":raw,"plugins":["X",";x;p","A;;p","B;;p"],"slicing_pipeline_plugin":["p","","p"]}),
    );
    let plan = p.integrations().unwrap();
    assert_eq!(plan.pipeline.len(), 2);
    assert_eq!(plan.pipeline[0].plugin_key, Some("A"));
    let entry = plan.filament.find("A", "p", "script").unwrap();
    assert_eq!(entry.version, "v2");
    assert_eq!(entry.config, Value::Null);
    assert_eq!(
        plan.filament.find("A", "p", "pages").unwrap().config,
        json!([2])
    );
    assert_eq!(plan.report()["invalid_refs"], 2);
    assert_eq!(
        plan.report()["overrides"]["filament"],
        json!({"entries":2,"malformed":false,"opaque":2})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&p.json()).unwrap()["filament_plugin_config_overrides"],
        raw
    );
}
#[test]
fn preserves_script_arguments_and_order_without_execution() {
    let p = profile(json!({"post_process":["  first 'arg;2' \r\nsecond\n ","", "third"]}));
    assert_eq!(
        p.integrations().unwrap().scripts,
        ["first 'arg;2'", "second", "third"]
    );
}
#[test]
fn dialog_applies_host_specific_defaults_and_auth() {
    for host in integrations::HOSTS {
        let p = profile(
            json!({"host_type":host,"printhost_authorization_type":"user","printhost_user":"u","printhost_password":"p","printhost_cafile":"ca","printhost_port":"Printer A","flashforge_serial_number":"sn","printhost_ssl_ignore_revoke":"1"}),
        );
        let h = p.integrations().unwrap().host;
        assert_eq!(h.kind, *host);
        let user = matches!(*host, "prusalink" | "ultimaker");
        assert_eq!(h.auth == "user", user);
        assert_eq!(h.credentials_present, user);
        assert_eq!(h.ignore_revocation, *host != "simplyprint");
        assert_eq!(
            h.ca_file.is_some(),
            !matches!(*host, "simplyprint" | "ultimaker")
        );
        assert_eq!(
            h.destination.is_some(),
            matches!(*host, "obico" | "repetier")
        );
        assert_eq!(h.serial.is_some(), *host == "flashforge");
        assert_eq!(
            h.address.starts_with("https://"),
            matches!(
                *host,
                "obico" | "simplyprint" | "prusaconnect" | "3dprinteros"
            )
        );
    }
    let p = profile(json!({"print_host":"my.local:81","printhost_apikey":"token"}));
    let h = p.integrations().unwrap().host;
    assert_eq!(
        (h.kind, h.auth, h.web_ui.as_str()),
        ("octoprint", "key", "http://my.local:81")
    );
    assert!(h.credentials_present);
    let p = profile(
        json!({"host_type":"Flashforge","print_host":"a","print_host_webui":"HTTPS://b/app"}),
    );
    assert_eq!(p.integrations().unwrap().host.web_ui, "HTTPS://b/app");
}
#[test]
fn invalid_options_do_not_disclose_values() {
    for (key, value) in [
        ("host_type", json!("secret")),
        ("printhost_authorization_type", json!("secret")),
        ("bbl_use_printhost", json!("secret")),
        ("plugins", json!([{"secret":1}])),
        ("print_host", json!("\nsecret")),
        ("print_plugin_config_overrides", json!(["secret"])),
    ] {
        let p = profile(json!({(key):value}));
        let error = p.integrations().err().unwrap();
        assert!(error.contains(key) && !error.contains("secret"));
    }
}
#[test]
fn omitting_integrations_also_clears_their_project_edits() {
    let mut p = profile(json!({"printer_settings_id":"A","notes":"keep"}));
    for (key, value) in [
        ("printhost_apikey", r#""secret""#),
        ("printer_plugin_config_overrides", r#""secret""#),
        ("post_process", r#"["secret"]"#),
        ("filament_plugin_config_overrides", r#""secret""#),
        ("layer_height", "0.2"),
    ] {
        p.edit_project(key, value).unwrap();
    }
    let original = p.json();
    assert!(original.contains("secret"));
    let copy = p.without_integrations().unwrap().json();
    assert!(
        !copy.contains("secret")
            && !copy.contains("printhost")
            && !copy.contains("plugin")
            && !copy.contains("post_process")
    );
    assert!(copy.contains("layer_height") && copy.contains("keep"));
    assert_eq!(p.json(), original);
    assert!(!format!("{p:?}").contains("secret"));
    assert!(
        !p.integrations()
            .unwrap()
            .report()
            .to_string()
            .contains("secret")
    );
}
