//! Live fixtures stay on the user's machine. Run with cargo test --release -- --ignored.
use serde_json::Value;
use std::process::Command;

fn run(args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_arklab"))
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["issues"], serde_json::json!([]));
    v
}

#[test]
#[ignore = "requires local WindowsServer archives"]
fn vanilla_gacha() {
    let asset = "Gacha_Character_BP";
    let search = run(&["find", asset]);
    assert!(
        search["assets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["path"] == "/Game/Extinction/Dinos/Gacha/Gacha_Character_BP.uasset")
    );
    let v = run(&["defaults", asset, "--filter", "Resources_VeryRare"]);
    let list = v["defaults"]["properties"][0]["value"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert!(
        list[0]
            .to_string()
            .contains("/PrimalItemResource_ElementDust")
    );
    let code = run(&["code", asset, "InitializeProduction", "--ops"]);
    let lines = code["script"]["instructions"].as_array().unwrap();
    let at = |s: &str| {
        lines
            .iter()
            .position(|i| i["pseudo"].as_str().unwrap().contains(s))
            .unwrap()
    };
    assert!(at(" < 6)") < at("RandomFloat()"));
    let threshold = at(" < 0.99");
    assert!(threshold > at("RandomFloat()"));
    let branch = lines[threshold + 1]["pseudo"].as_str().unwrap();
    let target = usize::from_str_radix(branch.split_once("goto L").unwrap().1, 16).unwrap();
    let dest = lines.iter().position(|i| i["vm"] == target).unwrap();
    assert!(at("self.Resources_Rare") < dest && dest <= at("self.Resources_VeryRare"));
    assert_eq!(lines.last().unwrap()["op"], "53");
    let r = run(&["refs", asset, "ResourceProduction"]);
    assert!(
        r["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["function"] == "DropCrystal")
    );
}

#[test]
#[ignore = "requires local WindowsServer archives"]
fn vanilla_island() {
    let asset = "DT_DayCycle";
    let v = run(&["defaults", asset, "--filter", "Shutdown"]);
    let fields = v["defaults"]["properties"].as_array().unwrap();
    for (name, n) in [("ShutdownIntervalDays", 5.), ("ShutdownDurationDays", 1.5)] {
        assert!(fields.iter().any(|f| f["name"] == name && f["value"] == n));
    }
    let code = run(&[
        "code",
        asset,
        "EI_ComputeSchedule",
        "--filter",
        "Multiplier",
        "-C",
        "1",
    ]);
    assert!(
        code["script"]["instructions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["pseudo"]
                .as_str()
                .unwrap()
                .contains("self.ShutdownDurationMultiplier"))
    );
    let v = run(&["settings", "ElementalIsland", "--asset", asset]);
    assert!(
        v["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["function"] == "EI_ApplyServerSettings")
    );
    let checks = run(&["check"]);
    for item in checks["checks"].as_array().unwrap() {
        assert_eq!(item["functions"], item["decoded"]);
        assert!(item["decoded"].as_u64().unwrap() > 0);
        assert!(item["properties"].as_u64().unwrap() > 0);
    }
}
