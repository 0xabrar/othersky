//! Plasma can grant a single stream spanning the desktop without a position.
use super::Failure::{self, Selection};
use othersky_core::Share;
use othersky_wlr::{Display, Monitor};
use std::sync::Mutex;

pub struct Workspace {
    display: Mutex<Display>,
    outputs: Vec<Monitor>,
    primary: Option<String>,
    pub output: Monitor,
    pub stream: [i32; 4],
}

impl Workspace {
    pub(super) fn open(
        size: [i32; 2],
        position: Option<(i32, i32)>,
        share: &Share,
    ) -> Result<Self, Failure> {
        let display = Display::open().map_err(|_| Selection)?;
        let outputs = display.monitors();
        let primary = display.state.primary.clone();
        let choice = match share {
            Share::One(id) => outputs.iter().map(|m| &m.name).find(|name| *name == id),
            Share::Primary => None,
        };
        let (output, stream) = locate(
            &outputs,
            choice.or(primary.as_ref()).map(String::as_str),
            size,
        )?;
        if position.is_some_and(|(x, y)| [x, y] != stream[..2]) {
            return Err(Selection);
        }
        Ok(Self {
            primary,
            display: Mutex::new(display),
            output: output.clone(),
            stream,
            outputs,
        })
    }

    // Never reuse a crop after a rearrangement, even if the stream size stayed the same.
    pub fn check(&self) -> Result<(), Failure> {
        let mut display = self.display.lock().unwrap();
        display.sync().map_err(|_| Selection)?;
        let outputs = display.monitors();
        if !outputs.iter().any(|m| m.name == self.output.name) {
            return Err(Failure::Unplugged);
        }
        if outputs != self.outputs || display.state.primary != self.primary {
            return Err(Selection);
        }
        Ok(())
    }
}

fn locate<'a>(
    outputs: &'a [Monitor],
    selected: Option<&str>,
    size: [i32; 2],
) -> Result<(&'a Monitor, [i32; 4]), Failure> {
    let main = match outputs {
        [one] => one,
        _ => outputs
            .iter()
            .find(|m| Some(m.name.as_str()) == selected)
            .ok_or(Selection)?,
    };
    if outputs
        .iter()
        .any(|m| m.rect.iter().any(|n| n.unsigned_abs() > 1_000_000))
    {
        return Err(Selection);
    }
    let [mut left, mut top, w, h] = main.rect;
    let (mut right, mut bottom) = (left + w, top + h);
    for m in outputs {
        let [x, y, w, h] = m.rect;
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + w);
        bottom = bottom.max(y + h);
    }
    if size[0].abs_diff(right - left) <= 2
        && size[1].abs_diff(bottom - top) <= 2
        && main.rect[0] + w <= left + size[0]
        && main.rect[1] + h <= top + size[1]
    {
        Ok((main, [left, top, size[0], size[1]]))
    } else if main.rect[2..] == size && outputs.iter().filter(|m| m.rect[2..] == size).count() == 1
    {
        Ok((main, main.rect))
    } else {
        Err(Selection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, rect: [i32; 4]) -> Monitor {
        Monitor {
            global: 1,
            name: name.into(),
            rect,
            mode: [1280, 720],
            scale: 1,
            transform: 0,
        }
    }

    #[test]
    fn locate_only_the_chosen_screen() {
        let outputs = [
            monitor("left", [-1280, 0, 1280, 720]),
            monitor("right", [0, 0, 853, 480]),
        ];
        let (selected, bounds) = locate(&outputs, Some("right"), [2134, 720]).unwrap();
        assert_eq!(selected.name, "right");
        assert_eq!(bounds, [-1280, 0, 2134, 720]);
        assert_eq!(
            locate(&outputs, Some("right"), [853, 480]).unwrap().1,
            [0, 0, 853, 480]
        );
        assert!(locate(&outputs, None, [2133, 720]).is_err());
        assert!(locate(&outputs, Some("left"), [853, 480]).is_err());
        assert!(locate(&outputs, Some("right"), [2136, 720]).is_err());
        assert!(locate(&outputs, Some("right"), [2132, 720]).is_err());
        assert_eq!(
            locate(&outputs[..1], None, [1280, 720]).unwrap().1,
            outputs[0].rect
        );
    }

    #[test]
    fn identical_outputs_need_the_whole_workspace() {
        let outputs = [
            monitor("a", [0, 0, 1280, 720]),
            monitor("b", [1280, 0, 1280, 720]),
        ];
        assert!(locate(&outputs, Some("b"), [1280, 720]).is_err());
        assert_eq!(
            locate(&outputs, Some("b"), [2560, 720]).unwrap().0.name,
            "b"
        );
    }
}
