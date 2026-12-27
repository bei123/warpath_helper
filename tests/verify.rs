use warpath_helper::frame::{decode_bgr, load_bgr};
use warpath_helper::paths::{project_root, sample_path};
use warpath_helper::reserve;
use warpath_helper::vision::{Stats, Vision, DEFAULT_TARGET, full};

fn load(i: u32) -> warpath_helper::frame::Bgr {
    load_bgr(&sample_path(&project_root(), &format!("image({i}).webp"))).unwrap()
}

#[test]
fn sample_inspect_matches_expected_points() {
    let vision = Vision::load().unwrap();
    let expect = [
        (1, vec![("close", (1868, 80))]),
        (2, vec![("selected", (1551, 891)), ("open", (1833, 1089)), ("base", (1169, 610)), ("level34", (1167, 659)), ("attack", (1222, 675))]),
        (3, vec![("select", (1554, 888)), ("open", (1836, 1086)), ("base", (1277, 564)), ("level34", (1275, 612))]),
        (4, vec![("close", (1861, 74)), ("full1", (1818, 268))]),
        (5, vec![("selected", (1560, 891)), ("open", (1842, 1089)), ("base", (1145, 418)), ("level34", (1144, 464))]),
    ];
    for (i, points) in expect {
        let mut stats = Stats::default();
        let state = vision.inspect(&load(i), &mut stats, false).unwrap();
        for (key, pos) in points {
            let got = state.get(key).unwrap_or_else(|| panic!("image {i} missing {key}: {:?} {:?}", state.points, stats.scores));
            assert!((got.0 - pos.0).abs() <= 2 && (got.1 - pos.1).abs() <= 2, "image {i} {key} got {got:?} want {pos:?} stats {:?}", stats.scores);
        }
        if i == 1 || i == 4 {
            assert!(!full(&state));
            assert!(!state.has("train0") && !state.has("train1"));
        }
    }
    let white = decode_bgr(&std::fs::read(sample_path(&project_root(), "white.webp")).unwrap()).unwrap();
    let state = vision.inspect(&white, &mut Stats::default(), false).unwrap();
    assert_eq!(state.get("base"), Some((1260, 189)));
}

#[test]
fn reserve_reads_sample_stock() {
    assert_eq!(reserve::read(&load(1)).unwrap(), None);
    assert_eq!(reserve::read(&load(2)).unwrap(), Some((11300, 100)));
    assert_eq!(reserve::read(&load(3)).unwrap(), Some((11300, 100)));
    assert_eq!(reserve::read(&load(4)).unwrap(), None);
    assert_eq!(reserve::read(&load(5)).unwrap(), Some((10200, 100)));
    assert_eq!(reserve::parse("5000"), Some((5000, 0)));
    assert_eq!(reserve::parse("1.2万"), None);
    assert_eq!(reserve::parse("4,100"), Some((4100, 0)));
}

#[test]
fn named_target_requires_nickname_and_coords() {
    let mut vision = Vision::load().unwrap();
    vision.configure_target("耕耘丶烧歌").unwrap();
    let map = vision.inspect(&load(5), &mut Stats::default(), false).unwrap();
    assert!(map.has("base"), "{:?}", map.points);
    vision.pin = Some("48764,56605".into());
    let menu = vision.inspect(&load(2), &mut Stats::default(), false).unwrap();
    assert!(menu.has("attack"), "{:?}", menu.points);
    assert_eq!(menu.coords.as_deref(), Some("48764,56605"));
    vision.pin = Some("48764,56606".into());
    let menu = vision.inspect(&load(2), &mut Stats::default(), false).unwrap();
    assert!(!menu.has("attack"));
}

#[test]
fn default_ocr_finds_low_and_paired_bases() {
    let mut vision = Vision::load().unwrap();
    vision.configure_target(DEFAULT_TARGET).unwrap();
    vision.pin = None;

    let low = load_bgr(&sample_path(&project_root(), "navy_base_low.png")).unwrap();
    let low_state = vision.inspect(&low, &mut Stats::default(), false).unwrap();
    assert!(low_state.has("selected"), "{:?}", low_state.points);
    assert!(low_state.has("base"), "{:?}", low_state.points);
    assert!(low_state.has("level34"), "{:?}", low_state.points);

    let pair = load_bgr(&sample_path(&project_root(), "navy_base_pair.png")).unwrap();
    let pair_state = vision.inspect(&pair, &mut Stats::default(), false).unwrap();
    let base = pair_state.get("base").expect("paired screenshot should keep the named target");
    assert!((base.0 - 947).abs() <= 3 && (base.1 - 390).abs() <= 3, "{:?}", pair_state.points);
}
