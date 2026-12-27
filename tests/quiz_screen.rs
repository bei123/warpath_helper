use warpath_helper::frame::load_bgr;
use warpath_helper::paths::{project_root, sample_path};
use warpath_helper::quiz::{QuizItem, option_selected, recognize, scan_reveal_choice};

fn fixture_bank() -> Vec<QuizItem> {
    [
        (11, "第二次世界大战时，德国的投降时间是：", "1945年5月"),
        (70, "第二次世界大战中，以下国家中被德国最先攻占的是：", "波兰"),
        (82, "以下哪个国家不是联合国的常任理事国？", "印度"),
        (86, "被称为欧洲火药库的地区是：", "巴尔干半岛"),
        (164, "步兵修建工事后能获得的特殊效果有：", "大幅降低受到伤害"),
        (176, "觉醒一位军官总共需要消耗多少雕像？", "720"),
        (210, "以下途径中，无法获得配件图纸的是：", "最强指挥官"),
        (258, "获得军官经验的途径有哪些？", "完成军官任务"),
        (283, "特权商店多少天会刷新一次？", "7天"),
        (295, "以下途径中，哪个无法提升部队训练速度？", "购买权力交易"),
    ]
    .into_iter()
    .map(|(id, question, answer)| QuizItem {
        id,
        version: "all".into(),
        question: question.into(),
        answer: answer.into(),
    })
    .collect()
}

#[test]
fn screenshot_reads_airborne_question() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz.png")).unwrap();
    let bank = vec![QuizItem {
        id: 280,
        version: "cn".into(),
        question: "空降猎兵活动开放期间，拥有开启活动权限的是？".into(),
        answer: "联盟官员或盟主".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    assert!(
        hit.ocr_question.contains("空降") || hit.ocr_question.contains("权限"),
        "{}",
        hit.ocr_question
    );
    assert_eq!(hit.answer, "联盟官员或盟主");
    assert_eq!(hit.choice.as_deref(), Some("C"), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("联盟官员或盟主")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("城市官员")), "{:?}", hit.options);
    assert_eq!(hit.clicks.len(), 4, "{:?}", hit.clicks);
    let (x, y) = hit.clicks[2];
    assert!((380..560).contains(&x) && (450..520).contains(&y), "C click {:?}", hit.clicks[2]);
    assert!(option_selected(&frame, x, y), "selected C {:?}", hit.clicks[2]);
    assert!(!option_selected(&frame, hit.clicks[0].0, hit.clicks[0].1), "A should not look selected");
}

#[test]
fn screenshot_reads_tank_question() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_tanks.png")).unwrap();
    let bank = vec![QuizItem {
        id: 118,
        version: "all".into(),
        question: "西方世界中，最早装备了120mm滑膛炮的主战坦克是？".into(),
        answer: "豹II".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("ocr={} options={:?} choice={:?} clicks={:?}", hit.ocr_question, hit.options, hit.choice, hit.clicks);
    assert!(hit.ocr_question.contains("120") || hit.ocr_question.contains("滑膛"), "{}", hit.ocr_question);
    assert_eq!(hit.answer, "豹II");
    assert_eq!(hit.choice.as_deref(), Some("D"), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("M1A1")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("T-72")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option == "豹I" || option.ends_with("豹I")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("豹II")), "{:?}", hit.options);
}

#[test]
fn screenshot_reads_revealed_answer() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_reveal.png")).unwrap();
    let hit = recognize(&frame, &[]).unwrap();
    eprintln!(
        "ocr={} answer={} choice={:?} options={:?} revealed={}",
        hit.ocr_question, hit.answer, hit.choice, hit.options, hit.revealed
    );
    assert!(hit.ocr_question.contains("联盟军演") || hit.ocr_question.contains("职务范围"), "{}", hit.ocr_question);
    assert!(hit.revealed);
    assert_eq!(hit.choice.as_deref(), Some("D"), "{:?}", hit.options);
    assert!(hit.answer.contains("盟主") && hit.answer.contains("官"), "{}", hit.answer);
    assert!(!hit.answer.contains("正确"), "{}", hit.answer);
    assert_eq!(scan_reveal_choice(&frame).as_deref(), Some("D"));
    let answering = load_bgr(&sample_path(&project_root(), "quiz.png")).unwrap();
    assert_eq!(scan_reveal_choice(&answering), None);
}

#[test]
fn screenshot_reads_kind_count_question() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_kinds.png")).unwrap();
    let bank = vec![QuizItem {
        id: 287,
        version: "all".into(),
        question: "可以在工程连中生产的建材有多少种？".into(),
        answer: "6种".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("ocr={} answer={} choice={:?} options={:?}", hit.ocr_question, hit.answer, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("建材") || hit.ocr_question.contains("工程连"), "{}", hit.ocr_question);
    assert_eq!(hit.answer, "6种");
    assert_eq!(hit.choice.as_deref(), Some("B"), "{:?}", hit.options);
    assert_eq!(hit.options, vec!["5种", "6种", "3种", "8种"]);
}

#[test]
fn screenshot_reads_surrender_date_question() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_surrender.png")).unwrap();
    let bank = fixture_bank();
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("ocr={} answer={} choice={:?} options={:?}", hit.ocr_question, hit.answer, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("投降") || hit.ocr_question.contains("德国"), "{}", hit.ocr_question);
    assert_eq!(hit.answer, "1945年5月");
    assert_eq!(hit.choice.as_deref(), Some("D"), "{:?}", hit.options);
    assert_eq!(hit.options, vec!["1945年4月", "1945年8月", "1945年9月", "1945年5月"]);
}

#[test]
fn screenshot_reads_single_digit_options() {
    let mines = load_bgr(&sample_path(&project_root(), "quiz_mines.png")).unwrap();
    let mines_bank = vec![QuizItem {
        id: 219,
        version: "all".into(),
        question: "扫雷行动一共有多少个难度？".into(),
        answer: "9".into(),
    }];
    let hit = recognize(&mines, &mines_bank).unwrap();
    eprintln!("mines ocr={} choice={:?} options={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("扫雷") || hit.ocr_question.contains("难度"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["9", "6", "7", "8"]);
    assert_eq!(hit.choice.as_deref(), Some("A"));

    let help = load_bgr(&sample_path(&project_root(), "quiz_help.png")).unwrap();
    let help_bank = vec![QuizItem {
        id: 223,
        version: "all".into(),
        question: "在扫雷行动中，指挥官可以向联盟成员求助多少次？".into(),
        answer: "5".into(),
    }];
    let hit = recognize(&help, &help_bank).unwrap();
    eprintln!("help ocr={} choice={:?} options={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("求助") || hit.ocr_question.contains("扫雷"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["5", "7", "6", "4"]);
    assert_eq!(hit.choice.as_deref(), Some("A"));
}

#[test]
fn screenshot_keeps_option_labels_apart() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_officer.png")).unwrap();
    let bank = vec![QuizItem {
        id: 250,
        version: "all".into(),
        question: "军官的最高等级为？".into(),
        answer: "60级".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("officer ocr={} choice={:?} options={:?} scan={:?}", hit.ocr_question, hit.choice, hit.options, scan_reveal_choice(&frame));
    assert_eq!(hit.options, vec!["80级", "60级", "50级", "70级"]);
    assert_eq!(hit.choice.as_deref(), Some("B"));
    assert_eq!(scan_reveal_choice(&frame).as_deref(), Some("B"));
}

#[test]
fn screenshot_reads_reveal_on_correct_option() {
    let uranium = load_bgr(&sample_path(&project_root(), "quiz_uranium_reveal.png")).unwrap();
    assert_eq!(scan_reveal_choice(&uranium).as_deref(), Some("A"));
    let mines = load_bgr(&sample_path(&project_root(), "quiz_mines_reveal.png")).unwrap();
    assert_eq!(scan_reveal_choice(&mines).as_deref(), Some("A"));
    let beach = load_bgr(&sample_path(&project_root(), "quiz_beach.png")).unwrap();
    let hit = recognize(&beach, &[]).unwrap();
    eprintln!("beach ocr={} options={:?} scan={:?}", hit.ocr_question, hit.options, scan_reveal_choice(&beach));
    assert_eq!(scan_reveal_choice(&beach).as_deref(), Some("B"));
    assert!(hit.options.iter().any(|option| option.contains("奥马哈")), "{:?}", hit.options);
    let uranium = load_bgr(&sample_path(&project_root(), "quiz_uranium.png")).unwrap();
    let hit = recognize(&uranium, &[]).unwrap();
    eprintln!("uranium options={:?}", hit.options);
    assert_eq!(hit.options, vec!["M1A1艾布拉姆斯", "T-80", "豹2A5", "T-90"]);
}

#[test]
fn screenshot_reads_answer_area_only() {
    let exp = load_bgr(&sample_path(&project_root(), "quiz_exp.png")).unwrap();
    let hit = recognize(&exp, &[]).unwrap_or_else(|err| panic!("exp {err}"));
    eprintln!("exp q={} opts={:?}", hit.ocr_question, hit.options);
    assert!(hit.ocr_question.contains("军官经验") || hit.ocr_question.contains("途径"), "{}", hit.ocr_question);
    assert!(hit.options.iter().any(|option| option.contains("完成军官任务")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("使用军官雕像")), "{:?}", hit.options);
    assert!(!hit.options.iter().any(|option| option.contains("已选择") || option == "C"), "{:?}", hit.options);

    let task = load_bgr(&sample_path(&project_root(), "quiz_officer_task.png")).unwrap();
    let hit = recognize(&task, &[]).unwrap_or_else(|err| panic!("task {err}"));
    eprintln!("task q={} opts={:?}", hit.ocr_question, hit.options);
    assert!(hit.ocr_question.contains("军官任务") || hit.ocr_question.contains("派出"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["3", "6", "5", "4"]);

    let skin = load_bgr(&sample_path(&project_root(), "quiz_skin_reveal.png")).unwrap();
    let hit = recognize(&skin, &[]).unwrap_or_else(|err| panic!("skin {err}"));
    eprintln!("skin q={} opts={:?} scan={:?}", hit.ocr_question, hit.options, scan_reveal_choice(&skin));
    assert!(hit.ocr_question.contains("皮肤") || hit.ocr_question.contains("品质"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["1", "4", "3", "2"]);
    assert_eq!(scan_reveal_choice(&skin).as_deref(), Some("B"));
}

#[test]
fn screenshot_reads_remaining_live_samples() {
    let bank = fixture_bank();

    let task = load_bgr(&sample_path(&project_root(), "quiz_officer_task.png")).unwrap();
    let hit = recognize(&task, &bank).unwrap();
    eprintln!("task q={} opts={:?}", hit.ocr_question, hit.options);
    assert_eq!(hit.options, vec!["3", "6", "5", "4"]);

    let barracks = load_bgr(&sample_path(&project_root(), "quiz_barracks.png")).unwrap();
    let hit = recognize(&barracks, &bank).unwrap();
    eprintln!("barracks q={} choice={:?} opts={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("训练速度") || hit.ocr_question.contains("无法提升"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["购买权力交易", "提升兵营建筑等级", "提升兵卡战斗能力评级", "研发高级作战科技"]);
    assert_eq!(hit.choice.as_deref(), Some("A"));

    let parts = load_bgr(&sample_path(&project_root(), "quiz_parts_reveal.png")).unwrap();
    let hit = recognize(&parts, &bank).unwrap();
    eprintln!("parts q={} choice={:?} opts={:?} revealed={}", hit.ocr_question, hit.choice, hit.options, hit.revealed);
    assert!(hit.ocr_question.contains("配件图纸") || hit.ocr_question.contains("无法获得"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["最强指挥官", "战役商店", "机修达人", "幸运摇摇乐"]);
    assert_eq!(hit.choice.as_deref(), Some("A"));
    assert!(hit.revealed);

    let exp = load_bgr(&sample_path(&project_root(), "quiz_exp.png")).unwrap();
    let hit = recognize(&exp, &bank).unwrap();
    eprintln!("exp q={} choice={:?} opts={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("军官经验") || hit.ocr_question.contains("途径"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["完成军官任务", "使用军官雕像", "其他选项都是", "消灭玩家部队"]);
    assert_eq!(hit.choice.as_deref(), Some("A"));
}

#[test]
fn screenshot_reads_short_day_options() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_shop.png")).unwrap();
    let bank = vec![QuizItem {
        id: 283,
        version: "cn".into(),
        question: "特权商店多少天会刷新一次？".into(),
        answer: "7天".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("ocr={} answer={} choice={:?} options={:?}", hit.ocr_question, hit.answer, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("特权商店") || hit.ocr_question.contains("刷新"), "{}", hit.ocr_question);
    assert_eq!(hit.answer, "7天");
    assert_eq!(hit.choice.as_deref(), Some("B"), "{:?}", hit.options);
    assert_eq!(hit.options, vec!["30天", "7天", "1天", "3天"]);
}

#[test]
fn screenshot_reads_latest_live_misses() {
    let bank = fixture_bank();
    let drill_bank = vec![QuizItem {
        id: 334,
        version: "learned".into(),
        question: "联盟军演的一场战斗持续多长时间?".into(),
        answer: "15分钟".into(),
    }];

    let drill = load_bgr(&sample_path(&project_root(), "quiz_drill.png")).unwrap();
    let hit = recognize(&drill, &drill_bank).unwrap();
    eprintln!("drill q={} choice={:?} opts={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.ocr_question.contains("联盟军演") || hit.ocr_question.contains("战斗持续"), "{}", hit.ocr_question);
    assert_eq!(hit.options, vec!["30分钟", "5分钟", "10分钟", "15分钟"]);
    assert_eq!(hit.choice.as_deref(), Some("D"));

    let drill_reveal = load_bgr(&sample_path(&project_root(), "quiz_drill_reveal.png")).unwrap();
    let hit = recognize(&drill_reveal, &drill_bank).unwrap();
    assert_eq!(hit.options, vec!["30分钟", "5分钟", "10分钟", "15分钟"]);
    assert_eq!(scan_reveal_choice(&drill_reveal).as_deref(), Some("D"));

    let poland = load_bgr(&sample_path(&project_root(), "quiz_poland_reveal.png")).unwrap();
    let hit = recognize(&poland, &bank).unwrap();
    eprintln!("poland opts={:?} choice={:?}", hit.options, hit.choice);
    assert_eq!(hit.options, vec!["法国", "波兰", "希腊", "比利时"]);
    assert_eq!(hit.choice.as_deref(), Some("B"));

    let balkan = load_bgr(&sample_path(&project_root(), "quiz_balkan_reveal.png")).unwrap();
    let hit = recognize(&balkan, &bank).unwrap();
    assert_eq!(hit.options, vec!["阿拉伯半岛", "亚平宁半岛", "伊比利亚半岛", "巴尔干半岛"]);
    assert_eq!(hit.choice.as_deref(), Some("D"));

    let india = load_bgr(&sample_path(&project_root(), "quiz_india_reveal.png")).unwrap();
    let hit = recognize(&india, &bank).unwrap();
    assert_eq!(hit.options, vec!["英国", "印度", "法国", "俄罗斯"]);
    assert_eq!(hit.choice.as_deref(), Some("B"));

    let fort = load_bgr(&sample_path(&project_root(), "quiz_fort_reveal.png")).unwrap();
    let hit = recognize(&fort, &bank).unwrap();
    assert_eq!(hit.options, vec!["增加射程", "大幅降低受到伤害", "大幅提升造成伤害", "大幅提高射击精度"]);
    assert_eq!(hit.choice.as_deref(), Some("B"));

    let statue = load_bgr(&sample_path(&project_root(), "quiz_statue_reveal.png")).unwrap();
    let hit = recognize(&statue, &bank).unwrap();
    eprintln!("statue opts={:?} choice={:?}", hit.options, hit.choice);
    assert_eq!(hit.options, vec!["810", "650", "1000", "720"]);
    assert_eq!(hit.choice.as_deref(), Some("D"));

    let rank = load_bgr(&sample_path(&project_root(), "quiz_rank.png")).unwrap();
    assert!(recognize(&rank, &bank).is_err());

    let fade = load_bgr(&sample_path(&project_root(), "quiz_uranium_fade.png")).unwrap();
    if let Ok(hit) = recognize(&fade, &bank) {
        eprintln!("fade q={} opts={:?}", hit.ocr_question, hit.options);
        assert!(hit.answer.is_empty(), "{}", hit.ocr_question);
        assert!(!hit.ocr_question.contains("贫铀") && !hit.ocr_question.contains("坦克"), "{}", hit.ocr_question);
    }
}

#[test]
fn live_selected_highlight_is_not_treated_as_reveal() {
    let misses = project_root().join("dist/warpath_helper/quiz_misses");
    for name in [
        "learned_20261227_003626_377.png",
        "learned_20261227_003950_557.png",
        "learned_20261227_004115_334.png",
        "miss_20261227_003623_110.png",
        "miss_20261227_003947_215.png",
    ] {
        let path = misses.join(name);
        if !path.exists() {
            continue;
        }
        let frame = load_bgr(&path).unwrap();
        assert_eq!(scan_reveal_choice(&frame), None, "{name}");
    }
}

#[test]
fn live_reveal_reads_correct_option_despite_score_flash() {
    let misses = project_root().join("dist/warpath_helper/quiz_misses");
    let cases = [
        ("learned_20261227_003836_544.png", "C"),
        ("learned_20261227_004109_897.png", "D"),
        ("learned_20261227_003622_039.png", "B"),
        ("learned_20261227_003944_525.png", "C"),
        ("learned_20261227_003654_453.png", "A"),
    ];
    for (name, choice) in cases {
        let path = misses.join(name);
        if !path.exists() {
            continue;
        }
        let frame = load_bgr(&path).unwrap();
        assert_eq!(scan_reveal_choice(&frame).as_deref(), Some(choice), "{name}");
    }
}

#[test]
fn live_1080p_selected_option_is_detected() {
    let selected = load_bgr(&sample_path(&project_root(), "quiz_live_selected.png")).unwrap();
    let hit = recognize(&selected, &[]).unwrap();
    eprintln!("selected clicks={:?} options={:?}", hit.clicks, hit.options);
    let unselected = load_bgr(&sample_path(&project_root(), "quiz_live_unselected.png")).unwrap();
    let idle = recognize(&unselected, &[]).unwrap();
    eprintln!("unselected clicks={:?} options={:?}", idle.clicks, idle.options);
    assert_eq!(idle.clicks.len(), 4, "{:?}", idle.clicks);
    let centers = [(930, 755), (1386, 755), (930, 860), (1420, 860)];
    for (index, (cx, cy)) in centers.iter().enumerate() {
        let (x, y) = idle.clicks[index];
        assert!(
            (x - cx).abs() <= 70 && (y - cy).abs() <= 24,
            "option {index} click {:?} should land near card center {:?}",
            idle.clicks[index],
            (cx, cy)
        );
    }
    assert!(
        option_selected(&selected, idle.clicks[1].0, idle.clicks[1].1),
        "selected B at answering click {:?}",
        idle.clicks
    );
    for index in [0usize, 2, 3] {
        let (x, y) = idle.clicks[index];
        assert!(!option_selected(&selected, x, y), "option {index} should stay idle on selected frame {:?}", idle.clicks);
        assert!(!option_selected(&unselected, x, y), "option {index} should be idle {:?}", idle.clicks);
    }
    assert!(
        !option_selected(&unselected, idle.clicks[1].0, idle.clicks[1].1),
        "B should be idle before selection {:?}",
        idle.clicks
    );
}

#[test]
fn live_reputation_options_keep_second_line() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_reputation_reveal.png")).unwrap();
    let bank = vec![QuizItem {
        id: 294,
        version: "cn".into(),
        question: "当蓝鹰阵营的声望达到“崇拜Ⅳ”时，会解锁以下哪种效果？".into(),
        answer: "所有上阵部队移动速度提升5%".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("reputation q={} choice={:?} options={:?}", hit.ocr_question, hit.choice, hit.options);
    assert!(hit.options.iter().any(|option| option.contains("2.5")), "{:?}", hit.options);
    assert!(hit.options.iter().any(|option| option.contains("移动") && option.contains("5%")), "{:?}", hit.options);
    assert_eq!(hit.choice.as_deref(), Some("D"), "{:?}", hit.options);
}

#[test]
fn short_option_clicks_land_on_card_centers() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_short_options.png")).unwrap();
    let bank = vec![QuizItem {
        id: 345,
        version: "learned".into(),
        question: "辖区事务的找回队列最多可同时保留几条未完成事务?".into(),
        answer: "3条".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("short options={:?} choice={:?} clicks={:?}", hit.options, hit.choice, hit.clicks);
    assert_eq!(hit.choice.as_deref(), Some("B"), "{:?}", hit.options);
    assert_eq!(hit.clicks.len(), 4, "{:?}", hit.clicks);
    let centers = [(930, 755), (1430, 755), (930, 860), (1430, 860)];
    for (index, (cx, cy)) in centers.iter().enumerate() {
        let (x, y) = hit.clicks[index];
        assert!(
            (x - cx).abs() <= 80 && (y - cy).abs() <= 28,
            "option {index} click {:?} should land near card center {:?}",
            hit.clicks[index],
            (cx, cy)
        );
    }
    assert!(hit.clicks[1].0 > hit.clicks[0].0 + 300, "B click should stay on the right card {:?}", hit.clicks);
    assert!(hit.clicks[3].0 > hit.clicks[2].0 + 300, "D click should stay on the right card {:?}", hit.clicks);
}

#[test]
fn junk_bank_answer_does_not_block_reveal_learning() {
    let frame = load_bgr(&sample_path(&project_root(), "quiz_action_reveal.png")).unwrap();
    let bank = vec![QuizItem {
        id: 184,
        version: "learned".into(),
        question: "指挥官行动力的上限值是多少？".into(),
        answer: "一A200".into(),
    }];
    let hit = recognize(&frame, &bank).unwrap();
    eprintln!("action q={} ans={} choice={:?} opts={:?} revealed={}", hit.ocr_question, hit.answer, hit.choice, hit.options, hit.revealed);
    assert!(hit.revealed);
    assert_eq!(scan_reveal_choice(&frame).as_deref(), Some("A"));
    assert_ne!(hit.answer, "一A200");
    assert!(hit.options.iter().any(|option| option.contains("200")), "{:?}", hit.options);
}
