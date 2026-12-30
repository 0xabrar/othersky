//! What Skydive may not touch. The app knows its own windows, `hands` asks before every click and key.

/// Why an action was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffLimits {
    /// Terminals are blocked, because typing there can do anything.
    Terminal,
    /// Personal and Account, yes or no questions, and the box the person types in.
    JustYou,
}

/// Answered by the app, from any thread, and never slow. Othersky's other windows and settings are
/// allowed: Skydive may open and change them.
pub trait Limits: Send + Sync {
    /// Whether only the person may press here. In desktop pixels.
    fn private_at(&self, at: [i32; 2]) -> bool;
    /// Whether keys pressed now would land in something only the person may use.
    fn private_keys(&self) -> bool;
    /// The middle of the small sky, in desktop pixels, so Skydive can be told where it is.
    fn sky(&self) -> Option<[i32; 2]> {
        None
    }
    /// Whether othersky's settings lie here, over whatever the desktop says is below.
    fn settings_at(&self, _: [i32; 2]) -> bool {
        false
    }
    /// Skydive is about to press or let go of a mouse button here.
    fn pressing(&self, _: [i32; 2]) {}
}
