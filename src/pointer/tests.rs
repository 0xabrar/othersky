use super::motion::{Motion, Pose};

const FRAME: f32 = 1. / 60.;

fn at(place: [f32; 2]) -> Motion {
    let mut m = Motion::new();
    m.target(place, 175);
    m.step(1.);
    m
}
fn near(a: [f32; 2], b: [f32; 2], by: f32) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= by
}
fn play(m: &mut Motion, seconds: f32) -> Vec<Pose> {
    (0..(seconds / FRAME).round() as usize)
        .map(|_| m.step(FRAME))
        .collect()
}

#[test]
fn the_tip_is_on_the_target_when_the_click_comes() {
    for ms in [480, 175] {
        for to in [
            [900., 700.],
            [110., 100.],
            [100., 100.],
            [90., 900.],
            [1800., 30.],
        ] {
            for steps in [1, 7, 60] {
                let mut m = at([100., 100.]);
                m.target(to, ms);
                let mut last = m.pose();
                for _ in 0..steps {
                    last = m.step(ms as f32 / 1000. / steps as f32);
                }
                assert!(near(last.tip, to, 2.), "{to:?} in {ms}: {:?}", last.tip);
            }
        }
    }
}

#[test]
fn with_no_time_given_it_is_over_within_90_ms() {
    let mut m = at([100., 100.]);
    m.target([1500., 800.], 0);
    assert!(near(m.step(0.09).tip, [1500., 800.], 2.));
}

#[test]
fn a_new_target_midway_changes_course_without_a_jump() {
    let mut m = at([100., 100.]);
    m.target([1500., 200.], 480);
    m.step(0.150);
    let before = m.step(0.001);
    let on = m.step(0.001);
    m.target([300., 900.], 480);
    let after = m.step(0.001);
    let moved = |a: Pose, b: Pose| [b.tip[0] - a.tip[0], b.tip[1] - a.tip[1]];
    assert!(near(moved(before, on), moved(on, after), 0.5));
    assert!((on.turn - after.turn).abs() < 0.05 && (on.width - after.width).abs() < 0.05);
    m.step(0.480);
    assert!(near(m.step(1.).tip, [300., 900.], 0.01));
}

#[test]
fn a_followed_path_is_exact_even_right_after_a_flight() {
    let mut m = at([100., 100.]);
    m.target([1500., 200.], 175);
    m.step(0.06);
    for i in 0..60 {
        let (y, x) = (i as f32 / 10.).sin_cos();
        let p = [600. + 200. * x, 400. + 200. * y];
        m.follow(p);
        assert!(near(m.pose().tip, p, 0.01) && near(m.step(FRAME).tip, p, 0.01));
    }
    let settled = m.pose();
    assert_eq!((settled.turn, settled.width), (0., 1.));
    assert_eq!(m.next(), None);
}

#[test]
fn a_long_move_turns_narrows_and_wobbles_and_a_short_one_hops() {
    let mut m = at([100., 500.]);
    m.target([900., 500.], 175);
    let flight = play(&mut m, 0.9);
    let narrowest = flight.iter().map(|p| p.width).fold(1., f32::min);
    assert!((0.67..0.72).contains(&narrowest), "{narrowest}");
    assert!(flight.iter().any(|p| p.turn > 1.5));
    assert!(flight[11..].iter().any(|p| p.turn.abs() > 0.1));
    assert_eq!(flight.last().unwrap().turn, 0.);

    m.target([930., 500.], 175);
    let hop = play(&mut m, 0.15);
    let top = hop.iter().map(|p| p.tip[1]).fold(500., f32::min);
    assert!((494. ..498.).contains(&top), "{top}");
}

#[test]
fn less_motion_means_a_straight_line_and_nothing_else() {
    let mut m = at([100., 500.]);
    m.calm = true;
    m.target([900., 500.], 480);
    for pose in play(&mut m, 5.) {
        assert_eq!((pose.turn, pose.width, pose.length), (0., 1., 1.));
        assert!(near(pose.tip, [pose.tip[0].clamp(100., 900.), 500.], 0.01));
    }
    assert_eq!(m.next(), None);
}

#[test]
fn idle_pointer_needs_no_frames_and_leaves_immediately() {
    let mut m = at([100., 100.]);
    let still = m.pose();
    assert_eq!(m.next(), None);
    assert_eq!(m.step(60.), still);
    m.think(true);
    m.step(1.2);
    assert_eq!(m.next(), Some(0.));
    m.think(false);
    assert_eq!(m.next(), None);
    assert_eq!(m.step(60.), still);
    m.leave();
    assert_eq!(m.pose().shown, 0.);
    assert_eq!(m.next(), None);
}
