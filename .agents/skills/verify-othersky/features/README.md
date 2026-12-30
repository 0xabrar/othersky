# What to verify

The features a person would miss first. Each page says what it is, how a person gets to it, how to do it here, and what proves it.

Before every page: a session from [Launch](../SKILL.md#launch), signed in and on unless the page says off, with `x11`, `skill`, `home` and `proof` set. Run `"$skill/doctor.sh"` once. Start a new session between two pages, unless the page says it can go on.

Rules for all pages:

- Commands are exact. Positions are for the 1920×1080 test desktop with fresh settings.
- Look at a picture before you trust a position in othersky's own windows.
- Wait for a line in `$home/live` or `$home/events`, not for a fixed time.
- Name each picture after the page and the step.
- If you can't reach something, say what you tried and what was missing. Never count it as proven because another way in worked.

## Pages

- [Turn it on and off](turn-on-and-off.md)
- [Skydive uses your apps](skydive-at-work.md)
- [Questions and private pages](questions-and-privacy.md)
- [Settings](settings.md)
- [Shortcuts](shortcuts.md)

## A new page

One H1, a sentence on what the person gets, then these four H2s in this order: `Sub-features`, `How to get to it (user POV)`, `Driving it with x11.sh`, `Gotchas`. No code details, only what a person does and what you can see.
