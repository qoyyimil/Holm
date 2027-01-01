//! Bluetooth headphones and speakers that connect or disconnect.

use crate::post::{News, Post};
use crate::wait::wait;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothMajorClass};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows_collections::IIterable;

/// Kept by Windows in the device's PnP node (DEVPKEY_Bluetooth_Battery).
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const LIMIT: Duration = Duration::from_secs(3);

pub struct Change {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}

enum Seen {
    Added(String, String, Option<GUID>),
    Removed(String),
    /// The initial list is done; only what comes after this is news.
    Ready,
    /// Watcher n stopped; if we didn't ask for it, Bluetooth may have been turned off.
    Stopped(u32),
    Switch(bool),
}

/// The switch in the settings; off means nothing runs.
#[derive(Clone)]
pub struct Bluetooth(Sender<Seen>);

impl Bluetooth {
    pub fn start(post: Post) -> Self {
        let (tx, rx) = channel();
        let events = tx.clone();
        std::thread::spawn(move || run(rx, events, post));
        Self(tx)
    }
    pub fn switch(&self, on: bool) {
        let _ = self.0.send(Seen::Switch(on));
    }
}

fn run(rx: Receiver<Seen>, tx: Sender<Seen>, post: Post) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut watcher: Option<DeviceWatcher> = None;
    let mut there: HashMap<String, String> = HashMap::new();
    let mut ready = false;
    let mut turn = 0;
    while let Ok(seen) = rx.recv() {
        match seen {
            Seen::Switch(on) if on != watcher.is_some() => {
                if let Some(w) = watcher.take() {
                    let _ = w.Stop();
                }
                (ready, there) = (false, HashMap::new());
                turn += 1;
                if on {
                    watcher = watch(&tx, turn).ok();
                }
            }
            Seen::Stopped(n) if n == turn && watcher.is_some() => {
                std::thread::sleep(Duration::from_secs(30));
                (ready, there) = (false, HashMap::new());
                turn += 1;
                watcher = watch(&tx, turn).ok();
            }
            Seen::Switch(_) | Seen::Stopped(_) => {}
            Seen::Ready => ready = true,
            Seen::Added(id, name, container) => {
                let new = there.insert(id.clone(), name.clone()).is_none();
                if ready && new && is_audio(&id) {
                    let battery = container.and_then(|c| battery(&c).ok().flatten());
                    post.send(News::Bluetooth(Change { name, connected: true, battery }));
                }
            }
            Seen::Removed(id) => {
                if let Some(name) = there.remove(&id) {
                    if is_audio(&id) {
                        post.send(News::Bluetooth(Change { name, connected: false, battery: None }));
                    }
                }
            }
        }
    }
}

/// Ask Windows to report when a device connects or disconnects. Nothing polls.
fn watch(tx: &Sender<Seen>, turn: u32) -> Result<DeviceWatcher> {
    let all = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
    // Without the "paired" condition Windows also scans the radio and headphone audio stutters.
    let aqs = format!("({all}) AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True");
    let props: IIterable<HSTRING> = vec![HSTRING::from(CONTAINER)].into();
    let w = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from(aqs),
        &props,
        DeviceInformationKind::AssociationEndpoint,
    )?;
    let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
    w.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, d| {
        let d = d.ok()?;
        let container = d.Properties()?.Lookup(&HSTRING::from(CONTAINER)).and_then(|v| v.cast::<IPropertyValue>()?.GetGuid()).ok();
        let _ = a.send(Seen::Added(d.Id()?.to_string(), d.Name()?.to_string(), container));
        Ok(())
    }))?;
    w.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, d| {
        let _ = b.send(Seen::Removed(d.ok()?.Id()?.to_string()));
        Ok(())
    }))?;
    // Windows only sends later Added and Removed events when Updated is listened to as well.
    w.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| Ok(())))?;
    w.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
        let _ = c.send(Seen::Ready);
        Ok(())
    }))?;
    let d = tx.clone();
    w.Stopped(&TypedEventHandler::new(move |_, _| {
        let _ = d.send(Seen::Stopped(turn));
        Ok(())
    }))?;
    w.Start()?;
    Ok(w)
}

fn is_audio(id: &str) -> bool {
    let class = || -> Result<BluetoothMajorClass> {
        wait(BluetoothDevice::FromIdAsync(&HSTRING::from(id))?, LIMIT)?.ClassOfDevice()?.MajorClass()
    };
    class().is_ok_and(|c| c == BluetoothMajorClass::AudioVideo)
}

fn battery(container: &GUID) -> Result<Option<u8>> {
    let aqs = HSTRING::from(format!("System.Devices.ContainerId:=\"{{{container:?}}}\""));
    let props: IIterable<HSTRING> = vec![HSTRING::from(BATTERY)].into();
    let nodes = wait(
        DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&aqs, &props, DeviceInformationKind::Device)?,
        LIMIT,
    )?;
    Ok(nodes.into_iter().find_map(|n| {
        let v = n.Properties().ok()?.Lookup(&HSTRING::from(BATTERY)).ok()?.cast::<IPropertyValue>().ok()?;
        v.GetUInt8().ok().filter(|b| *b <= 100)
    }))
}
