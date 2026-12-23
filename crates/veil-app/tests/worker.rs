//! The real executable as a PoB worker, driven through the client.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use veil_pob::{PobClient, PobEvent};

fn spawn(dir: &Path) -> (PobClient, Receiver<PobEvent>) {
    let (tx, rx) = mpsc::channel();
    let exe = Path::new(env!("CARGO_BIN_EXE_veilui"));
    let client = PobClient::spawn(exe, dir, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    (client, rx)
}

fn next(events: &Receiver<PobEvent>) -> PobEvent {
    events.recv_timeout(Duration::from_secs(120)).unwrap()
}

#[test]
fn reports_why_the_worker_gave_up() {
    let empty = std::env::temp_dir().join(format!("veil-empty-pob-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let (_client, events) = spawn(&empty);
    match next(&events) {
        PobEvent::Exited { reason } => assert!(reason.contains("Launch.lua"), "{reason}"),
        other => panic!("{other:?}"),
    }
    std::fs::remove_dir_all(empty).unwrap();
}

#[test]
fn serves_requests_from_a_real_pob() {
    let Some(dir) = std::env::var_os("VEIL_POB_DIR") else {
        eprintln!("skipped: VEIL_POB_DIR is not set");
        return;
    };
    let dir = veil_pob::resolve_dir(Path::new(&dir)).expect("VEIL_POB_DIR is not a PoB2 folder");
    // Not `canonicalize`: Lua cannot use a `\\?\` working directory on Windows.
    let dir = std::path::absolute(dir).unwrap();
    let xml = include_str!("../../veil-pob/tests/fixtures/monk.xml");
    let (mut client, events) = spawn(&dir);
    // Sent before Ready, as the overlay does on startup.
    let load = client.load("Монах".into(), xml.into());
    let compare = client.compare(
        "Item Class: Rings\nRarity: Rare\nGale Loop\nSapphire Ring\n--------\n+52 to maximum Life\n"
            .into(),
    );
    assert!(matches!(next(&events), PobEvent::Ready { .. }));
    assert_eq!(next(&events), PobEvent::Loaded { id: load });
    match next(&events) {
        PobEvent::Comparison { id, comparison } => {
            assert_eq!(id, compare);
            assert_eq!(comparison.slots.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    drop(client);
    assert!(events.recv_timeout(Duration::from_secs(10)).is_err());
}
