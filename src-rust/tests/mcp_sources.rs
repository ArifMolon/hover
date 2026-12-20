//! `Sources::discover` reads the MCP servers from the app data folder.
//! Its own test binary: it sets HOVER_DATA_DIR for the whole process.
use reflexdesk::sources::{mcp_client::FILE, Sources};
use serde_json::json;

#[test]
fn discover_adds_the_servers_listed_in_the_data_folder() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.mjs");
    let config = json!({"mcpServers":{"fixture":{"command":"node","args":[fixture]}}});
    std::fs::write(dir.path().join(FILE), config.to_string()).unwrap();
    std::env::set_var("HOVER_DATA_DIR", dir.path());
    let sources = Sources::discover();
    assert!(sources.has("fixture_read_notes"));
    let shown: Vec<_> = sources
        .display()
        .filter(|(tool, _, _)| tool.name.starts_with("fixture_"))
        .map(|(_, server, _)| server)
        .collect();
    assert_eq!(shown.len(), 7);
    assert!(shown.iter().all(|s| *s == "fixture"));
}
