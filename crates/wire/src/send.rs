use super::Broken;
use othersky_core::{Abilities, Layout, Options, Outcome, Thinking, log};
use serde_json::{Value, json};
use uuid::Uuid;

pub struct Offer<'a> {
    pub options: &'a Options,
    pub layout: &'a Layout,
    pub abilities: Abilities,
    pub own_pointer: bool,
    pub planner: bool,
}
impl Offer<'_> {
    pub fn body(&self, sdp: &str) -> Value {
        self.body_with_sky(sdp, None)
    }
    pub fn body_with_sky(&self, sdp: &str, sky: Option<[f32; 2]>) -> Value {
        let [w, h] = self.layout.size;
        let place = sky.map_or_else(String::new, |[x, y]| format!(" near ({x:.0},{y:.0})"));
        let abilities = self.abilities;
        let pointer = if !abilities.input {
            "You can look and draw, but cannot click or type."
        } else if self.own_pointer {
            "Your pointer is the chubby black arrow with a white edge. The other pointer is the person's."
        } else {
            "You move the person's normal mouse pointer."
        };
        let shortcuts = if abilities.input {
            "- Shortcuts use Ctrl, not cmd. The option key is Alt, and cmd is the Super key.\n\
             - The spotlight shortcut opens the app launcher, if this desktop has one. Look for it on the screen before you type.\n"
        } else {
            ""
        };
        let mut context = include_str!("context.md")
            .replace(
                "{input}",
                if abilities.input {
                    "use the mouse and keyboard, "
                } else {
                    ""
                },
            )
            .replace("{pointer}", pointer)
            .replace("{shortcuts}", shortcuts)
            .replace(
                "{protected}",
                if abilities.input && abilities.knows_windows {
                    "Terminals, your"
                } else {
                    "Your"
                },
            )
            .replace("{size}", &format!("{w}x{h}"))
            .replace("{screens}", &format!("screen 1 [0, 0, {w}, {h}]"))
            .replace("{sky}", &place);
        if self.planner {
            context.push_str("\n## Plans\n\nA message that starts with [Planner] is one step of a goal the person typed. Do that step and wait for the next. Spoken requests are answered as usual.\n")
        }
        if !self.options.instructions.trim().is_empty() {
            context.push_str("\n## From the person\n\n");
            context.extend(self.options.instructions.trim().chars().take(4000))
        }
        let effort = match self.options.thinking {
            Thinking::None => "none",
            Thinking::Low => "low",
            Thinking::Medium => "medium",
            Thinking::High => "high",
        };
        // The service rejects a Linux profile. The context corrects its Mac defaults.
        json!({"session":{"type":"skydive","context":context,"computer":{"platform":"macos","command_extensions":["hangup","confirm"],"reasoning_effort":effort,"timing":{"sleep_mode":"relative","client_monotonic":true,"client_action_freshness":true},"drawing":{"supported":["ink","annotations.clear"]}}},"transport":{"type":"webrtc","dcid":0,"sdp":sdp}})
    }
}
pub fn answer_sdp(body: &Value) -> Result<String, Broken> {
    body["transport"]["sdp"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .ok_or(Broken)
}
fn event_id() -> String {
    format!("evt_{}", Uuid::new_v4())
}
pub fn typed(text: &str) -> (String, String) {
    let id = event_id();
    log::words(|| format!("typed: {}", text.trim()));
    let msg = json!({"type":"input.text.append","event_id":id,"submission_id":Uuid::new_v4().to_string(),"source":"typed","text":text.trim()});
    (id, msg.to_string())
}
pub fn audio_clear() -> String {
    json!({"type":"audio_clear","event_id":event_id()}).to_string()
}
pub fn updated_notes(notes: &str) -> (String, String) {
    let prefix = "[Updated session context — apply for the rest of this session]:";
    if notes.trim().is_empty() {
        typed(&format!("{prefix} (cleared — no extra session notes)"))
    } else {
        typed(&format!("{prefix}\n{}", notes.trim()))
    }
}
pub fn results(done: &[(String, Outcome)], held: &[String], at_micros: u64) -> Option<String> {
    if done.is_empty() {
        return None;
    }
    for (id, _) in done.iter().filter(|(_, o)| *o == Outcome::Failed) {
        log::words(|| {
            let tail: String = id.chars().rev().take(5).collect();
            format!("we said [{tail}] failed")
        })
    }
    // Its own names for the keys. With "alt" or "control" it rejects the whole message, and then
    // never learns that the command worked.
    let held: Vec<_> = held
        .iter()
        .map(|name| match name.as_str() {
            "alt" => "option",
            "logo" => "cmd",
            other => other,
        })
        .collect();
    // The server rejects additional diagnostics, even on failures.
    let items:Vec<_>=done.iter().map(|(id,status)|match status{
 Outcome::Done=>json!({"command_id":id,"timestamp":at_micros,"status":"succeeded"}),
 Outcome::Failed=>json!({"command_id":id,"timestamp":at_micros,"status":"failed","code":"execution_failed"}),
 }).collect();
    Some(json!({"type":"computer.command.results","event_id":event_id(),"results":items,"held_modifiers":held}).to_string())
}

#[cfg(test)]
#[test]
fn context_matches_the_session() {
    let layout = Layout {
        size: [100, 200],
        epoch: 1,
        screen: othersky_core::Screen {
            name: "one".into(),
            id: "one".into(),
            desktop: [0, 0, 100, 200],
        },
    };
    let expected = include_str!("context-x11.txt");
    for bits in 0..32 {
        let abilities = Abilities {
            input: bits & 1 != 0,
            knows_windows: bits & 4 != 0,
            sees_person: bits & 8 != 0,
            tab_confirm: bits & 16 != 0,
        };
        let own_pointer = bits & 2 != 0;
        let body = Offer {
            layout: &layout,
            options: &Options::default(),
            planner: false,
            abilities,
            own_pointer,
        }
        .body_with_sky("offer", Some([32., 41.]));
        let context = body["session"]["context"].as_str().unwrap();
        if abilities == Abilities::X11 && own_pointer {
            assert_eq!(context, expected);
        }
        assert_eq!(
            context.split_once("## Working together").unwrap().1,
            expected.split_once("## Working together").unwrap().1
        );
        assert_eq!(
            context.contains("Terminals"),
            abilities.input && abilities.knows_windows
        );
        assert_eq!(
            context.contains("other pointer"),
            abilities.input && own_pointer
        );
        assert_eq!(
            context.contains("normal mouse pointer"),
            abilities.input && !own_pointer
        );
        assert_eq!(
            context.contains("use the mouse and keyboard"),
            abilities.input
        );
        assert_eq!(context.contains("spotlight"), abilities.input);
        assert_eq!(context.contains("cannot click or type"), !abilities.input);
        assert!(!context.contains('{'));
    }
}
