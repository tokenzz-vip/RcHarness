//! Dedicated message-only window. Unrecognised devices stop at RID_HEADER.
//! A verified Xiaomi F5 hold can request a temporary repeat filter.
use super::{
    Event, Readers,
    decode::{Buttons, Family},
    device::{self, Collection, G10Accessory},
    google::{SAMPLE_READY, STALE},
    xiaomi::RepeatFilter,
};
use rcharness_core::tr_format;
use rcharness_core::{gestures::Input, model::Remote};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::Ordering,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{KeyboardAndMouse::VK_F5, *},
            WindowsAndMessaging::*,
        },
    },
    core::{Error, PCWSTR, w},
};

pub(super) struct Worker {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        remote: &'static Remote,
        family: Family,
        send: Sender<Event>,
        readers: Readers,
    ) -> Result<Self, String> {
        static OWNER: Mutex<()> = Mutex::new(());
        let (ready, wait) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("remote-hid".into())
            .spawn(move || {
                let Ok(_guard) = OWNER.try_lock() else {
                    let _ = ready.send(Err("已有遥控器输入监听器".into()));
                    return;
                };
                let window = match Window::register(family) {
                    Ok(window) => window,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let id = unsafe { GetCurrentThreadId() };
                if ready.send(Ok(id)).is_ok() {
                    Listener::new(remote, family, send, readers).run(window.0, id);
                }
            })
            .map_err(|e| e.to_string())?;
        let id = wait.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            id,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(worker) = self.thread.take() {
            if !worker.is_finished() {
                let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            }
            let _ = worker.join();
        }
    }
}

struct Window(HWND, Vec<RAWINPUTDEVICE>);

impl Window {
    fn register(family: Family) -> Result<Self, String> {
        let size = size_of::<RAWINPUTDEVICE>() as u32;
        // Only one receiver per top-level collection is allowed in a process.
        // Refuse to replace another window's registrations (including GPUI).
        let mut count = 0;
        unsafe {
            if GetRegisteredRawInputDevices(None, &mut count, size) == u32::MAX {
                return Err(Error::from_thread().to_string());
            }
            let mut existing = vec![RAWINPUTDEVICE::default(); count as usize];
            if count > 0
                && GetRegisteredRawInputDevices(Some(existing.as_mut_ptr()), &mut count, size)
                    == u32::MAX
            {
                return Err(Error::from_thread().to_string());
            }
            if existing.iter().any(|entry| {
                family.classes().iter().any(|&(page, usage)| {
                    entry.usUsagePage == page
                        && (entry.usUsage == usage || entry.dwFlags.contains(RIDEV_PAGEONLY))
                })
            }) {
                return Err("当前进程已有窗口注册了相同的 Raw Input 设备类型".into());
            }

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .map_err(|e| e.to_string())?;
            let devices: Vec<_> = family
                .classes()
                .iter()
                .map(|&(page, usage)| RAWINPUTDEVICE {
                    usUsagePage: page,
                    usUsage: usage,
                    dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                    hwndTarget: hwnd,
                })
                .collect();
            if let Err(error) = RegisterRawInputDevices(&devices, size) {
                let _ = DestroyWindow(hwnd);
                return Err(error.to_string());
            }
            Ok(Self(hwnd, devices))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        for item in &mut self.1 {
            item.hwndTarget = HWND::default();
            item.dwFlags = RIDEV_REMOVE;
        }
        unsafe {
            let _ = RegisterRawInputDevices(&self.1, size_of::<RAWINPUTDEVICE>() as u32);
            let _ = DestroyWindow(self.0);
        }
    }
}

const MODEL_READY: u32 = WM_APP + 1;

struct ModelResult {
    address: u64,
    generation: u64,
    model: Option<String>,
}

struct Listener {
    remote: &'static Remote,
    family: Family,
    send: Sender<Event>,
    active: HashMap<usize, Collection>,
    readers: Readers,
    accessories: HashMap<usize, G10Accessory>,
    battery: Option<u8>,
    sampled: HashMap<usize, Instant>,
    pending: HashMap<usize, (u64, u64, Collection)>,
    buttons: Buttons,
    f5_filter: Option<RepeatFilter>,
    generation: u64,
    model_tx: Sender<ModelResult>,
    model_rx: Receiver<ModelResult>,
}

impl Listener {
    fn new(remote: &'static Remote, family: Family, send: Sender<Event>, readers: Readers) -> Self {
        let (model_tx, model_rx) = mpsc::channel();
        Self {
            remote,
            family,
            send,
            active: HashMap::new(),
            readers,
            accessories: HashMap::new(),
            battery: None,
            sampled: HashMap::new(),
            pending: HashMap::new(),
            buttons: Buttons::default(),
            f5_filter: None,
            generation: 0,
            model_tx,
            model_rx,
        }
    }

    fn run(&mut self, hwnd: HWND, thread_id: u32) {
        self.discover(thread_id);
        if self.family == Family::G10 {
            // Windows can publish the battery property after HID arrives.
            // This reads local PnP metadata only, never a voice service.
            unsafe { SetTimer(Some(hwnd), 1, 30_000, None) };
        }
        let mut msg = MSG::default();
        loop {
            match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
                0 => break,
                -1 => {
                    let _ = self
                        .send
                        .send(Event::Error(Error::from_thread().to_string()));
                    break;
                }
                _ => {}
            }
            match msg.message {
                WM_INPUT if msg.hwnd == hwnd => self.input(HRAWINPUT(msg.lParam.0 as _)),
                WM_INPUT_DEVICE_CHANGE if msg.hwnd == hwnd => {
                    let handle = HANDLE(msg.lParam.0 as _);
                    match msg.wParam.0 as u32 {
                        GIDC_ARRIVAL => self.arrive(handle, thread_id),
                        GIDC_REMOVAL => self.remove(handle.0 as usize),
                        _ => {}
                    }
                }
                MODEL_READY => self.confirm_models(),
                SAMPLE_READY => self.sample(hwnd, msg.wParam.0),
                WM_TIMER if msg.hwnd == hwnd && self.family == Family::G10 => {
                    self.refresh_g10(G10Accessory::battery);
                }
                WM_TIMER if msg.hwnd == hwnd => self.watchdog(hwnd, msg.wParam.0),
                _ => {}
            }
            // The built-in window procedure provides the required WM_INPUT cleanup.
            unsafe { DispatchMessageW(&msg) };
        }
        for handle in self.active.keys().copied().collect::<Vec<_>>() {
            self.remove(handle);
        }
    }

    fn discover(&mut self, thread_id: u32) {
        let Some(handles) = device::handles() else {
            let _ = self
                .send
                .send(Event::Error("无法枚举遥控器输入设备".into()));
            return;
        };
        for handle in handles {
            self.arrive(handle, thread_id);
        }
    }

    fn arrive(&mut self, handle: HANDLE, thread_id: u32) {
        let id = handle.0 as usize;
        if self.active.contains_key(&id) || self.pending.contains_key(&id) {
            return;
        }
        let Some((_, candidate)) = device::inspect(handle, std::slice::from_ref(self.remote))
        else {
            return;
        };
        let Some(address) = candidate.address.filter(|_| self.family == Family::Xiaomi) else {
            if let Some((address, path)) = candidate.google_reader {
                self.readers
                    .google
                    .attach(id, thread_id, self.remote, address, path);
            }
            if let Some(accessory) = candidate.g10 {
                self.accessories.insert(id, accessory);
            }
            self.activate(id, candidate.collection);
            return;
        };
        if let Some(&(_, generation, _)) = self.pending.values().find(|(a, _, _)| *a == address) {
            self.pending
                .insert(id, (address, generation, candidate.collection));
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        let sender = self.model_tx.clone();
        // Pair the result to this arrival. Removal and reconnection can reuse the handle.
        self.pending
            .insert(id, (address, generation, candidate.collection));
        if let Err(error) = thread::Builder::new()
            .name("remote-model".into())
            .spawn(move || {
                let model = device::read_model(address).ok();
                if sender
                    .send(ModelResult {
                        address,
                        generation,
                        model,
                    })
                    .is_ok()
                {
                    let _ =
                        unsafe { PostThreadMessageW(thread_id, MODEL_READY, WPARAM(0), LPARAM(0)) };
                }
            })
        {
            self.pending.remove(&id);
            let _ = self.send.send(Event::Error(error.to_string()));
        }
    }

    fn confirm_models(&mut self) {
        while let Ok(result) = self.model_rx.try_recv() {
            let matches = self
                .family
                .matches(self.remote, true, result.model.as_deref());
            let handles: Vec<_> = self
                .pending
                .iter()
                .filter(|(_, (a, g, _))| *a == result.address && *g == result.generation)
                .map(|(&id, _)| id)
                .collect();
            if !handles.is_empty() && !matches && self.active.is_empty() {
                let _ = self.send.send(Event::Error(
                    "未确认所选遥控器的蓝牙型号，请检查选项并重新连接".into(),
                ));
            }
            for id in handles {
                if let Some((_, _, collection)) = self.pending.remove(&id)
                    && matches
                {
                    self.activate(id, collection);
                }
            }
        }
    }

    fn activate(&mut self, id: usize, collection: Collection) {
        if self.active.is_empty() {
            let _ = self.send.send(Event::Connected);
        }
        self.active.insert(id, collection);
        if self.family == Family::G10 {
            self.refresh_g10(G10Accessory::battery);
        }
    }

    fn refresh_g10(&mut self, read: impl FnOnce(G10Accessory) -> Option<u8>) {
        // The keyboard, consumer and system-control interfaces on one G10
        // are a single source. Never pick a battery or microphone at random.
        let mut devices = self.accessories.values().copied();
        let unique = devices
            .next()
            .filter(|first| devices.all(|other| other == *first));
        self.readers
            .g10
            .store(unique.map_or(0, |d| d.address), Ordering::Release);
        let battery = unique.and_then(read);
        if self.battery != battery {
            self.battery = battery;
            let _ = self.send.send(Event::Battery(battery));
        }
    }

    fn remove(&mut self, id: usize) {
        self.release_f5(id);
        self.pending.remove(&id);
        self.readers.google.remove(id);
        if self.accessories.remove(&id).is_some() {
            self.refresh_g10(G10Accessory::battery);
        }
        self.sampled.remove(&id);
        if self.active.remove(&id).is_none() {
            return;
        }
        let cancelled = self.buttons.remove(id);
        self.emit(cancelled);
        if self.active.is_empty() {
            let _ = self.send.send(Event::Disconnected);
        }
    }

    fn release_f5(&mut self, id: usize) {
        if self
            .f5_filter
            .as_ref()
            .is_some_and(|filter| filter.owner == id)
        {
            self.f5_filter = None;
        }
    }

    fn keyboard(&mut self, id: usize, event: RAWKEYBOARD) {
        let e0 = event.Flags & RI_KEY_E0 as u16 != 0;
        let Some(key) = self.family.keyboard_key(event.VKey, event.MakeCode, e0) else {
            return;
        };
        let pressed = event.Flags & RI_KEY_BREAK as u16 == 0;
        let keys = pressed.then_some(key).into_iter().collect();
        // Keep each physical key's press and break together even when the
        // keyboard layout changes or Windows reports VK 0 for Power.
        let slot = if (1..=0xff).contains(&event.MakeCode) {
            0x100 | (u16::from(e0) << 9) | event.MakeCode
        } else {
            event.VKey
        };
        let changes = self.buttons.report(id, slot, keys);
        if self.family == Family::Xiaomi && key == "options" && event.VKey == VK_F5.0 {
            if !pressed {
                self.release_f5(id);
            } else if changes.contains(&("options", Input::Down)) {
                match RepeatFilter::install(id, &self.readers.xiaomi_f5) {
                    Ok(filter) => self.f5_filter = Some(filter),
                    Err(e) => {
                        let _ = self.send.send(Event::Error(tr_format!(
                            "无法过滤小米语音键连发 · {e}",
                            "Could not suppress repeated Xiaomi voice input · {e}"
                        )));
                    }
                }
            }
        }
        // Extended Enter is the keypad Enter. Never suppress main Enter for it.
        let native =
            (pressed && !(e0 && event.VKey == 0x0d)).then_some(super::NativeKey(event.VKey));
        self.emit_with_native(changes, native);
    }

    fn emit(&self, changes: Vec<(&'static str, Input)>) {
        self.emit_with_native(changes, None);
    }

    fn emit_with_native(
        &self,
        changes: Vec<(&'static str, Input)>,
        native: Option<super::NativeKey>,
    ) {
        let at = Instant::now();
        for (key, input) in changes {
            if self.remote.supports(key) {
                let _ = self.send.send(Event::Button {
                    key,
                    input,
                    at,
                    native,
                });
            }
        }
    }

    // The HID read can block on a lost connection. Cancel on the message pump,
    // independently of the worker, before the long-press deadline.
    fn watchdog(&mut self, hwnd: HWND, id: usize) {
        if let Some(last) = self.sampled.get(&id) {
            if last.elapsed() < STALE {
                return;
            }
            self.sampled.remove(&id);
            let cancel = self.buttons.partial_report(id, 1, Default::default());
            self.emit(cancel);
        }
        let _ = unsafe { KillTimer(Some(hwnd), id) };
    }

    fn sample(&mut self, hwnd: HWND, id: usize) {
        let Some(report) = self.readers.google.take(id) else {
            return;
        };
        let Some(collection) = self.active.get(&id) else {
            return;
        };
        let keys = report.and_then(|r| {
            let decoded = collection.decode(self.family, &r)?;
            // A nonzero but unknown usage cannot establish a release. Voice
            // continues to use its own verified source.
            (!decoded.partial && !decoded.keys.contains("options")).then_some(decoded.keys)
        });
        let released = report == Some([1, 0, 0]) && keys.is_some();
        let changes = if let Some(keys) = keys
            && !keys.is_empty()
        {
            if !self.sampled.contains_key(&id) && unsafe { SetTimer(Some(hwnd), id, 60, None) } == 0
            {
                return;
            }
            self.sampled.insert(id, Instant::now());
            self.buttons.report(id, 1, keys)
        } else if self.sampled.remove(&id).is_some() {
            let _ = unsafe { KillTimer(Some(hwnd), id) };
            if released {
                self.buttons.report(id, 1, Default::default())
            } else {
                self.buttons.partial_report(id, 1, Default::default())
            }
        } else {
            return;
        };
        self.emit(changes);
    }

    fn input(&mut self, raw: HRAWINPUT) {
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut header = RAWINPUTHEADER::default();
        let mut size = header_size;
        // Only ask Windows for the device handle until this interface passes
        // identity verification. Ordinary keyboard payloads are never read.
        if unsafe {
            GetRawInputData(
                raw,
                RID_HEADER,
                Some((&raw mut header).cast()),
                &mut size,
                header_size,
            )
        } != header_size
        {
            return;
        }
        let id = header.hDevice.0 as usize;
        let Some(collection) = self.active.get(&id) else {
            return;
        };
        if !(header_size..=1_048_576).contains(&header.dwSize) {
            return;
        }
        size = header.dwSize;
        let mut words = vec![0u32; (size as usize).div_ceil(4)];
        if unsafe {
            GetRawInputData(
                raw,
                RID_INPUT,
                Some(words.as_mut_ptr().cast()),
                &mut size,
                header_size,
            )
        } != header.dwSize
        {
            return;
        }
        // The DWORD-aligned buffer owns header.dwSize initialized bytes; variable
        // length HID reports must not be cast to a fixed-size RAWINPUT union.
        let bytes = unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), header.dwSize as usize)
        };
        let data = &bytes[header_size as usize..];
        match (collection, RID_DEVICE_INFO_TYPE(header.dwType)) {
            (Collection::Keyboard, RIM_TYPEKEYBOARD) if data.len() >= size_of::<RAWKEYBOARD>() => {
                let event = unsafe { data.as_ptr().cast::<RAWKEYBOARD>().read_unaligned() };
                self.keyboard(id, event);
            }
            (Collection::Hid(_) | Collection::GoogleIndexed(_), RIM_TYPEHID) => self.hid(id, data),
            _ => {}
        }
    }

    fn hid(&mut self, id: usize, data: &[u8]) {
        let Some(collection) = self.active.get(&id) else {
            return;
        };
        for report in super::decode::reports(data) {
            let Some(decoded) = collection.decode(self.family, report) else {
                continue;
            };
            // Share ownership with the sampled report. Only a native down
            // proves that this connection actually delivers the key index.
            if matches!(collection, Collection::GoogleIndexed(_))
                && report[0] == 1
                && !decoded.keys.is_empty()
            {
                self.readers.google.remove(id);
                self.sampled.remove(&id);
            }
            let changes = if decoded.partial {
                self.buttons
                    .partial_report(id, report[0] as u16, decoded.keys)
            } else {
                self.buttons.report(id, report[0] as u16, decoded.keys)
            };
            self.emit(changes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::model::remotes;

    #[test]
    fn xiaomi_down_replays_single_double_and_hold_without_triggering_voice() {
        use rcharness_core::{
            engine::{Effect, Engine},
            model::Settings,
        };
        let mut settings = Settings {
            selected_remote: "xiaomi-rc001".into(),
            ..Settings::default()
        };
        settings.current_mut().voice_shortcut = "RCtrl".into();
        settings.activate_app("ChatGPT.exe");
        let (send, events) = mpsc::channel();
        let mut listener =
            Listener::new(settings.remote(), Family::Xiaomi, send, Readers::default());
        let mut engine = Engine::default();
        let mut replay = |times: &[u64]| {
            let mut effects = vec![];
            for (i, &ms) in times.iter().enumerate() {
                listener.keyboard(
                    1,
                    RAWKEYBOARD {
                        VKey: 0x28,
                        MakeCode: 0x50,
                        Flags: (RI_KEY_E0 | if i % 2 == 0 { 0 } else { RI_KEY_BREAK }) as u16,
                        ..Default::default()
                    },
                );
                let Event::Button {
                    key, input, native, ..
                } = events.try_recv().unwrap()
                else {
                    panic!()
                };
                assert_eq!(key, "dpadDown");
                assert!(listener.f5_filter.is_none());
                effects.extend(engine.handle_with_native(
                    &mut settings,
                    ms,
                    key,
                    input,
                    |action| native.is_some_and(|vk| vk.matches(action)),
                ));
                assert!(events.try_recv().is_err());
            }
            effects.extend(engine.advance(&mut settings, times.last().unwrap() + 1000));
            effects
        };
        // Two isolated taps, then a pair with an 88 ms gap, as observed on RC001.
        assert!(replay(&[0, 138, 3174, 3252]).is_empty());
        let tap = |s: &str| [true, false].map(|down| Effect::Shortcut(s.into(), down));
        assert_eq!(replay(&[4289, 4427, 4515, 4627]), tap("Ctrl+Alt+3"));
        assert_eq!(replay(&[6000, 6560]), tap("Ctrl+Tab"));
        assert!(!engine.voice_busy());
    }

    #[test]
    fn xiaomi_f5_ownership_follows_the_verified_keyboard_until_break_or_removal() {
        let f5 = RAWKEYBOARD {
            VKey: VK_F5.0,
            MakeCode: 0x3f,
            ..Default::default()
        };
        let up = RAWKEYBOARD {
            Flags: RI_KEY_BREAK as u16,
            ..f5
        };
        for remote in remotes() {
            let family = Family::for_id(&remote.id).unwrap();
            let (send, events) = mpsc::channel();
            let readers = Readers::default();
            let owner = |l: &Listener| l.f5_filter.as_ref().map(|filter| filter.owner);
            let mut listener = Listener::new(remote, family, send, readers.clone());
            listener.activate(11, Collection::Keyboard);
            assert!(matches!(events.try_recv(), Ok(Event::Connected)));
            listener.keyboard(11, f5);
            if family != Family::Xiaomi {
                assert_eq!(owner(&listener), None);
                assert!(events.try_recv().is_err());
                continue;
            }
            let edge = || match events.try_recv().unwrap() {
                Event::Button {
                    key: "options",
                    input,
                    ..
                } => input,
                e => panic!("unexpected {e:?}"),
            };
            assert_eq!(edge(), Input::Down);
            assert_eq!(owner(&listener), Some(11));
            listener.keyboard(11, f5);
            listener.keyboard(20, up);
            assert!(events.try_recv().is_err());
            assert_eq!(owner(&listener), Some(11));
            listener.keyboard(11, up);
            assert_eq!(edge(), Input::Up);
            assert_eq!(owner(&listener), None);
            listener.keyboard(11, f5);
            assert_eq!(edge(), Input::Down);
            listener.remove(11);
            assert_eq!(edge(), Input::Cancel);
            assert_eq!(owner(&listener), None);
        }
    }

    #[test]
    #[ignore = "read-only descriptor replay requires an indexed G9N9N on Windows"]
    fn google_descriptor_replay() {
        use rcharness_core::{
            engine::{Effect, Engine},
            model::Settings,
        };
        let remote = remotes().iter().find(|r| r.id == "google-g9n9n").unwrap();
        assert!(super::super::connected_remotes().contains(&remote.id));
        let (send, events) = mpsc::channel();
        let mut listener = Listener::new(remote, Family::Google, send, Readers::default());
        // Enumerate descriptors only. Do not register for input or execute any effects.
        listener.discover(unsafe { GetCurrentThreadId() });
        let id = *listener
            .active
            .iter()
            .find(|(_, c)| matches!(c, Collection::GoogleIndexed(_)))
            .expect("missing indexed G9N9N")
            .0;
        assert!(matches!(events.try_recv(), Ok(Event::Connected)));
        let mut replay = |report: &[u8]| {
            let mut data = vec![report.len() as u8, 0, 0, 0, 1, 0, 0, 0];
            data.extend_from_slice(report);
            listener.hid(id, &data);
            events
                .try_iter()
                .map(|event| match event {
                    Event::Button { key, input, .. } => (key, input),
                    unexpected => panic!("{unexpected:?}"),
                })
                .collect::<Vec<_>>()
        };
        for (code, expected) in [
            (1, "power"),
            (3, "dpadUp"),
            (4, "dpadDown"),
            (5, "dpadLeft"),
            (6, "dpadRight"),
            (7, "buttonA"),
            (8, "mute"),
            (10, "home"),
            (11, "buttonB"),
            (12, "rightShoulder"),
            (13, "leftShoulder"),
            (14, "youtube"),
            (15, "netflix"),
            (17, "inputSource"),
        ] {
            let down = [1, code, 0, 0, 0, 0, 0, 0, 0];
            assert_eq!(replay(&down), [(expected, Input::Down)]);
            assert!(replay(&[1, code, 0]).is_empty());
            assert!(replay(&[1, code]).is_empty());
            assert!(replay(&[1, 0xff, 0]).is_empty());
            assert!(replay(&[1, 0, 0, 0, 0, 0, 0, 0, 1]).is_empty());
            assert_eq!(
                replay(&[1, 0, 0, 0, 0, 0, 0, 0, 0]),
                [(expected, Input::Up)]
            );
            assert!(replay(&[1, 0]).is_empty());
        }

        assert_eq!(replay(&[1, 7]), [("buttonA", Input::Down)]);
        assert_eq!(replay(&[1, 0]), [("buttonA", Input::Up)]);
        assert_eq!(
            replay(&[1, 7, 3]),
            [("buttonA", Input::Down), ("dpadUp", Input::Down)]
        );
        assert_eq!(replay(&[1, 0, 3]), [("buttonA", Input::Up)]);
        assert_eq!(replay(&[1, 0, 0]), [("dpadUp", Input::Up)]);
        for unmapped in [2, 9, 16] {
            assert_eq!(replay(&[1, 7, 0]), [("buttonA", Input::Down)]);
            assert_eq!(replay(&[1, unmapped, 0]), [("buttonA", Input::Cancel)]);
            assert!(replay(&[1, 0, 0]).is_empty());
        }

        let mut settings = Settings {
            selected_remote: remote.id.clone(),
            ..Settings::default()
        };
        let mut engine = Engine::default();
        let [(key, down)] = replay(&[1, 7, 0, 0, 0, 0, 0, 0, 0])[..] else {
            panic!("missing OK")
        };
        assert!(engine.handle(&mut settings, 0, key, down).is_empty());
        assert!(engine.advance(&mut settings, 549).is_empty());
        assert_eq!(engine.advance(&mut settings, 550), [Effect::PhrasePad]);
        let [(key, up)] = replay(&[1, 0, 0])[..] else {
            panic!("missing release")
        };
        assert!(engine.handle(&mut settings, 1000, key, up).is_empty());
        assert!(engine.advance(&mut settings, 1500).is_empty());
    }

    #[test]
    fn g10_battery_and_voice_require_one_physical_remote_not_one_interface() {
        let remote = remotes().iter().find(|r| r.is_g10()).unwrap();
        let (send, events) = mpsc::channel();
        let readers = Readers::default();
        let mut listener = Listener::new(remote, Family::G10, send, readers.clone());
        let first = G10Accessory {
            address: 10,
            node: 1,
        };
        let other = G10Accessory {
            address: 20,
            node: 2,
        };
        listener.accessories.insert(1, first);
        listener.accessories.insert(2, first);
        listener.refresh_g10(|_| None);
        assert_eq!(readers.g10_address(), Some(10));
        assert!(events.try_recv().is_err());
        listener.refresh_g10(|source| {
            assert_eq!(source, first);
            Some(97)
        });
        assert!(matches!(events.try_recv(), Ok(Event::Battery(Some(97)))));
        listener.accessories.insert(3, other);
        listener.refresh_g10(|_| panic!("ambiguous battery source"));
        assert_eq!(readers.g10_address(), None);
        assert!(matches!(events.try_recv(), Ok(Event::Battery(None))));
        listener.accessories.remove(&3);
        listener.accessories.remove(&1);
        listener.refresh_g10(|_| Some(90));
        assert_eq!(readers.g10_address(), Some(10));
        assert!(matches!(events.try_recv(), Ok(Event::Battery(Some(90)))));
        listener.remove(2);
        assert_eq!(readers.g10_address(), None);
        assert!(matches!(events.try_recv(), Ok(Event::Battery(None))));
    }

    #[test]
    fn late_model_response_cannot_authorize_a_reused_handle() {
        let remote = remotes().iter().find(|r| r.id == "xiaomi-rc001").unwrap();
        let (send, events) = mpsc::channel();
        let mut listener = Listener::new(remote, Family::Xiaomi, send, Readers::default());
        listener.pending.insert(1, (10, 1, Collection::Keyboard));
        listener.remove(1);
        listener.pending.insert(1, (10, 2, Collection::Keyboard));
        let result = |generation| ModelResult {
            address: 10,
            generation,
            model: Some(remote.model.clone()),
        };
        listener.model_tx.send(result(1)).unwrap();
        listener.confirm_models();
        assert!(listener.active.is_empty());
        assert!(events.try_recv().is_err());
        listener.model_tx.send(result(2)).unwrap();
        listener.confirm_models();
        assert!(matches!(events.try_recv(), Ok(Event::Connected)));
        listener.remove(1);
        assert!(matches!(events.try_recv(), Ok(Event::Disconnected)));
    }
}
