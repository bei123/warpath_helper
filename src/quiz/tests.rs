use super::*;

fn sample_bank() -> Vec<QuizItem> {
    vec![
        QuizItem {
            id: 1,
            version: "all".into(),
            question: "第二次世界大战中，中国的抗日战争中“卢沟桥事变”爆发于哪一年？".into(),
            answer: "1937年".into(),
        },
        QuizItem {
            id: 4,
            version: "all".into(),
            question: "第二次世界大战时期，德国试图进攻英国时的计划是：".into(),
            answer: "海狮计划".into(),
        },
        QuizItem {
            id: 280,
            version: "cn".into(),
            question: "空降猎兵活动开放期间，拥有开启活动权限的是？".into(),
            answer: "联盟官员或盟主".into(),
        },
    ]
}

#[test]
fn search_matches_question_or_answer() {
    let bank = sample_bank();
    assert_eq!(search(&bank, "卢沟桥").len(), 1);
    assert_eq!(search(&bank, "海狮").len(), 1);
    assert_eq!(search(&bank, "1937").len(), 1);
    assert!(search(&bank, "不存在的词").is_empty());
}

#[test]
fn numeric_answer_becomes_text() {
    let items = parse_bank("[{\"id\":11,\"version\":\"all\",\"question\":\"第二次世界大战时，德国的投降时间是：\",\"answer\":16558},{\"id\":195,\"version\":\"all\",\"question\":\"倍率？\",\"answer\":3.5},{\"id\":298,\"version\":\"all\",\"question\":\"黄金？\",\"answer\":145000},{\"id\":158,\"version\":\"all\",\"question\":\"等级？\",\"answer\":20}]".as_bytes()).unwrap();
    assert_eq!(items[0].answer, "1945年5月");
    assert_eq!(items[1].answer, "3.5");
    assert_eq!(items[2].answer, "145000");
    assert_eq!(items[3].answer, "20");
}

#[test]
fn choice_follows_answer_text() {
    let options = vec!["所有人".into(), "游戏管理员".into(), "联盟官员或盟主".into(), "城市官员".into()];
    assert_eq!(best_choice("联盟官员或盟主", &options).as_deref(), Some("C"));
    let reputation = vec![
        "所有上阵部队移动速度提升2.5%".into(),
        "所有上阵部队耐久提升2.5%".into(),
        "所有上阵部队耐久提升5%".into(),
        "所有上阵部队移动速度提升5%".into(),
    ];
    assert_eq!(best_choice("所有上阵部队移动速度提升5%", &reputation).as_deref(), Some("D"));
    let truncated = vec![
        "所有上阵部队移动".into(),
        "所有上阵部队耐久".into(),
        "所有上阵部队耐久提升5%".into(),
        "所有上阵部队移动速度提升5%".into(),
    ];
    assert_eq!(best_choice("所有上阵部队移动速度提升5%", &truncated).as_deref(), Some("D"));
}

#[test]
fn alphanumeric_options_keep_letters() {
    assert_eq!(clean_option("M1A1"), "M1A1");
    assert_eq!(clean_option("www720"), "720");
    assert_eq!(clean_option("A M1A1"), "M1A1");
    assert_eq!(clean_option("AM1A1"), "M1A1");
    assert_eq!(clean_option("B T-72"), "T-72");
    assert_eq!(clean_option("BT-72"), "T-72");
    assert_eq!(clean_option("T-72"), "T-72");
    assert_eq!(clean_option("C豹I"), "豹I");
    assert_eq!(clean_option("D 豹II"), "豹II");
    assert_eq!(clean_option("B-1"), "B-1");
    assert_eq!(clean_option("号号号C仅盟主"), "仅盟主");
    assert_eq!(clean_option("D翼主、副盟主和官正确"), "翼主、副盟主和官");
    assert_eq!(clean_option("A5种"), "5种");
    assert_eq!(clean_option("B6种"), "6种");
    assert_eq!(clean_option("D8种"), "8种");
    assert_eq!(clean_option("3中"), "3种");
    assert_eq!(clean_option("C3中"), "3种");
    assert_eq!(clean_option("A1945年4月"), "1945年4月");
    assert_eq!(clean_option("D1945年5月"), "1945年5月");
    assert_eq!(clean_option("号号号C1天"), "1天");
    assert_eq!(clean_option("号C1945年9月"), "1945年9月");
    assert_eq!(clean_option("B-1"), "B-1");
    assert_eq!(clean_option("A9"), "9");
    assert_eq!(clean_option("B6"), "6");
    assert_eq!(clean_option("正确B6"), "6");
    assert_eq!(clean_option("80级B"), "80级");
    assert_eq!(clean_option("50级D"), "50级");
    assert_eq!(clean_option("黄金海滩B"), "黄金海滩");
    assert_eq!(best_choice("3种", &["5种".into(), "6种".into(), "3中".into(), "8种".into()]).as_deref(), Some("C"));
}

#[test]
fn tank_answer_maps_to_roman_option() {
    let options = vec!["M1A1".into(), "T-72".into(), "豹I".into(), "豹II".into()];
    assert_eq!(best_choice("豹II", &options).as_deref(), Some("D"));
    assert_eq!(best_choice("豹I", &options).as_deref(), Some("C"));
    assert_eq!(best_choice("T-72", &options).as_deref(), Some("B"));
    let dates = vec!["1945年4月".into(), "1945年8月".into(), "1945年9月".into(), "1945年5月".into()];
    assert_eq!(best_choice("1945年5月", &dates).as_deref(), Some("D"));
    assert_eq!(best_choice("16558", &dates), None);
}

#[test]
fn cache_follows_new_question() {
    let previous = QuizHit {
        id: 70,
        version: "all".into(),
        question: "第二次世界大战中，以下国家中被德国最先攻占的是：".into(),
        answer: "波兰".into(),
        score: 1.0,
        choice: Some("B".into()),
        options: vec!["法国".into(), "波兰".into(), "希腊".into(), "比利时".into()],
        ocr_question: "第二次世界大战中，以下国家中被德国最先攻占的是：".into(),
        revealed: true,
        clicks: Vec::new(),
    };
    let next = QuizHit {
        id: 0,
        version: String::new(),
        question: String::new(),
        answer: String::new(),
        score: 0.0,
        choice: None,
        options: vec!["30分钟".into(), "5分钟".into(), "10分钟".into(), "15分钟".into()],
        ocr_question: "联盟军演的一场战斗持续多长时间?".into(),
        revealed: false,
        clicks: Vec::new(),
    };
    assert!(keep_cache(Some(&previous), &next));
    assert!(!usable_answer("KC"));
    assert_eq!(reveal_hit(Some(&previous), "B").unwrap().answer, "波兰");
}

#[test]
fn unmatched_question_saves_screenshot() {
    let frame = load_bgr(&crate::paths::sample_path(&project_root(), "quiz.png")).unwrap();
    let hit = recognize(&frame, &[]).unwrap();
    assert!(hit.answer.is_empty());
    assert!(!hit.ocr_question.is_empty());
    let dir = project_root().join("quiz_misses");
    let before: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    record_miss(&frame, &hit);
    let created: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| !before.contains(path))
        .collect();
    assert!(created.iter().any(|path| path.extension().and_then(|ext| ext.to_str()) == Some("png")));
    assert!(created.iter().any(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt")));
    for path in created {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn excel_serial_becomes_date_text() {
    assert_eq!(decode_bank_answer("16558".into()), "1945年5月");
    assert_eq!(decode_bank_answer("16565".into()), "1945年5月8日");
    assert_eq!(decode_bank_answer("145000".into()), "145000");
}

#[test]
fn learned_answer_updates_similar_question() {
    let mut bank = sample_bank();
    let question = bank[0].question.clone();
    remember_answer(&mut bank, &question, "1938年", false);
    assert_eq!(bank[0].answer, "1938年");
    remember_answer(&mut bank, "这是一道题库里没有的新题目内容", "新答案", false);
    assert!(bank.iter().any(|item| item.answer == "新答案"));
}

#[test]
fn learned_answer_does_not_overwrite_similar_other_question() {
    let mut bank = vec![
        QuizItem {
            id: 166,
            version: "all".into(),
            question: "自由重坦相较于其他阵营重坦的特点是：".into(),
            answer: "对建筑与工事造成的伤害更高".into(),
        },
        QuizItem {
            id: 171,
            version: "all".into(),
            question: "以下军官中，哪位军官的雕像可以通过完成主线任务获取？".into(),
            answer: "珀西".into(),
        },
        QuizItem {
            id: 238,
            version: "cn".into(),
            question: "赤熊中坦相较于其他阵营中坦的特点是：".into(),
            answer: "脱离战斗后自动恢复耐久".into(),
        },
    ];
    remember_answer(&mut bank, "赤熊中坦相较于其他阵营中坦的特点是：", "脱离战斗后自动恢复耐久", false);
    remember_answer(&mut bank, "以下军官中，哪位的雕像不能通过军官任务获得?", "提灯天使", false);
    assert_eq!(bank[0].answer, "对建筑与工事造成的伤害更高");
    assert_eq!(bank[1].answer, "珀西");
    assert_eq!(bank[2].answer, "脱离战斗后自动恢复耐久");
    assert!(bank.iter().any(|item| item.question.contains("不能通过军官任务") && item.answer == "提灯天使"));
}

#[test]
fn learned_urls_prefer_relay() {
    assert_eq!(LEARNED_URLS[0], "https://relay.2000gallery.art/warpath/learned");
    assert_eq!(LEARNED_URLS[1], "https://warpath-quiz-bank.zhibei66.workers.dev/learned");
}

#[test]
fn merge_learned_keeps_official_and_adds_new_question() {
    let mut bank = sample_bank();
    let official_question = bank[0].question.clone();
    let official = bank[0].answer.clone();
    let changed = merge_learned(
        &mut bank,
        &[
            QuizItem {
                id: 1,
                version: "learned".into(),
                question: official_question,
                answer: official.clone(),
            },
            QuizItem {
                id: 2,
                version: "learned".into(),
                question: "联盟军演的一场战斗持续多长时间?".into(),
                answer: "15分钟".into(),
            },
        ],
    );
    assert_eq!(changed, 1);
    assert_eq!(bank[0].answer, official);
    assert!(bank.iter().any(|item| item.question.contains("联盟军演的一场战斗") && item.answer == "15分钟"));
}

#[test]
fn merge_learned_restores_answer_after_official_refresh() {
    let mut bank = vec![QuizItem {
        id: 194,
        version: "cn".into(),
        question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
        answer: "3".into(),
    }];
    let changed = merge_learned(
        &mut bank,
        &[QuizItem {
            id: 1,
            version: "learned".into(),
            question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
            answer: "300%".into(),
        }],
    );
    assert_eq!(changed, 1);
    assert_eq!(bank[0].answer, "300%");
    assert_eq!(bank[0].version, "learned");
}

#[test]
fn reveal_ocr_junk_is_rejected_or_cleaned() {
    assert_eq!(clean_answer("大幅降低受到伤害  诊"), "大幅降低受到伤害");
    assert_eq!(clean_answer("冬猎R"), "冬猎");
    assert_eq!(clean_answer("Me262TTR"), "Me262");
    assert_eq!(clean_answer("弹药可以用于陆军TR"), "弹药可以用于陆军");
    assert_eq!(clean_answer("豹II"), "豹II");
    assert!(!usable_answer("X"));
    assert!(!usable_answer("i"));
    assert!(usable_answer("20"));
    assert!(usable_answer("9"));
    assert!(usable_answer("Me262"));
    assert!(usable_answer("M1A1"));
    assert!(!usable_answer("MAS4"));
    assert!(!usable_answer("2UNERNTORMNAWATWA"));
    assert!(!usable_answer("一A200"));
    assert!(usable_answer("200"));
    assert!(usable_answer("3条"));
    assert_eq!(clean_option("A200%"), "200%");
    assert_eq!(clean_option("D250%"), "250%");
    assert_eq!(clean_option("TRTRB100%"), "100%");
    assert_eq!(clean_answer("3条_"), "3条");
    assert!(!question_formed("止收建工亩比共但的性效田右."));
    assert!(!question_formed("为了身体健康，应该好好休息了"));
    assert!(!question_formed("当前报名人数：1"));
    assert!(question_formed("步兵修建工事后能获得的特殊效果有："));
    let mut bank = vec![QuizItem {
        id: 26,
        version: "all".into(),
        question: "世界上第一款喷气式战斗机是：".into(),
        answer: "Me262".into(),
    }];
    remember_answer(&mut bank, "世界上第一款喷气式战斗机是：", "Me262TTR", false);
    remember_answer(&mut bank, "当总指挥部达到多少级时，空投间隔时间变为240秒？", "X", false);
    remember_answer(&mut bank, "辖区事务的找回队列最多可同时保留几条未完成事务?", "2UNERNTORMNAWATWA", false);
    remember_answer(&mut bank, "指挥官行动力的上限值是多少？", "一A200", false);
    remember_answer(&mut bank, "当前报名人数：1", "i", false);
    assert_eq!(bank.len(), 1);
    assert_eq!(bank[0].answer, "Me262");
    let mut ammo = vec![QuizItem {
        id: 189,
        version: "all".into(),
        question: "关于弹药，以下描述不准确的是？".into(),
        answer: "弹药可以用于陆军兵卡的改造".into(),
    }];
    remember_answer(&mut ammo, "关于弹药，以下描述不准确的是？", "弹药可以用于陆军TR", false);
    assert_eq!(ammo[0].answer, "弹药可以用于陆军兵卡的改造");
    let mut ratio = vec![QuizItem {
        id: 194,
        version: "cn".into(),
        question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
        answer: "3".into(),
    }];
    remember_answer(&mut ratio, "蓝鹰阵营榴弹炮对工事伤害倍率是多少?", "300%", false);
    assert_eq!(ratio[0].answer, "300%");
}

#[test]
fn cache_keeps_prereveal_options() {
    let previous = QuizHit {
        id: 164,
        version: "all".into(),
        question: "步兵修建工事后能获得的特殊效果有：".into(),
        answer: "大幅降低受到伤害".into(),
        score: 1.0,
        choice: Some("D".into()),
        options: vec![
            "大幅提升造成伤害".into(),
            "大幅提高射击精度".into(),
            "增加射程".into(),
            "大幅降低受到伤害".into(),
        ],
        ocr_question: "步兵修建工事后能获得的特殊效果有：".into(),
        revealed: false,
        clicks: Vec::new(),
    };
    let revealed = QuizHit {
        revealed: true,
        options: vec![
            "大幅提升造成伤害".into(),
            "大幅提高射击精度".into(),
            "增加射程".into(),
            "大幅降低受到伤害  诊".into(),
        ],
        ..previous.clone()
    };
    assert!(!keep_cache(Some(&previous), &revealed));
    assert_eq!(reveal_hit(Some(&previous), "D").unwrap().answer, "大幅降低受到伤害");
}

#[test]
fn junk_reveal_keeps_cached_option_text() {
    let previous = QuizHit {
        id: 0,
        version: String::new(),
        question: String::new(),
        answer: String::new(),
        score: 0.0,
        choice: None,
        options: vec!["5条".into(), "3条".into(), "1条".into(), "2条".into()],
        ocr_question: "辖区事务的找回队列最多可同时保留几条未完成事务?".into(),
        revealed: false,
        clicks: Vec::new(),
    };
    let revealed = QuizHit {
        revealed: true,
        answer: "2UNERNTORMNAWATWA".into(),
        choice: Some("B".into()),
        options: vec!["5条".into(), "2UNERNTORMNAWATWA".into(), "1条".into(), "2条".into()],
        ..previous.clone()
    };
    assert!(!keep_cache(Some(&previous), &revealed));
    assert_eq!(reveal_hit(Some(&previous), "B").unwrap().answer, "3条");
    assert_eq!(reveal_answer_for(Some(&previous), &revealed, Some("B")), "3条");
    assert!(reveal_answer_for(None, &revealed, Some("B")).is_empty());
}

#[test]
fn live_lobby_and_rest_screens_are_ignored() {
    let rest = project_root().join("dist/warpath_helper/quiz_misses/miss_20261226_001501_445.png");
    let signup = project_root().join("dist/warpath_helper/quiz_misses/learned_20261226_002409_598.png");
    if rest.exists() {
        let frame = load_bgr(&rest).unwrap();
        assert!(recognize(&frame, &[]).is_err());
    }
    if signup.exists() {
        let frame = load_bgr(&signup).unwrap();
        assert!(recognize(&frame, &[]).is_err());
    }
}

#[test]
fn fast_choice_requires_exact_complete_unique_options() {
    let mut hit = QuizHit {
        id: 279, version: "learned".into(), score: 1.0,
        question: "研究城市表彰不需要什么？".into(),
        ocr_question: "研究城市表彰不需要什么?".into(),
        options: ["黄金", "城市贡献勋章", "资源", "弹药"].map(String::from).to_vec(),
        choice: Some("D".into()), answer: "弹药".into(), revealed: false,
        clicks: vec![(1, 1), (2, 1), (1, 2), (2, 2)],
    };
    assert!(exact_choice(&hit));
    hit.revealed = true;
    assert!(!exact_choice(&hit));
    hit.revealed = false;
    hit.options[0] = "弹药".into();
    assert!(!exact_choice(&hit));
    hit.options[0].clear();
    assert!(!exact_choice(&hit));
    hit.options[0] = "黄金".into();
    hit.score = 0.98;
    assert!(!exact_choice(&hit));
}

#[test]
#[ignore = "requires the local December 28 quiz captures"]
fn december_reveal_replay() {
    let dir = project_root().join("dist/warpath_helper-1.3.5-quiz-test/quiz_misses");
    for (stamp, answer) in [("182617_118", "弹药"), ("182651_113", "保留在界面上，直到领取奖励")] {
        let frame = load_bgr(&dir.join(format!("learned_20261228_{stamp}.png"))).unwrap();
        let hit = recognize(&frame, &[]).unwrap();
        if stamp == "182651_113" {
            assert_eq!(hit.options[2], "被新出现的任务替换");
        }
        assert!(hit.revealed);
        assert_eq!(hit.choice.as_deref(), Some("D"));
        assert_eq!(normalize(&hit.answer), normalize(answer));
        let old = QuizItem {
            id: 1, version: "learned".into(), question: hit.ocr_question,
            answer: if stamp == "182651_113" { "被新出现的任务替换" } else { "黄金" }.into(),
        };
        let corrected = recognize(&frame, &[old]).unwrap();
        assert_eq!(corrected.choice.as_deref(), Some("D"));
        assert_eq!(normalize(&corrected.answer), normalize(answer));
    }
}

#[test]
fn stale_shared_answer_cannot_undo_local_reveal() {
    let mut bank = sample_bank();
    let stale = bank[0].clone();
    remember_answer(&mut bank, &stale.question, "1938年", false);
    merge_learned(&mut bank, &[stale.clone()]);
    assert_eq!(bank[0].answer, "1938年");
    let mut refreshed = vec![stale];
    restore_reveals(&mut refreshed, &bank);
    assert_eq!(refreshed[0].answer, "1938年");
}

#[test]
fn cached_pollution_is_filtered_before_merging() {
    let data = json!([
        {"question": "测试标记题：并非游戏题目", "answer":"marker"},
        {"question": "第一次世界大战中，飞机的主要用途是:", "answer":"侦香"},
        {"question": "第一次世界大战中，飞机的主要用途是:", "answer":"另一个答案"}
    ]);
    let bank = parse_bank(data.to_string().as_bytes()).unwrap();
    assert_eq!(bank.len(), 2);
    assert_eq!(bank[0].answer, "侦查");
    assert_eq!(bank[1].answer, "另一个答案");
}
