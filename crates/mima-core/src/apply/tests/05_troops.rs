#[test]
fn applies_troop_battle_dialogue_names_and_choices() {
    let root = temp_dir("troops");
    let data = root.join("data");
    let backup = temp_dir("troops-backup");
    write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
    let troops = serde_json::json!([
        null,
        {
            "id": 1,
            "name": "スライム",
            "pages": [{
                "list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, ""]},
                    {"code": 401, "parameters": ["一行目"]},
                    {"code": 401, "parameters": ["二行目"]},
                    {"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]},
                    {"code": 402, "parameters": [0, "はい", 0, 2, 0]},
                    {"code": 403, "parameters": [0, "いいえ", 0, 2, 0]},
                    {"code": 0, "parameters": []}
                ]
            }]
        }
    ]);
    write(&data.join("Troops.json"), &troops);
    let original = std::fs::read(data.join("Troops.json")).unwrap();

    let pairs = vec![
        ("Troops.json#/1/name".to_string(), "Slime".to_string()),
        (
            "Troops.json#e1/p0/i1".to_string(),
            "Line one\nLine two".to_string(),
        ),
        ("Troops.json#e1/p0/c4".to_string(), "Yes".to_string()),
    ];
    let report = apply_rpgm(&root, &pairs, &backup).unwrap();
    assert_eq!(report.applied, pairs.len());

    let now: Value = serde_json::from_str(
        &std::fs::read_to_string(data.join("Troops.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(now[1]["name"], "Slime");
    let list = now[1]["pages"][0]["list"].as_array().unwrap();
    assert_eq!(list[1]["parameters"][0], "Line one");
    assert_eq!(list[2]["parameters"][0], "Line two");
    assert_eq!(list[3]["parameters"][0][0], "Yes");
    assert_eq!(list[4]["parameters"][1], "Yes");

    undo_rpgm(&root, &backup).unwrap();
    assert_eq!(std::fs::read(data.join("Troops.json")).unwrap(), original);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&backup);
}
