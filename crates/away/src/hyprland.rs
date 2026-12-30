//! The compositor also sees locks implemented inside the desktop shell.
use super::{Event, Sender};
use std::{thread, time::Duration};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};

mod protocol {
    use wayland_client;
    mod __interfaces {
        wayland_scanner::generate_interfaces!("src/hyprland-lock-notify-v1.xml");
    }
    use __interfaces::*;
    wayland_scanner::generate_client_code!("src/hyprland-lock-notify-v1.xml");
}
use protocol::{
    hyprland_lock_notification_v1::{
        self as notification, HyprlandLockNotificationV1 as Notification,
    },
    hyprland_lock_notifier_v1::HyprlandLockNotifierV1 as Notifier,
};

struct Watch {
    tx: Sender,
    locked: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Watch {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(Watch: ignore Notifier);
impl Dispatch<Notification, ()> for Watch {
    fn event(
        s: &mut Self,
        _: &Notification,
        event: notification::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.locked = matches!(event, notification::Event::Locked);
        let _ = s.tx.send(Event::Compositor(s.locked));
    }
}

fn listen(tx: &Sender) -> anyhow::Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Watch>(&conn)?;
    let q = queue.handle();
    let Ok(manager) = globals.bind::<Notifier, _, _>(&q, 1..=1, ()) else {
        return Ok(());
    };
    let mut state = Watch {
        tx: tx.clone(),
        locked: false,
    };
    let _notification = manager.get_lock_notification(&q, ());
    // A newly bound client gets an immediate event only when already locked.
    queue.roundtrip(&mut state)?;
    if !state.locked {
        tx.send(Event::Compositor(false))?;
    }
    while !tx.is_closed() {
        queue.blocking_dispatch(&mut state)?;
    }
    Ok(())
}

pub(super) fn watch(tx: Sender) {
    thread::spawn(move || {
        while !tx.is_closed() && listen(&tx).is_err() {
            thread::sleep(Duration::from_secs(2));
        }
    });
}
