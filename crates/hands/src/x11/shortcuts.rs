use super::*;

impl X11 {
    fn atom(&self, name: &[u8]) -> Result<Atom> {
        Ok(self.conn.intern_atom(false, name)?.reply()?.atom)
    }
    fn property(&self, name: &[u8], kind: AtomEnum) -> Result<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, self.root, self.atom(name)?, kind, 0, 4096)?
            .reply()?;
        Ok(reply.value32().into_iter().flatten().collect())
    }
    fn cardinal(&self, name: &[u8]) -> Result<u32> {
        self.property(name, AtomEnum::CARDINAL)?
            .first()
            .copied()
            .ok_or_else(|| anyhow::anyhow!("No desktop information"))
    }
    pub(super) fn shortcut(&self, name: &str) -> Result<()> {
        let (hint, value) = match name.to_ascii_lowercase().as_str() {
            "spotlight" | "spotlight_window" => (
                self.atom(b"_GNOME_PANEL_ACTION")?,
                self.atom(b"_GNOME_PANEL_ACTION_RUN_DIALOG")?,
            ),
            "show_desktop" => (self.atom(b"_NET_SHOWING_DESKTOP")?, 1),
            direction @ ("space_left" | "space_right") => {
                let current = self.cardinal(b"_NET_CURRENT_DESKTOP")?;
                let count = self.cardinal(b"_NET_NUMBER_OF_DESKTOPS")?;
                let next =
                    current.checked_add_signed(if direction == "space_left" { -1 } else { 1 });
                let Some(next) = next.filter(|i| *i < count) else {
                    bail!("No adjacent desktop")
                };
                (self.atom(b"_NET_CURRENT_DESKTOP")?, next)
            }
            _ => bail!("Unknown desktop shortcut"),
        };
        let supported = self
            .property(b"_NET_SUPPORTED", AtomEnum::ATOM)?
            .contains(&hint);
        if !supported && name.to_ascii_lowercase().starts_with("spotlight") {
            return launcher(false);
        }
        ensure!(supported, "Window manager does not support this shortcut");
        let event = ClientMessageEvent::new(32, self.root, hint, [value, 0, 0, 0, 0]);
        self.conn
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?
            .check()?;
        Ok(())
    }
}
