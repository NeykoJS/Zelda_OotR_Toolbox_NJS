//! Versioned local generator (settings, identity; generation added in stage 3).
include!("randomizer_core_settings.rs");
pub const APP_VERSION: &str = crate::paths::VERSION;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_matches_python() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../../tests/vectors/settings.json")).unwrap();
        for c in cases {
            let s = Settings::from_dict(&c["dict"]).unwrap();
            let d = Value::Object(s.to_dict().unwrap());
            assert_eq!(d, c["dict"]);
            let mut m = Map::new();
            m.insert("generator".into(), Value::from(GENERATOR_VERSION));
            m.insert("adapter".into(), Value::from(ADAPTER_VERSION));
            m.insert("settings".into(), d);
            assert_eq!(pyjson::canonical(&Value::Object(m)), c["canonical"].as_str().unwrap());
            assert_eq!(settings_identity(&s).unwrap(), c["identity"].as_str().unwrap());
            let p = placements_for(&s).unwrap();
            for (k, v) in p { assert_eq!(c["placements"][k.to_string()].as_str().unwrap(), v); }
        }
    }
}
