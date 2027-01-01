//! The JSON examples in docs/product-api-contract-v1.md are what the shared types really read
//! and write. An example that no type covers has to be named here as a target.

use patchhive_product_core::{
    contract::{
        DispatchActionInput, ProductAction, ProductCapabilities, ProductRunEvent,
        ProductRunsResponse, RetainedEvidencePage,
    },
    emergency_stop::StopOrder,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

const DOC: &str = "/../../docs/product-api-contract-v1.md";

/// The first path at which `written` lacks something of `example`, or has another value.
fn missing(example: &Value, written: &Value, at: &str) -> Option<String> {
    match (example, written) {
        (Value::Object(example), Value::Object(written)) => {
            example.iter().find_map(|(key, value)| {
                let at = format!("{at}.{key}");
                match written.get(key) {
                    Some(other) => missing(value, other, &at),
                    None => Some(format!("{at} is not part of the type")),
                }
            })
        }
        (Value::Array(example), Value::Array(written)) if example.len() == written.len() => example
            .iter()
            .zip(written)
            .enumerate()
            .find_map(|(index, (value, other))| missing(value, other, &format!("{at}[{index}]"))),
        _ => (example != written).then(|| format!("{at} comes back as {written}")),
    }
}

fn check<T: DeserializeOwned + Serialize>(example: &Value) -> Result<(), String> {
    let read: T = serde_json::from_value(example.clone()).map_err(|error| error.to_string())?;
    let written = serde_json::to_value(read).map_err(|error| error.to_string())?;
    missing(example, &written, "").map_or(Ok(()), Err)
}

/// What the example is called, and whether it holds. Each is known by fields that only it has.
fn judge(example: &Value) -> (&'static str, Result<(), String>) {
    let has = |key: &str| example.get(key).is_some();
    if has("meta") && has("data") {
        ("target: response envelope", Ok(()))
    } else if has("event_id") {
        ("target: stream event", Ok(()))
    } else if has("sequence") {
        ("run event", check::<ProductRunEvent>(example))
    } else if has("path_params") {
        // HiveCore only reads this one.
        let read = serde_json::from_value::<DispatchActionInput>(example.clone());
        (
            "dispatch",
            read.map(drop).map_err(|error| error.to_string()),
        )
    } else if has("hivecore") {
        ("capabilities", check::<ProductCapabilities>(example))
    } else if has("runs") {
        ("runs", check::<ProductRunsResponse>(example))
    } else if has("has_more") {
        (
            "evidence page",
            check::<RetainedEvidencePage<Value>>(example),
        )
    } else if has("revision") {
        ("emergency stop", check::<StopOrder>(example))
    } else if has("effect") {
        ("action", check::<ProductAction>(example))
    } else {
        let error = "no type is known for this example, so name one here";
        ("unknown", Err(error.into()))
    }
}

#[test]
fn examples_in_the_contract_doc_are_read_and_written_as_shown() {
    let path = format!("{}{DOC}", env!("CARGO_MANIFEST_DIR"));
    let doc = std::fs::read_to_string(path).unwrap();
    let mut names = Vec::new();
    for block in doc.split("```json\n").skip(1) {
        let text = block.split("```").next().unwrap();
        let example: Value = serde_json::from_str(text).unwrap_or_else(|error| {
            panic!("an example in the contract doc is not JSON: {error}\n{text}")
        });
        let (name, result) = judge(&example);
        if let Err(error) = result {
            panic!("the contract doc's example \"{name}\" is wrong: {error}\n{text}");
        }
        names.push(name);
    }
    // An example that is gone, or that no longer looks like itself, is noticed too.
    names.sort_unstable();
    names.dedup();
    let expected = [
        "action",
        "capabilities",
        "dispatch",
        "emergency stop",
        "evidence page",
        "run event",
        "runs",
        "target: response envelope",
        "target: stream event",
    ];
    assert_eq!(names, expected);
}
