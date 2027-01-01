//! Apple MetalFX (macOS 13 en nieuwer).

use anyhow::{Context, Result, bail, ensure};
use libloading::Library;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2::msg_send;
use objc2_metal::*;

pub struct Scaler {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    descriptor: &'static AnyClass,
    sizes: Option<Sizes>,
}

struct Sizes {
    from: [usize; 2],
    to: [usize; 2],
    scaler: Retained<AnyObject>,
    upload: Retained<ProtocolObject<dyn MTLBuffer>>,
    source: Retained<ProtocolObject<dyn MTLTexture>>,
    target: Retained<ProtocolObject<dyn MTLTexture>>,
    download: Retained<ProtocolObject<dyn MTLBuffer>>,
}

impl Scaler {
    pub fn new() -> Result<(Self, &'static str)> {
        // Loaded while running, so that the app still starts on a macOS without MetalFX.
        let library = unsafe { Library::new("/System/Library/Frameworks/MetalFX.framework/MetalFX") }?;
        std::mem::forget(library);
        let descriptor = AnyClass::get(c"MTLFXSpatialScalerDescriptor").context("no MetalFX")?;
        let device = MTLCreateSystemDefaultDevice().context("no Metal")?;
        let supported: bool = unsafe { msg_send![descriptor, supportsDevice: &*device] };
        if !supported {
            bail!("this graphics card does not support MetalFX");
        }
        let queue = device.newCommandQueue().context("no command queue")?;
        Ok((Self { device, queue, descriptor, sizes: None }, "Apple MetalFX"))
    }

    #[cfg(test)]
    pub fn any() -> Option<Self> {
        Self::new().ok().map(|s| s.0)
    }

    pub fn run(&mut self, pixels: &[u8], from: [usize; 2], to: [usize; 2], result: &mut Vec<u8>) -> Result<()> {
        // VLC's thread has no pool of its own; without one every picture would leak.
        autoreleasepool(|_| {
            if self.sizes.as_ref().is_none_or(|s| s.from != from || s.to != to) {
                self.sizes = Some(self.prepare(from, to)?);
            }
            let s = self.sizes.as_ref().context("not prepared")?;
            let length = from[0] * from[1] * 4;
            ensure!(pixels.len() >= length, "picture too small");
            let (zero, slice) = (MTLOrigin { x: 0, y: 0, z: 0 }, |size: [usize; 2]| MTLSize { width: size[0], height: size[1], depth: 1 });
            // SAFETY: the buffers have exactly these sizes, and the graphics card is done with them after waiting.
            unsafe {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), s.upload.contents().as_ptr().cast(), length);
                let commands = self.queue.commandBuffer().context("no command buffer")?;
                let copy = commands.blitCommandEncoder().context("no encoder")?;
                copy.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &s.upload, 0, from[0] * 4, length, slice(from), &s.source, 0, 0, zero,
                );
                copy.endEncoding();
                let _: () = msg_send![&*s.scaler, encodeToCommandBuffer: &*commands];
                let copy = commands.blitCommandEncoder().context("no encoder")?;
                copy.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    &s.target, 0, 0, zero, slice(to), &s.download, 0, to[0] * 4, to[0] * to[1] * 4,
                );
                copy.endEncoding();
                commands.commit();
                commands.waitUntilCompleted();
                ensure!(commands.status() == MTLCommandBufferStatus::Completed, "MetalFX failed: {:?}", commands.error());
                result.clear();
                result.extend_from_slice(std::slice::from_raw_parts(s.download.contents().as_ptr().cast::<u8>(), to[0] * to[1] * 4));
            }
            // What MetalFX leaves in the alpha channel is not documented.
            result.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            Ok(())
        })
    }

    fn prepare(&self, from: [usize; 2], to: [usize; 2]) -> Result<Sizes> {
        let format = MTLPixelFormat::RGBA8Unorm;
        // SAFETY: names and types as in Apple's MTLFXSpatialScaler.h. Color mode 0 is normal video (perceptual), the default.
        unsafe {
            let descriptor: Retained<AnyObject> = msg_send![self.descriptor, new];
            let _: () = msg_send![&*descriptor, setColorTextureFormat: format];
            let _: () = msg_send![&*descriptor, setOutputTextureFormat: format];
            let _: () = msg_send![&*descriptor, setInputWidth: from[0]];
            let _: () = msg_send![&*descriptor, setInputHeight: from[1]];
            let _: () = msg_send![&*descriptor, setOutputWidth: to[0]];
            let _: () = msg_send![&*descriptor, setOutputHeight: to[1]];
            let scaler: Option<Retained<AnyObject>> = msg_send![&*descriptor, newSpatialScalerWithDevice: &*self.device];
            let scaler = scaler.context("MetalFX does not accept this size")?;
            let texture = |size: [usize; 2], usage: MTLTextureUsage| {
                let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, size[0], size[1], false);
                d.setStorageMode(MTLStorageMode::Private);
                d.setUsage(usage);
                self.device.newTextureWithDescriptor(&d).context("no texture")
            };
            let source = texture(from, msg_send![&*scaler, colorTextureUsage])?;
            let target = texture(to, msg_send![&*scaler, outputTextureUsage])?;
            let _: () = msg_send![&*scaler, setInputContentWidth: from[0]];
            let _: () = msg_send![&*scaler, setInputContentHeight: from[1]];
            let _: () = msg_send![&*scaler, setColorTexture: &*source];
            let _: () = msg_send![&*scaler, setOutputTexture: &*target];
            let buffer = |size: [usize; 2]| {
                self.device.newBufferWithLength_options(size[0] * size[1] * 4, MTLResourceOptions::StorageModeShared).context("no buffer")
            };
            Ok(Sizes { from, to, scaler, upload: buffer(from)?, source, target, download: buffer(to)? })
        }
    }
}
