use std::fs;

use fernet::Fernet;
use serde_json::json;

use crate::support::{Client, DataDir, count, each, named, random_id};

#[test]
fn apis_and_environments() {
    let root = DataDir::new();
    let c = Client::start(&root);
    let shop = c.ok(
        "register_api",
        json!({"name": "shop", "base_url": "https://api.shop.test/",
               "spec_url": "https://api.shop.test/openapi.json?v=1"}),
    );
    let api = &shop["id"];
    assert_eq!(shop["base_url"], "https://api.shop.test");
    assert_eq!(shop["effective_base_url"], "https://api.shop.test");
    let blog = c.register("blog", "http://localhost:8000");

    let dev = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "dev", "base_url": "http://localhost:3000",
               "variables": {"TOKEN": "s3cr3t-value"}}),
    );
    let staging = c.ok(
        "register_environment",
        json!({"api_id": api, "name": "staging", "base_url": "https://staging.shop.test"}),
    );
    assert_eq!(
        (&dev["is_active"], &staging["is_active"]),
        (&json!(true), &json!(false))
    );
    assert!(!dev.to_string().contains("s3cr3t"));
    c.ok(
        "switch_environment",
        json!({"api_id": api, "environment_id": staging["id"]}),
    );
    let details = c.ok("get_api_details", json!({"api_id": api}));
    assert_eq!(details["active_environment_name"], "staging");
    assert_eq!(details["effective_base_url"], "https://staging.shop.test");
    assert_eq!(named(&details["environments"], "dev")["is_active"], false);
    assert_eq!(
        named(&details["environments"], "staging")["is_active"],
        true
    );
    assert!(!details.to_string().contains("s3cr3t"));
    assert_eq!(
        each(&c.ok("list_apis", json!({})), "name"),
        ["blog", "shop"]
    );

    for (name, base_url) in [
        ("shop", "https://x.test"),
        (" ", "https://x.test"),
        ("y", "ftp://x.test"),
        ("y", "https://u:p@x.test"),
    ] {
        c.fails(
            "register_api",
            json!({"name": name, "base_url": base_url}),
            "",
        );
    }
    c.fails(
        "register_environment",
        json!({"api_id": api, "name": "dev", "base_url": "http://localhost:1"}),
        "already",
    );
    c.fails(
        "register_environment",
        json!({"api_id": api, "name": "qa", "base_url": "http://localhost:1",
               "variables": {"bad key": "v"}}),
        "bad key",
    );
    c.fails(
        "switch_environment",
        json!({"api_id": blog, "environment_id": dev["id"]}),
        "",
    );
    c.fails("get_api_details", json!({"api_id": random_id()}), "");
    c.fails("get_api_details", json!({"api_id": "nope"}), "api_id");

    let db = root.database();
    let stored: String = db
        .query_row(
            "SELECT value_encrypted FROM environment_variables",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let key = fs::read_to_string(root.join(".secret.key")).unwrap();
    assert_eq!(
        Fernet::new(&key).unwrap().decrypt(&stored).unwrap(),
        b"s3cr3t-value"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.join(".secret.key"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let gone = c.ok("unregister_api", json!({"api_id": api}));
    assert_eq!(gone["environments_removed"], 2);
    assert_eq!(count(&db, "environments"), 0);
    assert_eq!(count(&db, "environment_variables"), 0);
    assert_eq!(each(&c.ok("list_apis", json!({})), "name"), ["blog"]);
}
