//! Something only the person can allow.
use super::*;

/// The question the person has to answer.
pub(super) struct Asked {
    pub id: String,
    /// No answer by then is a no.
    pub until: Instant,
    /// Where it is, and since when it stands still there.
    pub shown: Option<(Instant, [f32; 4])>,
    pub escapes: Escapes,
}
impl Asked {
    /// Nobody can mean something that only just came, or moved.
    const STILL: Duration = ms(800);
}

impl App {
    pub(super) fn ask(&mut self, question: Question) {
        self.close();
        self.dismiss();
        // The question goes where a notice would be.
        self.dismiss_notice();
        self.set(Activity::Waiting(Asked {
            id: question.id.clone(),
            until: self.now + Duration::from_secs_f32(crate::question::TIME),
            shown: None,
            escapes: Escapes::default(),
        }));
        self.push(Do::Ask {
            question,
            keys: self.choice_keys,
        })
    }
    /// Takes the question away without an answer.
    pub(super) fn dismiss(&mut self) {
        self.put_away(false)
    }
    pub(super) fn put_away(&mut self, yes: bool) {
        self.clicked = None;
        if self.asking() {
            self.set(Activity::Listening);
            self.push(Do::PutAway {
                yes,
                keys: self.choice_keys,
            })
        }
    }
    /// Nobody can say yes to what can't be seen, or when the time is over.
    pub(super) fn answer(&mut self, yes: bool, up: bool, by: AnswerBy) {
        let Some(asked) = self.asked() else { return };
        let (id, yes) = (asked.id.clone(), yes && up && self.now < asked.until);
        self.put_away(yes);
        self.push(Do::Answer { id, yes, by })
    }
    pub(super) fn shown(&mut self, id: String, bounds: [f32; 4]) {
        let now = self.now;
        if let Some(asked) = self.asked_mut().filter(|q| q.id == id) {
            if asked.shown.is_none_or(|(_, old)| old != bounds) {
                asked.shown = Some((now, bounds))
            }
            self.push(Do::QuestionAt(bounds))
        }
    }
    pub(super) fn choice_key(&mut self, yes: bool, up: bool) {
        let still = self
            .asked()
            .and_then(|q| q.shown)
            .is_some_and(|(since, _)| self.now.duration_since(since) >= Asked::STILL);
        if self.choice_keys && still && self.panes.open == Pane::Closed && !self.choosing() {
            let by = if yes {
                AnswerBy::TabOrClick
            } else {
                AnswerBy::Escape
            };
            self.answer(yes, up, by)
        }
    }
    pub(super) fn confirm(
        &mut self,
        id: String,
        down: Instant,
        press: Option<Option<Instant>>,
        up: bool,
    ) {
        let shown = self.asked().filter(|q| q.id == id).and_then(|q| q.shown);
        let Some((since, _)) = shown else { return };
        let press = if self.choice_keys {
            self.clicked.take()
        } else {
            match press {
                Some(theirs) => matching(down, theirs),
                None => Some(down),
            }
        };
        if fresh(since + Asked::STILL, down, press, self.now) {
            self.answer(true, up, AnswerBy::TabOrClick)
        }
    }
}
