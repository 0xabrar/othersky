use anyhow::Result;

use x11rb::{
    protocol::{xinput as xi, xproto::*, xtest},
    rust_connection::RustConnection,
};

/// Lets go of keys and buttons that an earlier copy of the app still held when it was killed.
pub fn release_leftovers(c: &RustConnection, root: Window) -> Result<()> {
    reset(c, root).map(|_| ())
}

pub(super) fn reset(c: &RustConnection, root: Window) -> Result<u8> {
    xi::xi_query_version(c, 2, 1)?.reply()?;
    let client = xi::xi_get_client_pointer(c, 0)?.reply()?;
    let devices = xi::xi_query_device(c, 0u16)?.reply()?.infos;
    let pointer = devices
        .iter()
        .find(|d| {
            d.type_ == xi::DeviceType::MASTER_POINTER
                && (!client.set || d.deviceid == client.deviceid)
        })
        .ok_or_else(|| anyhow::anyhow!("No master pointer"))?;
    let master = pointer.deviceid;
    let keyboard = pointer.attachment;

    // XTEST survives a killed process. Inspect only our master pair's virtual devices.
    let mut mouse = None;
    for device in devices {
        if ![master, keyboard].contains(&device.attachment)
            || !device.name.windows(5).any(|s| s == b"XTEST")
        {
            continue;
        }

        let id = u8::try_from(device.deviceid)?;
        if device.attachment == master {
            mouse = Some(id);
        }
        xi::open_device(c, id)?.reply()?;
        for class in xi::query_device_state(c, id)?.reply()?.classes {
            let (event, bits) = match class.data {
                xi::InputStateData::Key(k) => (KEY_RELEASE_EVENT, k.keys.to_vec()),
                xi::InputStateData::Button(b) => (BUTTON_RELEASE_EVENT, b.buttons.to_vec()),
                _ => continue,
            };
            for code in 1..=255u8 {
                if bits
                    .get(usize::from(code / 8))
                    .is_some_and(|b| b & (1 << (code % 8)) != 0)
                {
                    xtest::fake_input(c, event, code, 0, root, 0, 0, 0)?.check()?;
                }
            }
        }
        xi::close_device(c, id)?.check()?;
    }
    mouse.ok_or_else(|| anyhow::anyhow!("No XTEST pointer"))
}

/// Raw XInput and XTEST both use physical button codes. X applies the
/// device map, then the master map. Either can change between clicks.
pub fn physical_button(c: &RustConnection, mouse: u16, logical: u8) -> Result<u8> {
    fn reverse(map: &[u8], button: u8) -> Result<u8> {
        let index = map
            .iter()
            .position(|&b| b == button)
            .ok_or_else(|| anyhow::anyhow!("Mouse button unavailable"))?;
        Ok(u8::try_from(index + 1)?)
    }

    let master = c.get_pointer_mapping()?;
    let device = xi::get_device_button_mapping(c, mouse.try_into()?)?;
    let code = reverse(&master.reply()?.map, logical)?;
    reverse(&device.reply()?.map, code)
}
