//! Who has the pointer: the person, or othersky while it works.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Owner {
    #[default]
    Person,
    Othersky {
        aim: [f32; 2],
    },
}

impl Owner {
    // Current    Next         Normal cursor / Borrowed
    // Person     Person       unchanged
    // Person     Othersky     hide / true
    // Othersky   Othersky     update aim only
    // Othersky   Person       show / false
    pub fn transition(
        &mut self,
        next: Self,
        change: impl FnOnce(bool) -> Result<()>,
    ) -> Result<()> {
        match (*self, next) {
            (Self::Person, Self::Othersky { .. }) => change(true)?,
            (Self::Othersky { .. }, Self::Person) => change(false)?,
            _ => {}
        }
        *self = next;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Cursor {
    pub owner: Owner,
    pub notify: Option<Notify>,
}

impl Cursor {
    pub fn aim(&self) -> Option<[f32; 2]> {
        match self.owner {
            Owner::Person => None,
            Owner::Othersky { aim } => Some(aim),
        }
    }

    fn emit(&self, event: Event) {
        if let Some(notify) = &self.notify {
            notify(event)
        }
    }

    pub fn point(&self, layout: &Layout, at: [f32; 2], ms: u64) {
        if let Some(to) = layout.to_picture(at) {
            self.emit(Event::Pointer { to, ms })
        }
    }
    pub fn follow(&self, layout: &Layout, at: [f32; 2]) {
        if let Some(at) = layout.to_picture(at) {
            self.emit(Event::PointerAt(at))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_of_owner_switch_the_cursor() -> Result<()> {
        use Owner::*;
        let mut owner = Owner::default();
        let mut changes = Vec::new();
        for next in [
            Person,
            Othersky { aim: [10., 20.] },
            Othersky { aim: [40., 50.] },
            Person,
            Person,
            Othersky { aim: [80., 90.] },
            Person,
        ] {
            owner.transition(next, |ours| {
                changes.push(ours);
                Ok(())
            })?;
            assert_eq!(owner, next);
        }
        assert_eq!(changes, [true, false, true, false]);
        Ok(())
    }

    #[test]
    fn failed_hide_keeps_the_person_in_control() {
        let mut owner = Owner::default();
        assert!(
            owner
                .transition(Owner::Othersky { aim: [0.; 2] }, |_| bail!("hide"))
                .is_err()
        );
        assert_eq!(owner, Owner::Person);
    }
}
