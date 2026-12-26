//! Dedicated message-only window. Unrecognised devices stop at RID_HEADER.
//! No hooks, character translation, keyboard logging, or native key suppression.
use super::{
    Event,
    decode::{Buttons, Family},
    device::{self, Collection},
};
use rcharness_core::{gestures::Input, model::Remote};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{Input::*, WindowsAndMessaging::*},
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
                    Listener::new(remote, family, send).run(window.0, id);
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
    pending: HashMap<usize, (u64, u64, Collection)>,
    buttons: Buttons,
    generation: u64,
    model_tx: Sender<ModelResult>,
    model_rx: Receiver<ModelResult>,
}

impl Listener {
    fn new(remote: &'static Remote, family: Family, send: Sender<Event>) -> Self {
        let (model_tx, model_rx) = mpsc::channel();
        Self {
            remote,
            family,
            send,
            active: HashMap::new(),
            pending: HashMap::new(),
            buttons: Buttons::default(),
            generation: 0,
            model_tx,
            model_rx,
        }
    }

    fn run(&mut self, hwnd: HWND, thread_id: u32) {
        self.discover(thread_id);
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
        let size = size_of::<RAWINPUTDEVICELIST>() as u32;
        // A hotplug can change the list between the two queries.
        for _ in 0..3 {
            let mut count = 0;
            if unsafe { GetRawInputDeviceList(None, &mut count, size) } == u32::MAX {
                break;
            }
            if count == 0 {
                return;
            }
            let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let read = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, size) };
            if read == u32::MAX {
                continue;
            }
            for item in list.into_iter().take(read as usize) {
                if matches!(item.dwType, RIM_TYPEHID | RIM_TYPEKEYBOARD) {
                    self.arrive(item.hDevice, thread_id);
                }
            }
            return;
        }
        let _ = self
            .send
            .send(Event::Error("无法枚举遥控器输入设备".into()));
    }

    fn arrive(&mut self, handle: HANDLE, thread_id: u32) {
        let id = handle.0 as usize;
        if self.active.contains_key(&id) || self.pending.contains_key(&id) {
            return;
        }
        let Some(candidate) = device::inspect(handle, self.remote, self.family) else {
            return;
        };
        let Some(address) = candidate.check_address else {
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
                .matches(self.remote, true, &[], result.model.as_deref());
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
    }

    fn remove(&mut self, id: usize) {
        self.pending.remove(&id);
        if self.active.remove(&id).is_none() {
            return;
        }
        let cancelled = self.buttons.remove(id);
        self.emit(cancelled);
        if self.active.is_empty() {
            let _ = self.send.send(Event::Disconnected);
        }
    }

    fn emit(&self, changes: Vec<(&'static str, Input)>) {
        let at = Instant::now();
        for (key, input) in changes {
            if self.remote.supports(key) {
                let _ = self.send.send(Event::Button { key, input, at });
            }
        }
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
                let Some(key) = self.family.virtual_key(event.VKey) else {
                    return;
                };
                let pressed = event.Flags & RI_KEY_BREAK as u16 == 0;
                let keys = pressed.then_some(key).into_iter().collect();
                let changes = self.buttons.report(id, event.VKey, keys);
                self.emit(changes);
            }
            (Collection::Hid(_), RIM_TYPEHID) => {
                for report in super::decode::reports(data) {
                    if let Some(keys) = collection.decode(self.family, report) {
                        let changes = self.buttons.report(id, report[0] as u16, keys);
                        self.emit(changes);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcharness_core::model::remotes;

    #[test]
    fn late_model_response_cannot_authorize_a_reused_handle() {
        let remote = remotes().iter().find(|r| r.id == "xiaomi-rc001").unwrap();
        let (send, events) = mpsc::channel();
        let mut listener = Listener::new(remote, Family::Xiaomi, send);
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
