//! services.local.json: merged into the built-in service list at start (codehop-core does the merge), with the
//! same warnings as the Node.js companion for a broken file or skipped entries. A test binary of its own, because
//! the service list is set once per process.

use std::sync::{Arc, Mutex};

use codehop_companion::ingest::{self, Message};
use codehop_companion::log::Log;
use codehop_companion::store::CodeStore;

#[test]
fn local_services_are_merged_and_bad_entries_reported() {
    let dir = std::env::temp_dir().join(format!(
        "codehop-services-{}",
        codehop_companion::util::random_token(6)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let l = lines.clone();
    let log = Log::new(move |_, line| l.lock().unwrap().push(line.to_string()));

    // A file that is not a JSON array is reported and changes nothing
    let broken = dir.join("broken.json");
    std::fs::write(&broken, r#"{"id":"acme"}"#).unwrap();
    ingest::load_services(&[broken], &log);
    assert_eq!(lines.lock().unwrap().len(), 1);
    assert!(
        lines.lock().unwrap()[0].starts_with(&codehop_companion::t!("services.localUnreadable"))
    );

    // The first file that exists is used; entries without id or name are skipped and counted
    let local = dir.join("services.local.json");
    std::fs::write(
        &local,
        r#"[{"id":"acme","name":"Acme Login","domains":["acme.example"],"smsSenders":["ACME"]},{"name":"no id"}]"#,
    )
    .unwrap();
    lines.lock().unwrap().clear();
    ingest::load_services(&[dir.join("missing.json"), local], &log);
    assert_eq!(
        *lines.lock().unwrap(),
        [codehop_companion::t!(
            "services.localEntriesSkipped",
            count = 1
        )]
    );

    let store = CodeStore::default();
    let sms = Message {
        source: "sms",
        from: "ACME".into(),
        text: "Your Acme Login code is 482913".into(),
        ..Message::default()
    };
    let item = ingest::ingest(&store, &sms, &Log::quiet()).unwrap();
    assert_eq!(item.service_id.as_deref(), Some("acme"));
    assert_eq!(item.domains, ["acme.example"]);
    std::fs::remove_dir_all(dir).unwrap();
}
