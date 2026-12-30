use super::*;

impl X11 {
    fn is_terminal(&self, w: Window) -> Result<bool> {
        let class = self
            .conn
            .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 4096)?
            .reply()?;
        Ok(class
            .value
            .split(|b| *b == 0)
            .any(|s| std::str::from_utf8(s).is_ok_and(|s| self.terminals.has(s))))
    }

    pub(super) fn check_windows(&self, mut w: Window, point: Option<[i32; 2]>) -> Result<()> {
        for _ in 0..64 {
            if w == 0 || (point.is_none() && w == self.root) {
                return Ok(());
            }
            if w != self.root && self.is_terminal(w)? {
                return Err(denied(OffLimits::Terminal));
            }
            w = if let Some([x, y]) = point {
                self.conn
                    .translate_coordinates(self.root, w, x.try_into()?, y.try_into()?)?
                    .reply()?
                    .child
            } else {
                self.conn.query_tree(w)?.reply()?.parent
            };
        }
        bail!("Could not verify input target")
    }

    pub(super) fn check_focus(&self, focus: Window) -> Result<()> {
        if focus == 1 || focus == self.root {
            self.check_windows(self.root, Some(self.position()?.map(|v| v as i32)))
        } else {
            self.check_windows(focus, None)
        }
    }
}
