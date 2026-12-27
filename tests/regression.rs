use warpath_helper::{
    frame::{Bgr, load_bgr},
    paths::{project_root, sample_path},
    quiz::{QuizItem, option_selected, recognize},
};
#[test]
fn quiz_scales() {
    let src = load_bgr(&sample_path(&project_root(), "quiz.png")).unwrap();
    let image = image::RgbImage::from_raw(src.width as u32, src.height as u32, src.data).unwrap();
    let bank = [QuizItem {
        id: 280,
        version: "cn".into(),
        question: "空降猎兵活动开放期间，拥有开启活动权限的是？".into(),
        answer: "联盟官员或盟主".into(),
    }];
    for w in [1280, 1600, 1920] {
        let h = w * image.height() / image.width();
        let scaled = image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle);
        let frame = Bgr::new(w as usize, h as usize, scaled.into_raw()).unwrap();
        let hit = recognize(&frame, &bank).unwrap();
        assert_eq!(hit.choice.as_deref(), Some("C"), "{w}x{h} {hit:?}");
        assert_eq!(hit.clicks.len(), 4);
        for (i, &(x, y)) in hit.clicks.iter().enumerate() {
            assert!((0..w as i32).contains(&x) && (0..h as i32).contains(&y));
            assert_eq!(option_selected(&frame, x, y), i == 2, "{w}x{h} {i}");
        }
    }
}
#[test]
fn non_quiz_frames() {
    let root = project_root();
    let mut files = vec![
        sample_path(&root, "image(1).webp"),
        sample_path(&root, "image(2).webp"),
    ];
    let dir = root.join("failures");
    if dir.exists() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if ["attack_", "base_", "probe_"]
                .iter()
                .any(|p| path.file_name().unwrap().to_string_lossy().starts_with(p))
                && path.extension().is_some_and(|x| x == "png")
            {
                files.push(path);
            }
        }
    }
    for path in files {
        let frame = load_bgr(&path).unwrap();
        let err = recognize(&frame, &[]).expect_err(&format!("false quiz: {}", path.display()));
        assert_eq!(err.to_string(), "没有识别到竞答题目区域", "{}", path.display());
    }
}
