//! One fixed-format capture pin per COM class. DirectShow owns returned
//! task-allocated formats and references. The filter graph owns the filter.
#![allow(non_snake_case)]
use super::*;
use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Graphics::Gdi::BITMAPINFOHEADER,
    Media::{
        DirectShow::*,
        IReferenceClock,
        KernelStreaming::{IKsPropertySet, IKsPropertySet_Impl},
        MediaFoundation::{
            AM_MEDIA_TYPE, AMPROPSETID_Pin, CLSID_MemoryAllocator, FORMAT_VideoInfo,
            FORMAT_WaveFormatEx, MEDIASUBTYPE_PCM, MEDIASUBTYPE_RGB32, MEDIATYPE_Audio,
            MEDIATYPE_Video, PIN_CATEGORY_CAPTURE, VIDEOINFOHEADER,
        },
    },
    System::Com::*,
};

#[implement(IClassFactory)]
struct Factory(GUID);
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { out.write(ptr::null_mut()) }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let fmt = Mapping::open(self.0, false)?.format()?;
        let filter: IBaseFilter = Source {
            id: self.0,
            fmt,
            state: Mutex::default(),
        }
        .into();
        unsafe { filter.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    id: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if id.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        out.write(ptr::null_mut());
        if !matches!((*id).data1, 0x57bdb239 | 0x57bdb23a) {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory(*id).into();
        factory.query(iid, out)
    }
}
// A delivery thread can outlive the graph during teardown. Keep this small
// server loaded until the consumer exits.
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

fn alloc<T>(v: T) -> Result<*mut T> {
    unsafe {
        let p = CoTaskMemAlloc(size_of::<T>()).cast::<T>();
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        p.write(v);
        Ok(p)
    }
}
fn put<T>(p: *mut T, value: T) -> Result<()> {
    if p.is_null() {
        return Err(E_POINTER.into());
    }
    unsafe { p.write_unaligned(value) }
    Ok(())
}
impl Format {
    fn interval(self) -> i64 {
        10_000_000 / self.fps as i64
    }
    fn media(self) -> Result<AM_MEDIA_TYPE> {
        if self == MIC {
            return Ok(AM_MEDIA_TYPE {
                majortype: MEDIATYPE_Audio,
                subtype: MEDIASUBTYPE_PCM,
                formattype: FORMAT_WaveFormatEx,
                bFixedSizeSamples: true.into(),
                lSampleSize: 4,
                cbFormat: size_of::<sound::Wave>() as u32,
                pbFormat: alloc(sound::pcm())?.cast(),
                ..Default::default()
            });
        }
        let info = VIDEOINFOHEADER {
            AvgTimePerFrame: self.interval(),
            dwBitRate: self.size() as u32 * 8 * self.fps,
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.w as i32,
                biHeight: self.h as i32,
                biPlanes: 1,
                biBitCount: 32,
                biSizeImage: self.size() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        Ok(AM_MEDIA_TYPE {
            majortype: MEDIATYPE_Video,
            subtype: MEDIASUBTYPE_RGB32,
            formattype: FORMAT_VideoInfo,
            bFixedSizeSamples: true.into(),
            lSampleSize: self.size() as u32,
            cbFormat: size_of::<VIDEOINFOHEADER>() as u32,
            pbFormat: alloc(info)?.cast(),
            ..Default::default()
        })
    }
    fn boxed(self) -> Result<*mut AM_MEDIA_TYPE> {
        let mt = self.media()?;
        let p = mt.pbFormat;
        alloc(mt).inspect_err(|_| unsafe { CoTaskMemFree(Some(p.cast())) })
    }
    fn accepts(self, p: *const AM_MEDIA_TYPE) -> bool {
        let Some(m) = (unsafe { p.as_ref() }) else {
            return false;
        };
        if self == MIC {
            if m.majortype != MEDIATYPE_Audio
                || m.subtype != MEDIASUBTYPE_PCM
                || m.formattype != FORMAT_WaveFormatEx
                || m.pbFormat.is_null()
                || m.cbFormat < 16
            {
                return false;
            }
            let pcm = sound::pcm();
            return unsafe {
                std::slice::from_raw_parts(m.pbFormat, 16)
                    == std::slice::from_raw_parts((&raw const pcm).cast(), 16)
            };
        }
        if m.majortype != MEDIATYPE_Video
            || m.subtype != MEDIASUBTYPE_RGB32
            || m.formattype != FORMAT_VideoInfo
            || m.pbFormat.is_null()
            || m.cbFormat < size_of::<VIDEOINFOHEADER>() as u32
        {
            return false;
        }
        let v = unsafe { m.pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned() };
        let b = v.bmiHeader;
        b.biWidth == self.w as i32
            && b.biHeight == self.h as i32
            && b.biBitCount == 32
            && b.biCompression == 0
            && (v.AvgTimePerFrame == 0 || v.AvgTimePerFrame.abs_diff(self.interval()) <= 1)
    }
}
#[implement(IEnumPins, IEnumMediaTypes)]
struct One {
    pin: IPin,
    fmt: Format,
    used: AtomicBool,
}
impl One_Impl {
    fn next<T>(
        &self,
        n: u32,
        out: *mut T,
        count: *mut u32,
        make: impl FnOnce() -> Result<T>,
    ) -> HRESULT {
        if out.is_null() || (count.is_null() && n != 1) {
            return E_POINTER;
        }
        if !count.is_null() {
            unsafe { count.write(0) }
        }
        if n == 0 {
            return S_OK;
        }
        if self.used.swap(true, SeqCst) {
            return S_FALSE;
        }
        match make() {
            Ok(item) => unsafe { out.write(item) },
            Err(e) => return e.code(),
        }
        if !count.is_null() {
            unsafe { count.write(1) }
        }
        if n == 1 { S_OK } else { S_FALSE }
    }
    fn copy(&self) -> One {
        One {
            pin: self.pin.clone(),
            fmt: self.fmt,
            used: AtomicBool::new(self.used.load(SeqCst)),
        }
    }
    fn skip(&self, n: u32) -> Result<()> {
        if n == 0 || (!self.used.swap(true, SeqCst) && n == 1) {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }
}
impl IEnumPins_Impl for One_Impl {
    fn Next(&self, n: u32, p: *mut Option<IPin>, f: *mut u32) -> HRESULT {
        self.next(n, p, f, || Ok(Some(self.pin.clone())))
    }
    fn Skip(&self, n: u32) -> Result<()> {
        self.skip(n)
    }
    fn Reset(&self) -> Result<()> {
        self.used.store(false, SeqCst);
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumPins> {
        Ok(self.copy().into())
    }
}
impl IEnumMediaTypes_Impl for One_Impl {
    fn Next(&self, n: u32, p: *mut *mut AM_MEDIA_TYPE, f: *mut u32) -> HRESULT {
        self.next(n, p, f, || self.fmt.boxed())
    }
    fn Skip(&self, n: u32) -> Result<()> {
        self.skip(n)
    }
    fn Reset(&self) -> Result<()> {
        self.used.store(false, SeqCst);
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumMediaTypes> {
        Ok(self.copy().into())
    }
}

#[implement(IBaseFilter, IPin, IAMStreamConfig, IKsPropertySet)]
struct Source {
    id: GUID,
    fmt: Format,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    graph: usize,
    name: Vec<u16>,
    clock: Option<IReferenceClock>,
    status: FILTER_STATE,
    link: Option<Link>,
    worker: Option<Worker>,
}
#[derive(Clone)]
struct Link {
    pin: IPin,
    input: IMemInputPin,
    pool: IMemAllocator,
}
// DirectShow input pins and allocators support free-threaded streaming.
unsafe impl Send for Link {}
struct Worker {
    stop: mpsc::Sender<()>,
    thread: thread::JoinHandle<()>,
}
impl Source_Impl {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn one(&self) -> One {
        One {
            pin: self.to_interface(),
            fmt: self.fmt,
            used: false.into(),
        }
    }
}
impl IPersist_Impl for Source_Impl {
    fn GetClassID(&self) -> Result<GUID> {
        Ok(self.id)
    }
}
impl IBaseFilter_Impl for Source_Impl {
    fn EnumPins(&self) -> Result<IEnumPins> {
        Ok(self.one().into())
    }
    fn FindPin(&self, id: &PCWSTR) -> Result<IPin> {
        if !id.is_null() && unsafe { id.as_wide() } == [67u16, 97, 112, 116, 117, 114, 101] {
            Ok(self.to_interface())
        } else {
            Err(VFW_E_NOT_FOUND.into())
        }
    }
    fn QueryFilterInfo(&self, p: *mut FILTER_INFO) -> Result<()> {
        let s = self.state();
        let mut info = FILTER_INFO::default();
        info.achName[..s.name.len()].copy_from_slice(&s.name);
        if s.graph != 0 {
            let raw = s.graph as *mut c_void;
            info.pGraph = std::mem::ManuallyDrop::new(unsafe {
                IFilterGraph::from_raw_borrowed(&raw).cloned()
            });
        }
        put(p, info)
    }
    fn JoinFilterGraph(&self, g: Ref<IFilterGraph>, name: &PCWSTR) -> Result<()> {
        let mut s = self.state();
        s.graph = g.as_ref().map_or(0, |v| v.as_raw() as usize);
        s.name = if name.is_null() {
            vec![]
        } else {
            unsafe { name.as_wide() }
                .iter()
                .copied()
                .take(127)
                .collect()
        };
        Ok(())
    }
    fn QueryVendorInfo(&self) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
}
impl IMediaFilter_Impl for Source_Impl {
    fn Stop(&self) -> Result<()> {
        let (worker, link) = {
            let mut s = self.state();
            s.status = State_Stopped;
            (s.worker.take(), s.link.clone())
        };
        if let Some(w) = worker {
            let _ = w.stop.send(());
            if let Some(l) = link {
                unsafe {
                    let _ = l.pool.Decommit();
                }
            }
            if w.thread.thread().id() != thread::current().id() {
                let _ = w.thread.join();
            }
        }
        Ok(())
    }
    fn Pause(&self) -> Result<()> {
        self.Run(0)?;
        self.state().status = State_Paused;
        Ok(())
    }
    fn Run(&self, _: i64) -> Result<()> {
        let mut s = self.state();
        if s.worker.is_none()
            && let Some(l) = s.link.clone()
        {
            unsafe { l.pool.Commit()? }
            let (stop, rx) = mpsc::channel();
            let (id, fmt) = (self.id, self.fmt);
            let thread = thread::Builder::new()
                .spawn(move || {
                    unsafe {
                        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                            return;
                        }
                    }
                    let _ = l.stream(id, fmt, rx);
                    unsafe { CoUninitialize() }
                })
                .map_err(|_| E_FAIL)?;
            s.worker = Some(Worker { stop, thread });
        }
        s.status = State_Running;
        Ok(())
    }
    fn GetState(&self, _: u32) -> Result<FILTER_STATE> {
        Ok(self.state().status)
    }
    fn SetSyncSource(&self, c: Ref<IReferenceClock>) -> Result<()> {
        self.state().clock = c.cloned();
        Ok(())
    }
    fn GetSyncSource(&self) -> Result<IReferenceClock> {
        self.state().clock.clone().ok_or(E_FAIL.into())
    }
}
impl Link {
    fn stream(self, id: GUID, fmt: Format, rx: mpsc::Receiver<()>) -> Result<()> {
        let map = Mapping::open(id, false)?;
        let anchor = Instant::now();
        let mut cursor = 0;
        let mut n = 0u64;
        let time = |i: u64| i * 10_000_000 / fmt.fps as u64;
        loop {
            let due = Duration::from_nanos(time(n) * 100);
            if !matches!(
                rx.recv_timeout(due.saturating_sub(anchor.elapsed())),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                break;
            }
            // Skip missed ticks. Never burst buffered frames to catch up.
            n = n.max((anchor.elapsed().as_nanos() * fmt.fps as u128 / 1_000_000_000) as u64);
            let mut sample = None;
            unsafe {
                self.pool.GetBuffer(&mut sample, None, None, 0)?;
                let sample = sample.ok_or(E_FAIL)?;
                if sample.GetSize() < fmt.size() as i32 {
                    return Err(E_FAIL.into());
                }
                let ptr = sample.GetPointer()?;
                if ptr.is_null() {
                    return Err(E_POINTER.into());
                }
                let data = std::slice::from_raw_parts_mut(ptr, fmt.size());
                if fmt == MIC {
                    map.audio(&mut cursor, data)
                } else {
                    map.read(fmt, data)
                }
                sample.SetActualDataLength(fmt.size() as i32)?;
                sample.SetTime(Some(&(time(n) as i64)), Some(&(time(n + 1) as i64)))?;
                sample.SetSyncPoint(true)?;
                sample.SetDiscontinuity(n == 0)?;
                self.input.Receive(&sample)?;
            }
            n += 1;
        }
        Ok(())
    }
}
impl IPin_Impl for Source_Impl {
    fn Connect(&self, p: Ref<IPin>, mt: *const AM_MEDIA_TYPE) -> Result<()> {
        if self.state().link.is_some() {
            return Err(VFW_E_ALREADY_CONNECTED.into());
        }
        let (major, sub) = if self.fmt == MIC {
            (MEDIATYPE_Audio, MEDIASUBTYPE_PCM)
        } else {
            (MEDIATYPE_Video, MEDIASUBTYPE_RGB32)
        };
        if let Some(m) = unsafe { mt.as_ref() }
            && ((m.majortype != GUID::zeroed() && m.majortype != major)
                || (m.subtype != GUID::zeroed() && m.subtype != sub)
                || (!m.pbFormat.is_null() && !self.fmt.accepts(mt)))
        {
            return Err(VFW_E_TYPE_NOT_ACCEPTED.into());
        }
        let pin = p.ok()?.clone();
        let input: IMemInputPin = pin.cast()?;
        let out: IPin = self.to_interface();
        let m = self.fmt.media()?;
        unsafe {
            let accepted = pin.ReceiveConnection(&out, &m);
            CoTaskMemFree(Some(m.pbFormat.cast()));
            accepted?;
            let result = (|| {
                let pool: IMemAllocator = input.GetAllocator().or_else(|_| {
                    CoCreateInstance(&CLSID_MemoryAllocator, None, CLSCTX_INPROC_SERVER)
                })?;
                let mut req = input.GetAllocatorRequirements().unwrap_or_default();
                req.cBuffers = req.cBuffers.max(3);
                req.cbBuffer = req.cbBuffer.max(self.fmt.size() as i32);
                req.cbAlign = req.cbAlign.max(1);
                let got = pool.SetProperties(&req)?;
                if got.cbBuffer < req.cbBuffer {
                    return Err(E_FAIL.into());
                }
                input.NotifyAllocator(&pool, false)?;
                self.state().link = Some(Link {
                    pin: pin.clone(),
                    input,
                    pool,
                });
                Ok(())
            })();
            if result.is_err() {
                let _ = pin.Disconnect();
            }
            result
        }
    }
    fn ReceiveConnection(&self, _: Ref<IPin>, _: *const AM_MEDIA_TYPE) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }
    fn Disconnect(&self) -> Result<()> {
        self.Stop()?;
        let link = self.state().link.take();
        drop(link);
        Ok(())
    }
    fn ConnectedTo(&self) -> Result<IPin> {
        self.state()
            .link
            .as_ref()
            .map(|l| l.pin.clone())
            .ok_or(VFW_E_NOT_CONNECTED.into())
    }
    fn ConnectionMediaType(&self, p: *mut AM_MEDIA_TYPE) -> Result<()> {
        if p.is_null() {
            return Err(E_POINTER.into());
        }
        self.ConnectedTo()?;
        put(p, self.fmt.media()?)
    }
    fn QueryPinInfo(&self, p: *mut PIN_INFO) -> Result<()> {
        let mut info = PIN_INFO {
            dir: PINDIR_OUTPUT,
            pFilter: std::mem::ManuallyDrop::new(Some(self.to_interface())),
            ..Default::default()
        };
        info.achName[..7].copy_from_slice(&[67u16, 97, 112, 116, 117, 114, 101]);
        put(p, info)
    }
    fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
        Ok(PINDIR_OUTPUT)
    }
    fn QueryId(&self) -> Result<PWSTR> {
        Ok(PWSTR(
            alloc([67u16, 97, 112, 116, 117, 114, 101, 0])?.cast(),
        ))
    }
    fn QueryAccept(&self, p: *const AM_MEDIA_TYPE) -> HRESULT {
        if self.fmt.accepts(p) { S_OK } else { S_FALSE }
    }
    fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
        Ok(self.one().into())
    }
    fn QueryInternalConnections(&self, _: OutRef<IPin>, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EndOfStream(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }
    fn BeginFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }
    fn EndFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }
    fn NewSegment(&self, _: i64, _: i64, _: f64) -> Result<()> {
        Ok(())
    }
}
impl IAMStreamConfig_Impl for Source_Impl {
    fn SetFormat(&self, p: *const AM_MEDIA_TYPE) -> Result<()> {
        if p.is_null() || self.fmt.accepts(p) {
            Ok(())
        } else {
            Err(VFW_E_INVALIDMEDIATYPE.into())
        }
    }
    fn GetFormat(&self) -> Result<*mut AM_MEDIA_TYPE> {
        self.fmt.boxed()
    }
    fn GetNumberOfCapabilities(&self, n: *mut i32, size: *mut i32) -> Result<()> {
        put(n, 1)?;
        put(
            size,
            if self.fmt == MIC {
                size_of::<AUDIO_STREAM_CONFIG_CAPS>() as i32
            } else {
                size_of::<VIDEO_STREAM_CONFIG_CAPS>() as i32
            },
        )
    }
    fn GetStreamCaps(&self, i: i32, p: *mut *mut AM_MEDIA_TYPE, c: *mut u8) -> Result<()> {
        if i != 0 {
            return Err(S_FALSE.into());
        }
        if p.is_null() {
            return Err(E_POINTER.into());
        }
        let f = self.fmt;
        if f == MIC {
            put(
                c.cast(),
                AUDIO_STREAM_CONFIG_CAPS {
                    guid: FORMAT_WaveFormatEx,
                    MinimumChannels: 2,
                    MaximumChannels: 2,
                    ChannelsGranularity: 1,
                    MinimumBitsPerSample: 16,
                    MaximumBitsPerSample: 16,
                    BitsPerSampleGranularity: 1,
                    MinimumSampleFrequency: 48000,
                    MaximumSampleFrequency: 48000,
                    SampleFrequencyGranularity: 1,
                },
            )?;
            return put(p, f.boxed()?);
        }
        let size = SIZE {
            cx: f.w as i32,
            cy: f.h as i32,
        };
        let rate = (f.size() * 8 * f.fps as usize) as i32;
        put(
            c.cast(),
            VIDEO_STREAM_CONFIG_CAPS {
                guid: FORMAT_VideoInfo,
                InputSize: size,
                MinCroppingSize: size,
                MaxCroppingSize: size,
                MinOutputSize: size,
                MaxOutputSize: size,
                MinFrameInterval: f.interval(),
                MaxFrameInterval: f.interval(),
                MinBitsPerSecond: rate,
                MaxBitsPerSecond: rate,
                ..Default::default()
            },
        )?;
        put(p, f.boxed()?)
    }
}
impl IKsPropertySet_Impl for Source_Impl {
    fn Set(
        &self,
        _: *const GUID,
        _: u32,
        _: *const c_void,
        _: u32,
        _: *const c_void,
        _: u32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Get(
        &self,
        g: *const GUID,
        id: u32,
        _: *const c_void,
        _: u32,
        data: *mut c_void,
        len: u32,
        written: *mut u32,
    ) -> Result<()> {
        self.QuerySupported(g, id)?;
        if !written.is_null() {
            put(written, 16)?
        }
        if data.is_null() && !written.is_null() {
            return Ok(());
        }
        if len < 16 {
            return Err(E_INVALIDARG.into());
        }
        put(data.cast(), PIN_CATEGORY_CAPTURE)
    }
    fn QuerySupported(&self, g: *const GUID, id: u32) -> Result<u32> {
        if unsafe { g.as_ref() } == Some(&AMPROPSETID_Pin) && id == 0 {
            Ok(1)
        } else {
            Err(E_NOTIMPL.into())
        }
    }
}
