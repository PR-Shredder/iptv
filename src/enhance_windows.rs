//! NVIDIA RTX Video Super Resolution en Intel Video Super Resolution, via de videoprocessor van Direct3D 11.
//!
//! The extensions are not in Microsoft's documentation; VLC, mpv and Chromium use the same values.

use anyhow::{Context, Result, bail};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::core::{GUID, Interface};

const NVIDIA: GUID = GUID::from_u128(0xd43ce1b3_1f4b_48ac_baee_c3c25375e6f7);
const INTEL: GUID = GUID::from_u128(0xedd1d4b9_8659_4cbc_a4d6_9831a2163ac3);
/// D3D11_VIDEO_PROCESSOR_COLOR_SPACE: full-range RGB, and BT.709 with levels 16 to 235.
const RGB: u32 = 2 << 4;
const YUV: u32 = 1 << 2 | 1 << 4;

#[derive(Clone, Copy, PartialEq)]
enum Maker {
    Nvidia,
    Intel,
    #[cfg(test)]
    Any,
}

pub struct Scaler {
    maker: Maker,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    passes: Option<Passes>,
}

struct Passes {
    from: [usize; 2],
    to: [usize; 2],
    source: ID3D11Texture2D,
    /// NVIDIA's upscaler expects the format of decoded video, so the picture first becomes NV12.
    convert: Pass,
    enlarge: Pass,
    result: ID3D11Texture2D,
    readable: ID3D11Texture2D,
}

struct Pass {
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    output: ID3D11VideoProcessorOutputView,
}

impl Scaler {
    pub fn new() -> Result<(Self, &'static str)> {
        let adapters = adapters()?;
        // A laptop can have both; NVIDIA's goes first.
        for (id, maker, name) in [(0x10de, Maker::Nvidia, "NVIDIA RTX Video"), (0x8086, Maker::Intel, "Intel Video Super Resolution")] {
            for adapter in adapters.iter().filter(|a| unsafe { a.GetDesc1() }.is_ok_and(|d| d.VendorId == id)) {
                match Self::open(adapter, maker).and_then(|mut scaler| {
                    scaler.prepare([1280, 720], [1920, 1080])?;
                    Ok(scaler)
                }) {
                    Ok(scaler) => return Ok((scaler, name)),
                    Err(error) => log::info!("{name}: {error:#}"),
                }
            }
        }
        bail!("no graphics card with its own video upscaler")
    }

    #[cfg(test)]
    pub fn any() -> Option<Self> {
        adapters().unwrap().iter().find_map(|a| {
            let mut scaler = Self::open(a, Maker::Any).inspect_err(|e| println!("{e:#}")).ok()?;
            scaler.prepare([1280, 720], [1920, 1080]).inspect_err(|e| println!("{e:#}")).ok()?;
            Some(scaler)
        })
    }

    fn open(adapter: &IDXGIAdapter1, maker: Maker) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        unsafe {
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
            D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        }
        let (device, context) = device.zip(context).context("no Direct3D device")?;
        Ok(Self { maker, video_device: device.cast()?, video_context: context.cast()?, device, context, passes: None })
    }

    pub fn run(&mut self, pixels: &[u8], from: [usize; 2], to: [usize; 2], result: &mut Vec<u8>) -> Result<()> {
        self.prepare(from, to)?;
        let passes = self.passes.as_ref().context("not prepared")?;
        let mut swapped = pixels[..from[0] * from[1] * 4].to_vec();
        swap_red_blue(&mut swapped);
        unsafe {
            self.context.UpdateSubresource(&passes.source, 0, None, swapped.as_ptr().cast(), (from[0] * 4) as u32, 0);
            self.process(&passes.convert)?;
            self.process(&passes.enlarge)?;
            self.context.CopyResource(&passes.readable, &passes.result);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&passes.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            result.clear();
            for y in 0..to[1] {
                let line = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                result.extend_from_slice(std::slice::from_raw_parts(line, to[0] * 4));
            }
            self.context.Unmap(&passes.readable, 0);
        }
        swap_red_blue(result);
        Ok(())
    }

    fn prepare(&mut self, from: [usize; 2], to: [usize; 2]) -> Result<()> {
        if self.passes.as_ref().is_some_and(|p| p.from == from && p.to == to) {
            return Ok(());
        }
        self.passes = None;
        // NV12 stores color per two pixels, so its sizes are even.
        let even = from.map(|n| (n / 2 * 2).max(2));
        let source = self.texture(from, DXGI_FORMAT_B8G8R8A8_UNORM, false)?;
        let video = self.texture(even, DXGI_FORMAT_NV12, false)?;
        let result = self.texture(to, DXGI_FORMAT_B8G8R8A8_UNORM, false)?;
        let readable = self.texture(to, DXGI_FORMAT_B8G8R8A8_UNORM, true)?;
        let convert = self.pass(&source, from, RGB, &video, even, YUV).context("to NV12")?;
        let enlarge = self.pass(&video, even, YUV, &result, to, RGB).context("enlarge")?;
        self.turn_on(&enlarge.processor)?;
        self.passes = Some(Passes { from, to, source, convert, enlarge, result, readable });
        Ok(())
    }

    fn texture(&self, size: [usize; 2], format: DXGI_FORMAT, readable: bool) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: size[0] as u32,
            Height: size[1] as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if readable { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: if readable { 0 } else { D3D11_BIND_RENDER_TARGET.0 as u32 },
            CPUAccessFlags: if readable { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe { self.device.CreateTexture2D(&description, None, Some(&mut texture))? };
        texture.context("no texture")
    }

    fn pass(&self, source: &ID3D11Texture2D, from: [usize; 2], source_color: u32, target: &ID3D11Texture2D, to: [usize; 2], target_color: u32) -> Result<Pass> {
        let rate = DXGI_RATIONAL { Numerator: 50, Denominator: 1 };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from[0] as u32,
            InputHeight: from[1] as u32,
            OutputFrameRate: rate,
            OutputWidth: to[0] as u32,
            OutputHeight: to[1] as u32,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let rect = |size: [usize; 2]| RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 };
        unsafe {
            let kinds = self.video_device.CreateVideoProcessorEnumerator(&content)?;
            let processor = self.video_device.CreateVideoProcessor(&kinds, 0)?;
            let (mut input, mut output) = (None, None);
            let description = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            self.video_device.CreateVideoProcessorInputView(source, &kinds, &description, Some(&mut input))?;
            let description = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            self.video_device.CreateVideoProcessorOutputView(target, &kinds, &description, Some(&mut output))?;
            let context = &self.video_context;
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&rect(from)));
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&rect(to)));
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: source_color });
            context.VideoProcessorSetOutputColorSpace(&processor, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: target_color });
            // Otherwise drivers add their own changes to color and contrast.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            Ok(Pass { processor, input: input.context("no input")?, output: output.context("no output")? })
        }
    }

    fn process(&self, pass: &Pass) -> Result<()> {
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(pass.input.clone())), ..Default::default() };
        let result = unsafe { self.video_context.VideoProcessorBlt(&pass.processor, &pass.output, 0, std::slice::from_ref(&stream)) };
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        Ok(result?)
    }

    fn turn_on(&self, processor: &ID3D11VideoProcessor) -> Result<()> {
        let context = &self.video_context;
        unsafe {
            match self.maker {
                Maker::Nvidia => {
                    let mut available = 0u32;
                    ok(context.VideoProcessorGetStreamExtension(processor, 0, &NVIDIA, 4, (&raw mut available).cast()))?;
                    if available == 0 {
                        bail!("this card or driver does not have it");
                    }
                    // Version 1, method 2 (super resolution), on.
                    let on = [1u32, 2, 1];
                    ok(context.VideoProcessorSetStreamExtension(processor, 0, &NVIDIA, 12, on.as_ptr().cast()))
                }
                Maker::Intel => {
                    #[repr(C)]
                    struct Setting(u32, *const c_void);
                    let size = size_of::<Setting>() as u32;
                    let (version, mode, scaling) = (3u32, 1u32, 2u32);
                    for (function, value) in [(0x01, &version), (0x20, &mode)] {
                        let setting = Setting(function, (&raw const *value).cast());
                        ok(context.VideoProcessorSetOutputExtension(processor, &INTEL, size, (&raw const setting).cast()))?;
                    }
                    let setting = Setting(0x37, (&raw const scaling).cast());
                    ok(context.VideoProcessorSetStreamExtension(processor, 0, &INTEL, size, (&raw const setting).cast()))
                }
                #[cfg(test)]
                Maker::Any => Ok(()),
            }
        }
    }
}

fn adapters() -> Result<Vec<IDXGIAdapter1>> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        Ok((0..).map_while(|i| factory.EnumAdapters1(i).ok()).collect())
    }
}

/// These calls return the HRESULT as a plain number.
fn ok(result: i32) -> Result<()> {
    Ok(windows::core::HRESULT(result).ok()?)
}

fn swap_red_blue(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        *p = [p[2], p[1], p[0], 255];
    }
}
