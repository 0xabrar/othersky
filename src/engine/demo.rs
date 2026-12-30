use super::emit;
use crate::Bus;
use othersky_core::{
    Account, Axis::At, Device, Devices, Draw, Event, Intent, Options, Pace, Phase, Question, Shape,
    Trouble,
};
use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

fn devices() -> Devices {
    let device = |name: &str| Device {
        id: name.to_owned(),
        name: name.to_owned(),
    };
    Devices {
        microphones: vec![
            device("Digital Microphone"),
            device("Headphones Stereo Microphone"),
        ],
        speakers: vec![
            Device {
                id: String::new(),
                name: "System default".into(),
            },
            device("Speaker + Headphones"),
        ],
        screens: vec![device("Built-in screen")],
    }
}

#[derive(Default)]
struct Script {
    queue: VecDeque<(Instant, Event)>,
    text: String,
    size: Option<f32>,
    colour: Option<[f32; 4]>,
    question: u64,
}
impl Script {
    fn ask(&mut self, input: &str, pace: Pace) {
        self.queue.clear();
        let now = Instant::now();
        let mut at = |ms, event| {
            self.queue
                .push_back((now + Duration::from_millis(ms), event))
        };
        let request = input
            .trim()
            .trim_end_matches(['?', '!', '.'])
            .to_lowercase();
        let title = match request.as_str() {
            "send this email" => "Checking the draft",
            "fix the limit" => "Updating the limit",
            "make it bigger" | "make it red" => "Updating the answer",
            "draw" | "several notes" => "Marking the screen",
            _ => "Reading the code",
        };
        at(0, Event::Task(title.into()));
        at(0, Event::Phase(Phase::Working));
        if request == "plan" {
            at(
                850,
                Event::Plan(othersky_core::Plan {
                    question: Some("Which day should I keep free?".into()),
                    ..Default::default()
                }),
            );
            return;
        }
        // "ask <title> / <detail>" points at something first, and asks about that.
        if let Some(what) = input.trim().strip_prefix("ask ") {
            let (title, detail) = what.split_once(" / ").unwrap_or((what, ""));
            let (to, ms) = ([600., 500.], pace.glide_ms());
            self.question += 1;
            at(100, Event::Borrowed(true));
            at(100, Event::Pointer { to, ms });
            at(500 + ms, Event::Borrowed(false));
            at(
                500 + ms,
                Event::Ask(Question {
                    id: self.question.to_string(),
                    title: title.into(),
                    detail: detail.replace(" | ", "\n"),
                    about: Some(to),
                }),
            );
            return;
        }
        if request == "send this email" {
            self.question += 1;
            at(850, Event::Phase(Phase::Checking));
            at(
                1750,
                Event::Ask(Question {
                    id: self.question.to_string(),
                    title: "Send this email?".into(),
                    detail: String::new(),
                    about: None,
                }),
            );
            return;
        }
        if request == "fix the limit" {
            at(100, Event::Borrowed(true));
            for (start, to) in [(100, [392., 298.]), (450, [528., 548.])] {
                let ms = pace.glide_ms();
                at(start, Event::Pointer { to, ms });
            }
        }
        if request == "trouble" {
            at(800, Event::Phase(Phase::Off));
            at(800, Event::Trouble(Trouble::Offline));
            return;
        } else if request == "clear" {
            at(550, Event::Draw(Draw::Clear));
        } else {
            let mut reply = |text: &str, x, y, size, colour, label| {
                at(
                    850,
                    Event::Draw(Draw::Text {
                        at: (request != "by the sky").then_some([At(x), At(y)]),
                        text: text.into(),
                        size,
                        colour,
                        label,
                    }),
                )
            };
            if self.text.is_empty() {
                self.text = "Finds the first free day".into()
            }
            match request.as_str() {
                "make it bigger" => self.size = Some(34.),
                "make it red" => self.colour = Some([1., 107. / 255., 97. / 255., 1.]),
                _ => {
                    self.size = None;
                    self.colour = None;
                    self.text = match request.as_str() {
                        "formula" => "The area is $\\pi r^2$.",
                        "long answer" => "A checklist can stay on screen while we work. First choose the days you want to keep free, then look for overlapping tasks. Move the shortest tasks into gaps earlier in the week. Keep a little time between calls, and leave the last afternoon free for anything that changes.",
                        "fix the limit" => "Fixed. The limit is 3.",
                        "by the sky" => "Which days should I keep free?",
                        "what does this do" | "draw" | "several notes" => {
                            "Finds the first free day"
                        }
                        _ => "Pretend reply. Try “Several notes”.",
                    }
                    .into();
                }
            }
            reply(&self.text, 560., 232., self.size, self.colour, false);
            if matches!(request.as_str(), "several notes" | "draw") {
                reply(
                    "First available day",
                    560.,
                    370.,
                    Some(20.),
                    Some([0.54, 0.78, 1., 1.]),
                    true,
                );
                reply(
                    "3 tasks",
                    560.,
                    482.,
                    Some(48.),
                    Some([1., 0.42, 0.38, 1.]),
                    true,
                );
            }
            if matches!(
                request.as_str(),
                "what does this do" | "several notes" | "draw"
            ) {
                at(
                    850,
                    Event::Draw(Draw::Shape {
                        id: Some("guide".into()),
                        shape: Shape::Line(vec![
                            [392., 298.],
                            [428., 294.],
                            [518., 261.],
                            [556., 256.],
                        ]),
                        colour: Some([0.56, 0.78, 1., 1.]),
                        width: 3.,
                        label: None,
                    }),
                );
            }
            at(900, Event::Speaking(0.9));
            at(1520, Event::Speaking(0.));
        }
        at(1700, Event::Task(String::new()));
        at(1700, Event::Phase(Phase::Listening));
    }
}
pub(super) fn run(rx: Receiver<Intent>, bus: Bus, mut options: Options) {
    let output = |event| emit(&bus, event);
    output(Event::Account(Account::SignedIn("Signed in".into())));
    output(Event::Devices(devices()));
    let mut script = Script::default();
    let mut active = None;
    let mut signed = true;
    let mut waiting = false;
    loop {
        let now = Instant::now();
        while script.queue.front().is_some_and(|(t, _)| *t <= now) {
            if let Some((_, event)) = script.queue.pop_front() {
                if matches!(event, Event::Phase(Phase::Off)) {
                    active = None;
                }
                if matches!(event, Event::Ask(_) | Event::Plan(_)) {
                    waiting = true;
                }
                output(event)
            }
        }
        let idle = active
            .filter(|_| !waiting && script.queue.is_empty())
            .zip(options.quiet_minutes)
            .map(|(t, m): (Instant, u8)| t + Duration::from_secs(60 * u64::from(m)));
        if idle.is_some_and(|t| t <= now) {
            active = None;
            script.queue.clear();
            output(Event::Phase(Phase::Off));
            output(Event::Trouble(Trouble::Quiet(
                options.quiet_minutes.unwrap_or_default(),
            )));
        }
        let next = script
            .queue
            .front()
            .map(|v| v.0)
            .into_iter()
            .chain(idle)
            .min();
        let wait = next.map_or(Duration::from_secs(3600), |t| {
            t.saturating_duration_since(now)
        });
        let intent = match rx.recv_timeout(wait) {
            Ok(i) => i,
            Err(RecvTimeoutError::Disconnected) => return,
            _ => continue,
        };
        match intent {
            Intent::Quit => return,
            Intent::Start if signed => {
                active = Some(Instant::now());
                output(Event::Phase(Phase::Connecting));
                for (ms, event) in [
                    (220, Event::Phase(Phase::Listening)),
                    (500, Event::Hearing(0.85)),
                    (970, Event::Hearing(0.3)),
                    (1300, Event::Hearing(0.)),
                ] {
                    script
                        .queue
                        .push_back((Instant::now() + Duration::from_millis(ms), event));
                }
            }
            Intent::Start => {
                output(Event::Phase(Phase::Off));
                output(Event::Trouble(Trouble::SignIn))
            }
            Intent::Stop | Intent::SignOut => {
                active = None;
                waiting = false;
                script = Script::default();
                output(Event::Phase(Phase::Off));
                if intent == Intent::SignOut {
                    signed = false;
                    output(Event::Account(Account::SignedOut))
                }
            }
            Intent::SignIn => {
                signed = true;
                output(Event::Account(Account::SignedIn("Signed in".into())))
            }
            Intent::Apply(o) | Intent::Screens(o) => {
                let again = o.share != options.share
                    || o.thinking != options.thinking
                    || o.instructions != options.instructions;
                options = *o;
                if again && active.is_some() {
                    waiting = false;
                    script = Script::default();
                    output(Event::Phase(Phase::Connecting));
                    let ready = Instant::now() + Duration::from_millis(900);
                    let listening = Event::Phase(Phase::Listening);
                    script.queue.push_back((ready, listening))
                }
            }
            Intent::Say(text) if active.is_some() => {
                active = Some(Instant::now());
                output(Event::Hearing(0.));
                output(Event::Speaking(0.));
                waiting = false;
                script.ask(&text, options.pace)
            }
            Intent::Answer { id, yes } if active.is_some() => {
                waiting = false;
                active = Some(Instant::now());
                output(Event::AskOver(id));
                output(Event::Draw(Draw::Text {
                    at: Some([At(560.), At(232.)]),
                    text: if yes { "Sent" } else { "Not sent" }.into(),
                    size: None,
                    colour: None,
                    label: false,
                }));
                output(Event::Phase(Phase::Listening))
            }
            Intent::Halt if active.is_some() => {
                script.queue.clear();
                output(Event::Speaking(0.));
                output(Event::Phase(Phase::Listening));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_setting_that_needs_a_new_session_shows_one() {
        let (bus, events) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let demo = std::thread::spawn(move || run(rx, bus, Options::default()));
        let until = |wanted: Phase| loop {
            match events.recv_timeout(Duration::from_secs(5)).unwrap() {
                crate::Msg::Event(Event::Phase(phase)) if phase == wanted => break,
                _ => {}
            }
        };
        tx.send(Intent::Start).unwrap();
        until(Phase::Listening);
        let next = Options {
            instructions: "Keep it short.".into(),
            ..Options::default()
        };
        tx.send(Intent::Apply(Box::new(next))).unwrap();
        until(Phase::Connecting);
        until(Phase::Listening);
        tx.send(Intent::Quit).unwrap();
        demo.join().unwrap();
    }
    #[test]
    fn restyling_keeps_the_answer() {
        let mut s = Script::default();
        s.ask("Fix the limit", Pace::Balanced);
        let first = s.text.clone();
        s.ask("Make it bigger", Pace::Balanced);
        s.ask("Make it red", Pace::Balanced);
        let reply = s.queue.iter().find_map(|(_, event)| match event {
            Event::Draw(Draw::Text {
                text, size, colour, ..
            }) => Some((text, size, colour)),
            _ => None,
        });
        let Some((text, size, colour)) = reply else {
            panic!("missing reply")
        };
        assert_eq!(text, &first);
        assert_eq!(*size, Some(34.));
        assert!(matches!(colour, Some([1., _, _, _])));
    }
}
