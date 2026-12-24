fn demo_json_files() -> Vec<(&'static str, Value)> {
    let system = json!({
        "gameTitle": "ミマ・デモ・クエスト ～翻訳テストの館～",
        "currencyUnit": "ゴールド",
        "elements": ["", "炎", "氷", "雷", "闇", "光"],
        "skillTypes": ["", "魔法", "必殺技"],
        "weaponTypes": ["", "剣", "杖", "弓"],
        "armorTypes": ["", "服", "鎧", "盾"],
        "equipTypes": ["", "武器", "盾", "頭", "胴", "装飾品"],
        "terms": {
            "basic": ["", "レベル", "HP", "MP", "TP", "EXP", "所持金"],
            "commands": [
                "", "戦う", "逃げる", "アイテム", "スキル", "装備",
                "ステータス", "セーブ", "終了"
            ],
            "params": [
                "", "最大HP", "最大MP", "攻撃力", "防御力",
                "魔法力", "魔法防御", "敏捷性", "運"
            ],
            "messages": {
                "alwaysDash": "常時ダッシュ",
                "commandRemember": "コマンド記憶",
                "victory": "やったー！勝った！",
                "defeat": "敗北した……",
                "obtainExp": "%1 の経験値を獲得！",
                "obtainGold": "%1 ゴールドを手に入れた！",
                "obtainItem": "%1 を手に入れた！",
                "levelUp": "%1 はレベル %2 に上がった！",
                "useItem": "%1 は %2 を使った！",
                "action": "%1 の攻撃！",
                "escapeStart": "%1 は逃げ出した！",
                "escapeFailure": "しかし、逃げられなかった！"
            }
        },
        "switches": ["", "宿屋に泊まった", "ボスを倒した"],
        "variables": ["", "所持金", "進行度"]
    });

    let actors = json!([
        null,
        {
            "id": 1,
            "name": "リオ",
            "nickname": "見習い勇者",
            "profile": "村を守るために旅立った見習い勇者。\nまだ剣の持ち方もあやしい。",
            "faceName": "Actor1",
            "characterName": "Actor1",
            "battlerName": "Actor1_1"
        },
        {
            "id": 2,
            "name": "ミミ",
            "nickname": "図書係の魔女",
            "profile": "古い魔導書を読みすぎて、\nちょっと口が悪い魔女。",
            "faceName": "Actor2",
            "characterName": "Actor2",
            "battlerName": "Actor2_1"
        },
        {
            "id": 3,
            "name": "ダン",
            "nickname": "宿屋の主人",
            "profile": "料理の腕は一流だが、\n宿代にはうるさい。",
            "faceName": "Actor3",
            "characterName": "Actor3",
            "battlerName": "Actor3_1"
        }
    ]);

    let classes = json!([
        null,
        {
            "id": 1,
            "name": "見習い勇者",
            "description": "剣と根性で何とかする職業。",
            "note": ""
        }
    ]);

    let skills = json!([
        null,
        {
            "id": 1,
            "name": "やけくそ斬り",
            "description": "勢いだけで振り回す斬撃。\nたまに自分も痛い目を見る。",
            "message1": "リオは %1 を繰り出した！",
            "message2": "%1 に %2 のダメージ！"
        },
        {
            "id": 2,
            "name": "ぽかぽかヒール",
            "description": "ぬくもりで傷をいやす魔法。\nなぜか少し眠くなる。",
            "message1": "%1 は %2 を唱えた！"
        }
    ]);

    let items = json!([
        null,
        {
            "id": 1,
            "name": "ほかほか肉まん",
            "description": "食べると元気が出る、\n宿屋特製の肉まん。",
            "note": ""
        },
        {
            "id": 2,
            "name": "怪しい薬草",
            "description": "見た目は草。たぶん毒ではない。",
            "note": ""
        },
        {
            "id": 3,
            "name": "勇者のひらめき",
            "description": "大事なことを一瞬だけ思い出す。",
            "note": ""
        }
    ]);

    let weapons = json!([
        null,
        {
            "id": 1,
            "name": "ひのきの棒",
            "description": "どこにでもある木の棒。\n意外と折れない。",
            "wtypeId": 1
        }
    ]);

    let armors = json!([
        null,
        {
            "id": 1,
            "name": "ぬくぬく毛布",
            "description": "防御力よりも暖かさ重視。",
            "atypeId": 1
        }
    ]);

    let states = json!([
        null,
        {
            "id": 1,
            "name": "混乱",
            "message1": "%1 は混乱している！",
            "message2": "%1 はあちこちに攻撃した！",
            "message3": "",
            "message4": "%1 は正気に戻った！"
        }
    ]);

    let enemies = json!([
        null,
        {
            "id": 1,
            "name": "いたずらスライム",
            "battlerName": "Slime",
            "note": ""
        },
        {
            "id": 2,
            "name": "魔王サタン",
            "battlerName": "Demon",
            "note": ""
        }
    ]);

    let troops = json!([
        null,
        {
            "id": 1,
            "name": "いたずらスライム軍団",
            "members": [{"enemyId": 1, "x": 300, "y": 300, "hidden": false}],
            "pages": [{
                "list": [
                    {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "いたずらスライム"]},
                    {"code": 401, "indent": 0, "parameters": ["ぷるぷる……（威嚇しているつもり）"]},
                    {"code": 401, "indent": 0, "parameters": ["でもちょっとかわいい。"]},
                    {"code": 0, "indent": 0, "parameters": []}
                ]
            }]
        }
    ]);

    let common_events = json!([
        null,
        {
            "id": 1,
            "name": "宿屋のイベント",
            "trigger": 0,
            "switchId": 1,
            "list": [
                {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "宿屋の主人ダン"]},
                {"code": 401, "indent": 0, "parameters": ["いらっしゃい。一泊２０ゴールドだよ。"]},
                {"code": 102, "indent": 0, "parameters": [["泊まる", "やめておく"], 0, 0, 2, 0]},
                {"code": 402, "indent": 0, "parameters": [0, "泊まる"]},
                {"code": 401, "indent": 0, "parameters": ["まいどあり！ぐっすり眠れよ。"]},
                {"code": 0, "indent": 0, "parameters": []},
                {"code": 402, "indent": 0, "parameters": [1, "やめておく"]},
                {"code": 401, "indent": 0, "parameters": ["あら、そうかい。またおいで。"]},
                {"code": 0, "indent": 0, "parameters": []}
            ]
        }
    ]);

    let map_infos = json!([
        null,
        {"id": 1, "name": "始まりの村", "parentId": 0, "order": 1, "expanded": false},
        {"id": 2, "name": "魔王の洞窟", "parentId": 0, "order": 2, "expanded": false}
    ]);

    let map001_event1_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "村人A"]},
        {"code": 401, "indent": 0, "parameters": ["おお、旅の人！よく来たな。"]},
        {"code": 401, "indent": 0, "parameters": ["この村の奥に魔王が棲む洞窟があるのじゃ。"]},
        {"code": 102, "indent": 0, "parameters": [["引き受ける", "ちょっと考える"], 0, 0, 2, 0]},
        {"code": 402, "indent": 0, "parameters": [0, "引き受ける"]},
        {"code": 401, "indent": 0, "parameters": ["頼もしいのう！報酬は肉まん三個じゃ！"]},
        {"code": 0, "indent": 0, "parameters": []},
        {"code": 402, "indent": 0, "parameters": [1, "ちょっと考える"]},
        {"code": 401, "indent": 0, "parameters": ["まあ、ゆっくり考えていけ。"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map001_event1 = json!({
        "id": 1,
        "name": "村人A",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 0,
                "characterName": "People1",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map001_event1_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map001_event2_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "ミミ"]},
        {"code": 401, "indent": 0, "parameters": ["あんた、その装備で魔王に挑むつもり？"]},
        {"code": 401, "indent": 0, "parameters": ["まずは宿屋で装備を整えなさいよ。"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map001_event2 = json!({
        "id": 2,
        "name": "看板娘ミミ",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 1,
                "characterName": "People2",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map001_event2_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map001 = json!({
        "autoplayBgm": true,
        "autoplayBgs": false,
        "battleback1Name": "",
        "battleback2Name": "",
        "bgm": {"name": "Town1", "pan": 0, "pitch": 100, "volume": 90},
        "bgs": {"name": "", "pan": 0, "pitch": 100, "volume": 90},
        "disableDashing": false,
        "displayName": "始まりの村",
        "encounterList": [],
        "encounterStep": 30,
        "height": 13,
        "note": "",
        "parallaxLoopX": false,
        "parallaxLoopY": false,
        "parallaxName": "",
        "parallaxShow": true,
        "parallaxSx": 0,
        "parallaxSy": 0,
        "scrollType": 0,
        "specifyBattleback": false,
        "tilesetId": 1,
        "width": 17,
        "events": [null, map001_event1, map001_event2]
    });

    let map002_list = json!([
        {"code": 101, "indent": 0, "parameters": ["", 0, 0, 2, "魔王サタン"]},
        {"code": 401, "indent": 0, "parameters": ["よくぞここまで辿り着いたな、勇者よ。"]},
        {"code": 401, "indent": 0, "parameters": ["だが、お前の旅もここで終わりだ！"]},
        {"code": 102, "indent": 0, "parameters": [["降伏する", "立ち向かう"], 0, 0, 2, 0]},
        {"code": 402, "indent": 0, "parameters": [0, "降伏する"]},
        {"code": 401, "indent": 0, "parameters": ["賢明な判断だ……と思ったか！"]},
        {"code": 0, "indent": 0, "parameters": []},
        {"code": 402, "indent": 0, "parameters": [1, "立ち向かう"]},
        {"code": 401, "indent": 0, "parameters": ["ほう、やる気だな。かかってこい！"]},
        {"code": 0, "indent": 0, "parameters": []}
    ]);
    let map002_event1 = json!({
        "id": 1,
        "name": "魔王サタン",
        "note": "",
        "pages": [{
            "image": {
                "characterIndex": 0,
                "characterName": "Monster",
                "direction": 2,
                "pattern": 0,
                "tileId": 0
            },
            "list": map002_list,
            "moveFrequency": 3,
            "moveRoute": {"list": [{"code": 0, "parameters": []}], "repeat": true, "skippable": false, "wait": false},
            "moveSpeed": 3,
            "moveType": 0,
            "priorityType": 1,
            "stepAnime": false,
            "through": false,
            "trigger": 0,
            "walkAnime": true
        }]
    });

    let map002 = json!({
        "autoplayBgm": true,
        "autoplayBgs": false,
        "battleback1Name": "",
        "battleback2Name": "",
        "bgm": {"name": "Dungeon1", "pan": 0, "pitch": 100, "volume": 90},
        "bgs": {"name": "", "pan": 0, "pitch": 100, "volume": 90},
        "disableDashing": false,
        "displayName": "魔王の洞窟",
        "encounterList": [],
        "encounterStep": 30,
        "height": 13,
        "note": "",
        "parallaxLoopX": false,
        "parallaxLoopY": false,
        "parallaxName": "",
        "parallaxShow": true,
        "parallaxSx": 0,
        "parallaxSy": 0,
        "scrollType": 0,
        "specifyBattleback": false,
        "tilesetId": 2,
        "width": 17,
        "events": [null, map002_event1]
    });

    vec![
        ("www/data/System.json", system),
        ("www/data/Actors.json", actors),
        ("www/data/Classes.json", classes),
        ("www/data/Skills.json", skills),
        ("www/data/Items.json", items),
        ("www/data/Weapons.json", weapons),
        ("www/data/Armors.json", armors),
        ("www/data/States.json", states),
        ("www/data/Enemies.json", enemies),
        ("www/data/Troops.json", troops),
        ("www/data/CommonEvents.json", common_events),
        ("www/data/MapInfos.json", map_infos),
        ("www/data/Map001.json", map001),
        ("www/data/Map002.json", map002),
    ]
}

