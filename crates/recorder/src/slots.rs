//! The buffers the compositor fills and the encoder reads.

use std::os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use gstreamer as gst;
use gstreamer_allocators as gst_alloc;
use gstreamer_video as gst_video;
use wayland_client::QueueHandle;
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_shm};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::Flags;

use crate::wayland::{Constraints, State};

const XR24: u32 = u32::from_le_bytes(*b"XR24");
const AR24: u32 = u32::from_le_bytes(*b"AR24");

/// Where the buffers live.
#[derive(Clone, Debug)]
pub enum Kind {
    /// On the graphics card, with one of these modifiers if the encoder's side is choosy.
    Card {
        only: Option<Vec<u64>>,
    },
    Memory,
}

/// One buffer. It is free when nothing but the slot holds `in_use`.
pub struct Slot {
    pub buffer: WlBuffer,
    memory: gst::Memory,
    offsets: Vec<usize>,
    strides: Vec<i32>,
    format: gst_video::VideoFormat,
    size: (u32, u32),
    in_use: Arc<()>,
}

impl Slot {
    pub fn free(&self) -> bool {
        Arc::strong_count(&self.in_use) == 1
    }

    /// Keeps the slot from being filled again until dropped.
    pub fn hold(&self) -> Arc<()> {
        self.in_use.clone()
    }

    /// The slot's picture for the pipeline. The memory is shared, not copied.
    pub fn picture(
        &self,
        pts: gst::ClockTime,
        crop: Option<crate::fit::Area>,
    ) -> Result<gst::Buffer> {
        let mut picture = gst::Buffer::new();
        {
            let picture = picture.get_mut().expect("just made");
            picture.append_memory(self.memory.clone());
            picture.set_pts(pts);
            if self.format == gst_video::VideoFormat::DmaDrm {
                // The safe constructor knows no planes for this format.
                let (mut offsets, mut strides) = ([0usize; 4], [0i32; 4]);
                offsets[..self.offsets.len()].copy_from_slice(&self.offsets);
                strides[..self.strides.len()].copy_from_slice(&self.strides);
                unsafe {
                    gst_video::ffi::gst_buffer_add_video_meta_full(
                        picture.as_mut_ptr(),
                        0,
                        gst::glib::translate::IntoGlib::into_glib(self.format),
                        self.size.0,
                        self.size.1,
                        self.offsets.len() as u32,
                        &offsets,
                        &strides,
                    );
                }
            } else {
                gst_video::VideoMeta::add_full(
                    picture,
                    gst_video::VideoFrameFlags::empty(),
                    self.format,
                    self.size.0,
                    self.size.1,
                    &self.offsets,
                    &self.strides,
                )?;
            }
            if let Some(crop) = crop {
                gst_video::VideoCropMeta::add(picture, crop);
            }
        }
        Ok(picture)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

pub struct Slots {
    pub slots: Vec<Slot>,
    /// What the pipeline is told about the pictures.
    pub caps: gst::Caps,
}

const COLORS: &str = "framerate=0/1,colorimetry=1:1:5:1,pixel-aspect-ratio=1/1";

/// The card's render node and its driver's name.
pub fn card(constraints: &Constraints) -> Option<(String, String)> {
    let device = constraints.device?;
    let (major, minor) = (libc::major(device), libc::minor(device));
    let at = format!("/sys/dev/char/{major}:{minor}/device");
    let driver = std::fs::read_link(format!("{at}/driver")).ok()?;
    let driver = driver.file_name()?.to_string_lossy().into_owned();
    let node = std::fs::read_dir(format!("{at}/drm"))
        .ok()?
        .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
        .find(|n| n.starts_with("renderD"))?;
    Some((format!("/dev/dri/{node}"), driver))
}

pub fn allocate(
    state: &State,
    constraints: &Constraints,
    kind: &Kind,
    count: usize,
    qh: &QueueHandle<State>,
) -> Result<Slots> {
    match kind {
        Kind::Card { only } => on_card(state, constraints, only.as_deref(), count, qh),
        Kind::Memory => in_memory(state, constraints, count, qh),
    }
}

fn in_memory(
    state: &State,
    constraints: &Constraints,
    count: usize,
    qh: &QueueHandle<State>,
) -> Result<Slots> {
    let (w, h) = constraints.size;
    let known = |format: &wl_shm::Format| {
        Some(match format {
            wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888 => gst_video::VideoFormat::Bgrx,
            wl_shm::Format::Xbgr8888 | wl_shm::Format::Abgr8888 => gst_video::VideoFormat::Rgbx,
            _ => return None,
        })
    };
    let (wire, format) = constraints
        .shm
        .iter()
        .find_map(|f| Some((*f, known(f)?)))
        .context("no shared memory format in common")?;
    let shm = state.shm.as_ref().context("no wl_shm")?;
    let allocator = gst_alloc::FdAllocator::new();
    let stride = w * 4;
    let size = stride as usize * h as usize;
    let mut slots = Vec::new();
    for _ in 0..count {
        let fd = unsafe { libc::memfd_create(c"astrograph-recording".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error()).context("memfd");
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(fd.as_raw_fd(), size as libc::off_t) } != 0 {
            return Err(std::io::Error::last_os_error()).context("memfd size");
        }
        let pool = shm.create_pool(fd.as_fd(), i32::try_from(size)?, qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, stride as i32, wire, qh, ());
        pool.destroy();
        let memory = unsafe {
            allocator.alloc(
                fd.into_raw_fd(),
                size,
                gst_alloc::FdMemoryFlags::KEEP_MAPPED,
            )?
        };
        slots.push(Slot {
            buffer,
            memory,
            offsets: vec![0],
            strides: vec![stride as i32],
            format,
            size: (w, h),
            in_use: Arc::new(()),
        });
    }
    let caps = format!("video/x-raw,format={format},width={w},height={h},{COLORS}").parse()?;
    Ok(Slots { slots, caps })
}

fn on_card(
    state: &State,
    constraints: &Constraints,
    only: Option<&[u64]>,
    count: usize,
    qh: &QueueHandle<State>,
) -> Result<Slots> {
    let (w, h) = constraints.size;
    let (node, _) = card(constraints).context("no graphics card named")?;
    let dmabuf = state.dmabuf.as_ref().context("no zwp_linux_dmabuf_v1")?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&node)
        .context("open the render node")?;
    let device = gbm::Device::new(file).context("gbm")?;
    let (fourcc, modifiers) = [XR24, AR24]
        .into_iter()
        .find_map(|fourcc| {
            let mut modifiers = constraints.dmabuf.get(&fourcc)?.clone();
            modifiers.retain(|m| {
                *m != u64::from(gbm::Modifier::Invalid) && only.is_none_or(|o| o.contains(m))
            });
            (!modifiers.is_empty()).then_some((fourcc, modifiers))
        })
        .context("no buffer layout in common")?;
    let allocator = gst_alloc::DmaBufAllocator::new();
    let mut slots = Vec::new();
    let mut layout = None;
    for _ in 0..count {
        // Every buffer gets the first one's layout, since the pipeline is told only one.
        let wanted = layout.map_or_else(|| modifiers.clone(), |m| vec![m]);
        let object = device
            .create_buffer_object_with_modifiers2::<()>(
                w,
                h,
                gbm::Format::try_from(fourcc)?,
                wanted.into_iter().map(gbm::Modifier::from),
                gbm::BufferObjectFlags::RENDERING,
            )
            .context("gbm buffer")?;
        let modifier = u64::from(object.modifier());
        layout = Some(modifier);
        let params = dmabuf.create_params(qh, ());
        let (mut offsets, mut strides) = (Vec::new(), Vec::new());
        let whole = object.fd_for_plane(0)?;
        let mut planes = Vec::new();
        for plane in 0..object.plane_count() as i32 {
            planes.push(object.fd_for_plane(plane)?);
            params.add(
                planes.last().expect("just pushed").as_fd(),
                plane as u32,
                object.offset(plane),
                object.stride_for_plane(plane),
                (modifier >> 32) as u32,
                modifier as u32,
            );
            offsets.push(object.offset(plane) as usize);
            strides.push(object.stride_for_plane(plane) as i32);
        }
        if planes.is_empty() || planes.len() > 4 {
            bail!("a buffer with {} planes", planes.len());
        }
        let buffer = params.create_immed(w as i32, h as i32, fourcc, Flags::empty(), qh, ());
        params.destroy();
        let size = unsafe { libc::lseek(whole.as_raw_fd(), 0, libc::SEEK_END) };
        if size <= 0 {
            bail!("a buffer without a size");
        }
        let memory = unsafe { allocator.alloc(whole.into_raw_fd(), size as usize)? };
        slots.push(Slot {
            buffer,
            memory,
            offsets,
            strides,
            format: gst_video::VideoFormat::DmaDrm,
            size: (w, h),
            in_use: Arc::new(()),
        });
    }
    let name = String::from_utf8_lossy(&fourcc.to_le_bytes()).into_owned();
    let layout = match layout {
        Some(m) if m != 0 => format!("{name}:0x{m:016x}"),
        _ => name,
    };
    let caps = format!(
        "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=(string){layout},width={w},height={h},{COLORS}"
    )
    .parse()?;
    Ok(Slots { slots, caps })
}
