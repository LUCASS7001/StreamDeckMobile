//! Every shared layout in `config/examples` must load, validate, and use only action types
//! that exist, so an example never breaks for the person who imports it.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use sdm_actions::Registry;
use sdm_core::Config;

#[tokio::test]
async fn example_layouts_are_valid() {
    let mut registry = Registry::with_builtins();
    sdm_obs::register(&mut registry, &sdm_obs::Obs::spawn(tokio::runtime::Handle::current()));
    sdm_live::register(&mut registry);
    let kinds: Vec<&str> = registry.catalog().iter().map(|m| m.kind).collect();

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/examples");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let cfg = Config::from_json(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        cfg.validate().unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for b in cfg.buttons() {
            assert!(kinds.contains(&b.action.kind.as_str()), "{}: unknown action {}", path.display(), b.action.kind);
        }
        seen += 1;
    }
    assert!(seen > 0, "no example layouts found");
}
