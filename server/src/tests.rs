//! Parity tests: the Rust port must reproduce the Node servers' deterministic output exactly.
use serde_json::Value;

fn approx(a: &Value, b: &Value, path: &str) -> Result<(), String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => { let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap()); if (x - y).abs() <= 1e-6 { Ok(()) } else { Err(format!("{path}: {x} != {y}")) } }
        (Value::Array(x), Value::Array(y)) => { if x.len() != y.len() { return Err(format!("{path}: len {} != {}", x.len(), y.len())); } for (i, (p, q)) in x.iter().zip(y).enumerate() { approx(p, q, &format!("{path}[{i}]"))?; } Ok(()) }
        (Value::Object(x), Value::Object(y)) => { if x.len() != y.len() { return Err(format!("{path}: keys {:?} vs {:?}", x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>())); } for (k, v) in x { approx(v, y.get(k).ok_or(format!("{path}.{k} missing"))?, &format!("{path}.{k}"))?; } Ok(()) }
        _ => if a == b { Ok(()) } else { Err(format!("{path}: {a} != {b}")) },
    }
}
fn fixture(name: &str) -> Value { serde_json::from_str(&std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap()).unwrap() }

#[test]
fn rift_map_matches_node() {
    let e = fixture("rift_map_expected.json"); let d = crate::rift_data::data();
    let grid: Vec<Value> = d.grid.iter().map(|v| Value::from(*v as i64)).collect();
    approx(&Value::Array(grid), &e["grid"], "grid").unwrap();
    approx(&d.map_msg, &e["MAP_MSG"], "map").unwrap();
    assert_eq!(d.rocks.len(), e["ROCKS"].as_array().unwrap().len());
}
#[test]
fn rift_defs_match_node() {
    let e = fixture("rift_map_expected.json");
    let got: Value = serde_json::from_str(crate::rift_data::defs_msg()).unwrap();
    let mut want = e["DEFS_MSG"].clone(); want["t"] = Value::from("defs");
    approx(&got, &want, "defs").unwrap();
}
#[test]
fn survival_obstacles_match_node() {
    let e = fixture("surv_obs_expected.json");
    let got: Vec<Value> = crate::blockland::surv_obstacles().iter().map(|o| serde_json::json!([o.x, o.z, o.r, o.h, (o.k as char).to_string()])).collect();
    approx(&Value::Array(got), &e["SURV_OBS"], "obs").unwrap();
}
