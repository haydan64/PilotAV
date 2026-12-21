//! Explicit opt-in Windows integration test. Registers two temporary test
//! cameras for this user. No physical devices are opened.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    test::run()
}
#[cfg(windows)]
mod test {
    use pilotav_camera::Publisher;
    use std::{thread::sleep, time::Duration};
    use windows::{
        Win32::{
            Foundation::*,
            Media::{
                DirectShow::*,
                MediaFoundation::{
                    AM_MEDIA_TYPE, CLSID_FilterGraph, CLSID_SystemDeviceEnum,
                    CLSID_VideoInputDeviceCategory,
                },
            },
            System::Com::*,
        },
        core::*,
    };
    #[interface("6b652fff-11fe-4fce-92ad-0266b5d7c78f")]
    unsafe trait Grabber: IUnknown {
        fn one(&self, b: BOOL) -> HRESULT;
        fn set(&self, m: *const AM_MEDIA_TYPE) -> HRESULT;
        fn get(&self, m: *mut AM_MEDIA_TYPE) -> HRESULT;
        fn buffer(&self, b: BOOL) -> HRESULT;
        fn read(&self, n: *mut i32, p: *mut i32) -> HRESULT;
    }
    fn find(id: &str) -> Result<Option<IBaseFilter>> {
        unsafe {
            let dev: ICreateDevEnum =
                CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)?;
            let mut list = None;
            dev.CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut list, 0)?;
            let Some(list) = list else { return Ok(None) };
            let mut item = [None];
            let ctx = CreateBindCtx(0)?;
            while list.Next(&mut item, None) == S_OK {
                let m = item[0].take().unwrap();
                let name = m.GetDisplayName(&ctx, None)?;
                let s = name.to_string();
                CoTaskMemFree(Some(name.0.cast()));
                if s?.to_uppercase().contains(id) {
                    return m.BindToObject(&ctx, None).map(Some);
                }
            }
            Ok(None)
        }
    }
    fn pin(f: &IBaseFilter, d: PIN_DIRECTION) -> Result<IPin> {
        unsafe {
            let list = f.EnumPins()?;
            let mut item = [None];
            while list.Next(&mut item, None) == S_OK {
                let p = item[0].take().unwrap();
                if p.QueryDirection()? == d {
                    return Ok(p);
                }
            }
            Err(E_FAIL.into())
        }
    }
    fn graph(id: &str, width: u32, height: u32, fps: u32) -> Result<(IMediaControl, Grabber)> {
        unsafe {
            let src =
                find(id)?.ok_or_else(|| Error::new(E_FAIL, "Camera missing in DirectShow"))?;
            let g: IGraphBuilder =
                CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER)?;
            let grab: IBaseFilter = CoCreateInstance(
                &GUID::from_u128(0xc1f400a0_3f08_11d3_9f0b_006008039e37),
                None,
                CLSCTX_INPROC_SERVER,
            )?;
            let sink: IBaseFilter = CoCreateInstance(
                &GUID::from_u128(0xc1f400a4_3f08_11d3_9f0b_006008039e37),
                None,
                CLSCTX_INPROC_SERVER,
            )?;
            let sampler: Grabber = grab.cast()?;
            sampler.buffer(true.into()).ok()?;
            g.AddFilter(&src, w!("PilotAV"))?;
            g.AddFilter(&grab, w!("Sample"))?;
            g.AddFilter(&sink, w!("Null"))?;
            let out = pin(&src, PINDIR_OUTPUT)?;
            let cfg: IAMStreamConfig = out.cast()?;
            let mut caps = VIDEO_STREAM_CONFIG_CAPS::default();
            let mut mt = std::ptr::null_mut();
            cfg.GetStreamCaps(
                0,
                &mut mt,
                (&mut caps as *mut VIDEO_STREAM_CONFIG_CAPS).cast(),
            )?;
            assert_eq!(
                (caps.InputSize.cx, caps.InputSize.cy, caps.MinFrameInterval),
                (width as i32, height as i32, 10_000_000 / fps as i64)
            );
            cfg.SetFormat(mt)?;
            CoTaskMemFree(Some((*mt).pbFormat.cast()));
            CoTaskMemFree(Some(mt.cast()));
            g.ConnectDirect(&out, &pin(&grab, PINDIR_INPUT)?, None)?;
            g.ConnectDirect(
                &pin(&grab, PINDIR_OUTPUT)?,
                &pin(&sink, PINDIR_INPUT)?,
                None,
            )?;
            let c: IMediaControl = g.cast()?;
            c.Run()?;
            Ok((c, sampler))
        }
    }
    fn check(g: &Grabber, size: usize, color: [u8; 4]) -> Result<()> {
        sleep(Duration::from_millis(280));
        let mut pixels = vec![0i32; size];
        let mut len = (size * 4) as i32;
        unsafe { g.read(&mut len, pixels.as_mut_ptr()).ok()? }
        assert_eq!(len as usize, size * 4);
        assert_eq!(pixels[0].to_ne_bytes(), color);
        Ok(())
    }
    pub fn run() -> Result<()> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? }
        let dll = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("pilotav_camera.dll");
        let mut a = Publisher::start(&dll, "Test A", 854, 480, 24)?;
        let mut mic = Publisher::microphone(&dll, "Test A")?;
        let mut b = Publisher::start(&dll, "Test B", 1280, 720, 60)?;
        let (ia, ib) = (
            format!("{:?}", a.id()).to_uppercase(),
            format!("{:?}", b.id()).to_uppercase(),
        );
        let (ca, ga) = graph(&ia, 854, 480, 24)?;
        let (cb, gb) = graph(&ib, 1280, 720, 60)?;
        let mut red = [240, 1, 2, 255].repeat(854 * 480);
        red[..4].fill(0);
        a.send(&red)?;
        b.send(&[30, 40, 50, 255].repeat(1280 * 720))?;
        check(&ga, 854 * 480, [2, 1, 240, 255])?;
        check(&gb, 1280 * 720, [50, 40, 30, 255])?;
        // Keep the test pattern available to external capture clients on request.
        if std::env::args().any(|arg| arg == "--hold") {
            let samples = [0x11u8, 0x22, 0x33, 0x44].repeat(960);
            for i in 0..500 {
                if i % 5 == 0 {
                    a.send(&red)?;
                }
                mic.send(&samples)?;
                sleep(Duration::from_millis(20));
            }
        }
        drop(mic);
        drop(a);
        check(&ga, 854 * 480, [0; 4])?;
        unsafe {
            ca.Stop()?;
            cb.Stop()?;
        }
        drop(b);
        assert!(find(&ia)?.is_none() && find(&ib)?.is_none());
        println!("Two independent DirectShow cameras captured and removed");
        Ok(())
    }
}
