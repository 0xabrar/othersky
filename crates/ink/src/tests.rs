use super::*;
use othersky_core::{Axis::*, Screen};

fn canvas(w: u32, h: u32) -> Canvas {
    Canvas::new(Layout {
        epoch: 1,
        size: [w, h],
        screen: Screen {
            id: "screen".into(),
            name: String::new(),
            desktop: [0, 0, w as i32, h as i32],
        },
    })
}
fn at(x: f32, y: f32) -> Spot {
    [At(x), At(y)]
}
fn note(x: f32, label: bool, size: Option<f32>, colour: Option<Rgba>) -> Draw {
    Draw::Text {
        text: "sample".into(),
        at: Some(at(x, 30.)),
        label,
        size,
        colour,
    }
}
fn stroke(pen: u8, points: Vec<Spot>) -> Draw {
    Draw::Stroke {
        pen,
        points,
        size: Some(8.),
        colour: Some([1., 0., 0., 0.5]),
    }
}
fn shape(shape: Shape) -> Draw {
    Draw::Shape {
        id: Some("same".into()),
        shape,
        colour: Some(WHITE),
        width: 4.,
        label: None,
    }
}
fn pixel(c: &Canvas, x: usize, y: usize) -> [u8; 4] {
    let r = c.pixels().unwrap();
    r.pixels.as_chunks::<4>().0[y * r.width as usize + x]
}

#[test]
fn two_sizes_two_colours_and_local_default() -> Result<()> {
    let mut layout = canvas(300, 100).layout;
    layout.screen.desktop = [-600, 10, 600, 200];
    let mut c = Canvas::new(layout);
    let red = [1., 0., 0., 1.];
    let blue = [0., 0., 1., 1.];
    c.draw(&note(10., true, Some(48.), Some(red)))?;
    c.draw(&note(60., true, Some(20.), Some(blue)))?;
    c.draw(&note(100., false, None, None))?;
    let [a, b, e] = c.text() else { panic!() };
    assert_eq!((a.size, a.colour, a.backing), (Some(96.), red, DARK));
    assert_eq!((b.size, b.colour, b.backing), (Some(40.), blue, WHITE));
    assert_eq!(b.at, [-480., 70.]);
    assert_eq!((e.size, e.colour), (None, WHITE));
    assert!(c.draw(&stroke(1, vec![at(60., 30.)]))?.damage.is_some());
    assert!(pixel(&c, 120, 60)[3] > 0);
    Ok(())
}

#[test]
fn contrast_includes_alpha() -> Result<()> {
    let mut c = canvas(200, 100);
    for v in 0..=255 {
        let f = v as f32 / 255.;
        let colour = [f, f, f, 0.65];
        c.draw(&note(80., false, None, Some(colour)))?;
        let n = &c.text()[0];
        assert_eq!(n.colour, colour);
        assert!(contrast(n.foreground(), n.backing) >= 4.5);
    }
    Ok(())
}

#[test]
fn only_a_single_reply_is_superseded_and_updates_keep_identity() -> Result<()> {
    let mut c = canvas(300, 100);
    let reply = |x, text: &str| Draw::Text {
        text: text.into(),
        at: Some(at(x, 30.)),
        label: false,
        size: None,
        colour: None,
    };
    c.draw(&note(20., false, None, None))?;
    let id = c.text()[0].id;
    c.draw(&note(22., false, Some(44.), None))?;
    assert_eq!(c.text()[0].id, id);
    c.begin_request();
    c.draw(&note(100., true, None, None))?;
    c.draw(&stroke(2, vec![at(8., 8.)]))?;
    assert_eq!(c.text().len(), 2);
    c.draw(&reply(120., "second"))?;
    assert_eq!(c.text().len(), 2);
    assert!(c.text().iter().all(|n| n.id != id));
    c.draw(&reply(160., "third"))?;
    c.begin_request();
    c.draw(&reply(220., "fourth"))?;
    assert_eq!(c.text().len(), 4);
    assert!(pixel(&c, 8, 8)[3] > 0);
    Ok(())
}

#[test]
fn independent_steps_round_caps_local_damage_and_clear() -> Result<()> {
    let mut c = canvas(300, 150);
    for pen in 1..=7 {
        c.draw(&stroke(pen, vec![at(20., pen as f32 * 18.)]))?;
    }
    for pen in 1..=7 {
        let y = pen as usize * 18;
        let changes = c.draw(&stroke(pen, vec![[By(20.), Stay], [By(30.), Stay]]))?;
        assert_eq!(changes.damage, Some([35, y as u32 - 5, 40, 10]));
        assert_eq!(pixel(&c, 50, y), [255, 0, 0, 128]);
        assert!(pixel(&c, 37, y)[3] > 0);
        assert_eq!(pixel(&c, 36, y - 4)[3], 0);
    }
    assert!(c.draw(&stroke(2, vec![[By(f32::NAN), Stay]])).is_err());
    c.draw(&stroke(2, vec![[By(10.), Stay]]))?;
    assert!(pixel(&c, 80, 36)[3] > 0);
    c.draw(&Draw::Clear)?;
    assert_eq!(pixel(&c, 80, 36), [0; 4]);
    assert!(c.draw(&stroke(1, vec![[By(1.), Stay]])).is_err());
    Ok(())
}

#[test]
fn eraser_hits_measured_note_and_pen_but_leaves_shape_and_other_note() -> Result<()> {
    let mut c = canvas(300, 150);
    c.draw(&stroke(1, vec![at(10., 60.), at(280., 60.)]))?;
    c.draw(&shape(Shape::Filled([100., 40., -40., 40.])))?;
    c.draw(&note(15., true, None, None))?;
    c.draw(&note(210., false, None, None))?;
    c.measured(c.text()[0].id, [40., 40., 60., 30.]);
    c.draw(&Draw::Erase {
        points: vec![at(62., 10.), at(62., 110.)],
        size: Some(40.),
    })?;
    assert_eq!(c.text().len(), 1);
    assert_eq!(c.text()[0].at, [210., 30.]);
    assert_eq!(pixel(&c, 50, 60), [0; 4]);
    assert_eq!(pixel(&c, 70, 60), [255, 255, 255, 64]);
    assert_eq!(pixel(&c, 120, 60), [255, 0, 0, 128]);
    c.draw(&shape(Shape::Circle {
        centre: [150., 60.],
        radius: 20.,
    }))?;
    assert_eq!(pixel(&c, 70, 60), [0; 4]);
    assert_eq!(pixel(&c, 170, 60), [255; 4]);
    Ok(())
}

#[test]
fn placement_finds_a_gap_at_the_screen_edge() -> Result<()> {
    let mut c = canvas(300, 100);
    let screen = [0., 0., 300., 100.];
    c.draw(&note(100., false, None, None))?;
    assert_eq!(
        place(&c.text()[0], [90., 40.], screen, &[]),
        [100., 30., 90., 40.]
    );
    c.draw(&note(295., true, None, None))?;
    let rect = place(
        &c.text()[1],
        [90., 40.],
        screen,
        &[[0., 0., 197., 100.], [197., 40., 103., 60.]],
    );
    assert_eq!(rect, [197., 0., 90., 40.]);
    Ok(())
}

#[test]
fn prices_code_invalid_and_oversized_math_stay_literal() {
    for s in [
        r"$5 and $10",
        r"$5-$10",
        r"$HOME/bin:$PATH",
        r"\$x$",
        r"\(\nosuchcommand\)",
        r"\\(x)",
        r"US$5 or C$6",
        "$ x $",
        "`$x$`",
        &format!("$ {} $", "x".repeat(2049)),
        &format!(r"\({}\)", "x".repeat(2049)),
    ] {
        assert!(matches!(math::split(s).as_slice(),[Run::Text(t)] if t==s));
    }
    let invalid = r"\(\nosuchcommand\)".repeat(64) + "$x$";
    assert!(matches!(math::split(&invalid).as_slice(), [Run::Text(_)]));
}

#[test]
fn formula_scale_display_and_baseline() {
    let runs = math::split(r"Try $\frac{a}{b}$ or \[\frac{a}{b}\] and \(x\) $$y$$");
    let formulas: Vec<_> = runs
        .iter()
        .filter_map(|r| if let Run::Math(m) = r { Some(m) } else { None })
        .collect();
    assert_eq!(formulas.len(), 4);
    assert!(!formulas[0].display && formulas[1].display);
    let small = formulas[0].render(20., WHITE).unwrap();
    let big = formulas[0].render(40., WHITE).unwrap();
    let display = formulas[1].render(40., WHITE).unwrap();
    assert!(big.width.abs_diff(small.width * 2) <= 1);
    assert!(display.height > big.height);
    assert!(big.baseline > 0. && big.baseline < big.height as f32);
    assert!(big.pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
    assert!(big.pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
}

#[test]
fn replacement_clears_old_label_and_invalid_replacement_is_atomic() -> Result<()> {
    let mut c = canvas(300, 150);
    c.draw(&shape(Shape::Text {
        at: [100., 30.],
        text: "first".into(),
        size: 22.,
    }))?;
    assert!(c.draw(&shape(Shape::Line(vec![]))).is_err());
    assert_eq!(c.text()[0].size, Some(22.));
    let change = c.draw(&shape(Shape::Arc {
        centre: [100., 60.],
        radius: 30.,
        from: 0.,
        to: 180.,
    }))?;
    assert!(change.notes && c.text().is_empty());
    assert!(pixel(&c, 100, 90)[3] > 0);
    assert_eq!(pixel(&c, 100, 30)[3], 0);
    c.begin_request();
    c.draw(&note(30., false, None, None))?;
    assert!(pixel(&c, 100, 90)[3] > 0);
    c.draw(&Draw::Clear)?;
    assert_eq!(pixel(&c, 100, 90)[3], 0);
    assert!(c.text().is_empty());
    Ok(())
}

#[test]
fn missing_spot_centres_on_first_screen_and_nearby_label_keeps_id() -> Result<()> {
    let mut c = canvas(300, 150);
    c.draw(&Draw::Text {
        text: "answer".into(),
        at: None,
        label: false,
        colour: None,
        size: None,
    })?;
    assert!(!c.text()[0].placed);
    assert_eq!(c.text()[0].at, [150., 75.]);
    c.draw(&note(20., true, None, None))?;
    let id = c.text()[1].id;
    c.begin_request();
    c.draw(&note(24., true, Some(20.), None))?;
    assert_eq!(c.text().len(), 2);
    assert_eq!(c.text()[1].id, id);
    assert_eq!(c.text()[1].size, Some(20.));
    Ok(())
}

#[test]
fn bigger_and_redder_change_the_answer_that_is_there() -> Result<()> {
    let mut c = canvas(1000, 800);
    let say = |x, y, text: &str, size, colour| Draw::Text {
        text: text.into(),
        at: Some(at(x, y)),
        label: false,
        size,
        colour,
    };
    c.draw(&say(400., 300., "Tuesday", None, None))?;
    let id = c.text()[0].id;
    c.draw(&say(330., 340., "Tuesday", Some(60.), None))?;
    c.draw(&say(
        330.,
        340.,
        "Tuesday at noon",
        Some(60.),
        Some([1., 0., 0., 1.]),
    ))?;
    let [note] = c.text() else {
        panic!("expected one note")
    };
    assert_eq!((note.id, note.size), (id, Some(60.)));
    assert_eq!(note.text, "Tuesday at noon");
    assert_eq!(note.colour, [1., 0., 0., 1.]);
    c.draw(&say(330., 500., "Bring a coat", None, None))?;
    assert_eq!(c.text().len(), 2);
    Ok(())
}

#[test]
fn the_backing_can_be_chosen_and_stays_with_the_answer() -> Result<()> {
    let paint = |c| Draw::Backing {
        colour: Some(c),
        ahead: false,
    };
    let white = [1., 1., 1., 0.95];
    let red = [1., 0.25, 0.25, 0.92];
    let mut c = canvas(200, 100);
    c.draw(&note(80., false, None, None))?;
    assert!(c.draw(&paint(white))?.notes);
    let n = &c.text()[0];
    assert_eq!((n.backing, n.foreground()), (WHITE, DARK));
    // Without a colour nothing changes, and neither does redrawing the same words in red.
    c.draw(&Draw::Backing {
        colour: None,
        ahead: false,
    })?;
    c.begin_request();
    c.draw(&note(80., false, Some(40.), Some(red)))?;
    assert_eq!(c.text().len(), 1);
    assert_eq!(c.text()[0].backing, WHITE);
    c.draw(&paint(red))?;
    assert!(contrast(c.text()[0].foreground(), c.text()[0].backing) >= 3.);
    // Chosen before the words are drawn.
    let mut c = canvas(200, 100);
    c.draw(&paint(white))?;
    c.draw(&note(80., false, None, None))?;
    assert_eq!(c.text()[0].backing, WHITE);
    Ok(())
}

#[test]
fn a_backing_can_be_switched_on_and_off_around_the_words() -> Result<()> {
    let switch = |colour| Draw::Backing {
        colour,
        ahead: true,
    };
    let mut c = canvas(200, 100);
    c.draw(&note(20., false, None, None))?;
    c.draw(&switch(Some([1., 0., 0., 1.])))?;
    c.draw(&note(80., false, None, None))?;
    c.draw(&switch(None))?;
    c.draw(&note(140., false, None, None))?;
    let red: Vec<_> = c.text().iter().map(|n| n.painted).collect();
    assert_eq!(red.iter().filter(|p| **p).count(), 1, "{red:?}");
    Ok(())
}
