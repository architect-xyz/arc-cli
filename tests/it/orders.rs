//! `arc order` against the fake exchange.

use crate::support::World;

fn arc_order(world: &World, args: &[&str]) -> (bool, String, String) {
    let output = world.arc().arg("order").args(args).output().unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn a_placed_order_carries_the_model_and_the_cap() {
    let world = World::new();
    let (ok, stdout, stderr) = arc_order(
        &world,
        &[
            "place",
            "Summarize this.",
            "--cap",
            "0.02",
            "--model",
            "gpt-oss-120b",
            "--json",
        ],
    );
    assert!(ok, "{stderr}");
    let order: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(order["model"], "gpt-oss-120b");
    assert_eq!(order["cap_nanos"], 20_000_000);
}

#[test]
fn a_placed_order_says_when_it_waits_for_a_lower_price() {
    let world = World::new();
    let (ok, stdout, stderr) = arc_order(&world, &["place", "hi", "--cap", "0.02"]);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("placed ord_1"), "{stdout}");
    assert!(stdout.contains("waits for a lower price"), "{stdout}");
}

#[test]
fn the_list_prints_a_table() {
    let world = World::new();
    let (ok, stdout, stderr) = arc_order(&world, &["--status", "resting"]);
    assert!(ok, "{stderr}");
    assert!(
        stdout.contains("ord_1") && stdout.contains("resting"),
        "{stdout}"
    );
}

#[test]
fn a_cancel_of_an_ended_order_names_the_refusal() {
    let world = World::new();
    let (ok, _, stderr) = arc_order(&world, &["cancel", "ord_done"]);
    assert!(!ok);
    assert!(stderr.contains("order_not_cancellable"), "{stderr}");
}

#[test]
fn an_id_that_is_not_an_order_id_is_refused_before_a_call() {
    let world = World::new();
    let (ok, _, stderr) = arc_order(&world, &["cancel", "../keys"]);
    assert!(!ok);
    assert!(stderr.contains("is not an order id"), "{stderr}");
}
