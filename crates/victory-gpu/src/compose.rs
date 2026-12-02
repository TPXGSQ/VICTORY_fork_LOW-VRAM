//! Two presented planes as one image: the console's display puts the second
//! (the interface) over the first (the scene), each scaled to the screen.
//! Grand Theft Auto VI presents so on Series S.

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};

use crate::host::Host;

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=6, b0, visibility=SHADER_VISIBILITY_PIXEL), DescriptorTable(SRV(t0, numDescriptors=2), visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP)"
cbuffer ColorSpace : register(b0) {
    uint scene_linear;
    uint over_linear;
    float shadow_lift;
    float sharpen;
    float2 scene_size;
};
Texture2D<float4> scene : register(t0);
Texture2D<float4> over : register(t1);
SamplerState smooth_ : register(s0);
struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
// Bit-level NaN/Inf-safe saturate. Every non-finite value (NaN and +/-Inf,
// i.e. |x| >= +Inf) is clamped to 0 in 'dark' mode or 1 in 'white' mode.
// The 2026.11.30.03 tree mapped them to 1.0 (white), turning a stray NaN
// in a material into a bright white flash; 'dark' is this fork's measured
// baseline with no flashing at all (2026-12-01, §17). The sun stays black
// on this baseline because VICTORY_NAN_SCRUB zeroes its +Inf at the
// pixel-shader export, before the composer ever sees it; that is the known
// cosmetic cost of the no-flashing picture.
// VICTORY_COMPOSE_NAN=0 is plain saturate.
float clean1(float x) {
#if CLEAN
#if CLEAN_WHITE
    return (asuint(x) & 0x7FFFFFFFu) > 0x7F800000u ? 1.0 : saturate(x);
#else
    return (asuint(x) & 0x7FFFFFFFu) >= 0x7F800000u ? 0.0 : saturate(x);
#endif
#else
    return saturate(x);
#endif
}
float3 clean(float3 x) {
    return float3(clean1(x.r), clean1(x.g), clean1(x.b));
}
float3 linear_to_srgb(float3 c) {
    c = clean(c);
    return (c <= 0.0031308) ? (c * 12.92) : (1.055 * pow(max(c, 0.0031308), 1.0 / 2.4) - 0.055);
}
[RootSignature(RS)]
V vs(uint id : SV_VertexID) {
    V v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.at = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}
[RootSignature(RS)]
float4 ps(V v) : SV_Target {
    float4 s = scene.SampleLevel(smooth_, v.uv, 0);
    float4 o = over.SampleLevel(smooth_, v.uv, 0);
#if SHARPEN
    // Five-tap unsharp mask, applied only to the scene and before tone/color
    // conversion. The overlay's alpha gates it out, keeping menus and text
    // untouched. scene_size is the input plane size, not the swap-chain size.
    if (sharpen > 0.0 && clean1(o.a) < 0.999) {
        float2 px = 1.0 / max(scene_size, float2(1, 1));
        float3 n = scene.SampleLevel(smooth_, v.uv + float2(0, -px.y), 0).rgb;
        float3 e = scene.SampleLevel(smooth_, v.uv + float2(px.x, 0), 0).rgb;
        float3 w = scene.SampleLevel(smooth_, v.uv - float2(px.x, 0), 0).rgb;
        float3 b = scene.SampleLevel(smooth_, v.uv - float2(0, px.y), 0).rgb;
        float3 lo = min(min(min(n, e), min(w, b)), s.rgb);
        float3 hi = max(max(max(n, e), max(w, b)), s.rgb);
        // Local clamping suppresses amplification of noisy/aliased edges.
        s.rgb = clamp(s.rgb * (1.0 + 4.0 * sharpen) - (n + e + w + b) * sharpen, lo, hi);
    }
#endif
    if (shadow_lift > 0.0 && abs(shadow_lift - 1.0) > 1e-4) {
        s.rgb = pow(max(s.rgb, 0.0), 1.0 / shadow_lift);
    }
    if (scene_linear != 0 && over_linear != 0) {
        return float4(linear_to_srgb(o.rgb + s.rgb * (1 - clean1(o.a))), 1);
    }
    if (scene_linear != 0) {
        s.rgb = linear_to_srgb(s.rgb);
    }
    if (over_linear != 0) {
        o.rgb = linear_to_srgb(o.rgb);
    }
    return float4(clean(o.rgb + s.rgb * (1 - clean1(o.a))), 1);
}
"#;

pub(crate) struct Composer {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    views: Vec<ID3D12DescriptorHeap>,
    step: u32,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Composer {}
// SAFETY: as above.
unsafe impl Sync for Composer {}

/// How the composer handles a non-finite pixel (`VICTORY_COMPOSE_NAN`):
/// - unset / `dark`: clamp NaN *and* +/-Inf to black. This is the §17
///   baseline the player judged "almost perfect, no flashing"; a stray
///   non-finite value then shows as a dark speck rather than a white flash.
///   The sun is unaffected here -- its +Inf used to be zeroed upstream by
///   `VICTORY_NAN_SCRUB`, which is now fixed in `emit/lower.rs`.
/// - `white`: the 2026.11.30.03 behaviour, non-finite -> 1.0 (white flashes).
/// - `0` / `off`: plain `saturate`, as before.
fn clean() -> (bool, bool) {
    static MODE: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let value = std::env::var("VICTORY_COMPOSE_NAN").unwrap_or_default();
        match value.as_str() {
            "0" | "off" => (false, false),
            "white" => (true, true),
            _ => (true, false),
        }
    })
}

/// Optional final-stage scene sharpening (`VICTORY_COMPOSE_SHARPEN`, 0..=1).
/// Default 0 preserves the approved picture byte-for-byte at the shader level.
fn sharpen() -> f32 {
    static VALUE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("VICTORY_COMPOSE_SHARPEN")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .filter(|v: &f32| v.is_finite() && (0.0..=1.0).contains(v))
            .unwrap_or(0.0)
    })
}

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let (on, white) = clean();
    let source = format!(
        "#define CLEAN {}\n#define CLEAN_WHITE {}\n#define SHARPEN {}\n{SOURCE}",
        u8::from(on),
        u8::from(white),
        u8::from(sharpen() > 0.0)
    );
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; the out pointer is
    // ours.
    unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("compose"),
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

impl Composer {
    pub(crate) fn new(host: &Host, format: DXGI_FORMAT) -> windows::core::Result<Self> {
        let (vs, ps) = (
            compile(s!("vs"), s!("vs_5_1"))?,
            compile(s!("ps"), s!("ps_5_1"))?,
        );
        // SAFETY: the blobs' own bytes, alive through the calls.
        unsafe {
            let bytes = |b: &ID3DBlob| {
                std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
            };
            let device = &host.device;
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes(&vs))?;
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE {
                pShaderBytecode: b.GetBufferPointer(),
                BytecodeLength: b.GetBufferSize(),
            };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(&vs),
                PS: code(&ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            desc.BlendState.RenderTarget[0].RenderTargetWriteMask =
                D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let pso = device.CreateGraphicsPipelineState(&desc)?;
            Ok(Composer {
                root,
                pso,
                views: Vec::new(),
                step: device
                    .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV),
            })
        }
    }

    /// Each presenter command-list slot owns its own pair of SRVs. The swap
    /// chain may have several outstanding presents; the slot is selected by
    /// the completion fence, and its descriptors are only overwritten on reuse.
    pub(crate) fn record(
        &mut self,
        host: &Host,
        slot: usize,
        list: &ID3D12GraphicsCommandList,
        planes: [(&ID3D12Resource, DXGI_FORMAT); 2],
        back: &ID3D12Resource,
        (width, height): (u32, u32),
    ) -> windows::core::Result<()> {
        while self.views.len() <= slot {
            let heap = unsafe {
                host.device
                    .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                        Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                        NumDescriptors: 2,
                        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                        NodeMask: 0,
                    })?
            };
            self.views.push(heap);
        }
        let views = &self.views[slot];
        // SAFETY: an open list; the views are made in slots no frame in flight
        // reads; live textures.
        unsafe {
            let (cpu, gpu) = (
                views.GetCPUDescriptorHandleForHeapStart(),
                views.GetGPUDescriptorHandleForHeapStart(),
            );
            for (i, plane) in planes.iter().enumerate() {
                let at = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: cpu.ptr + (i * self.step as usize),
                };
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: plane.1,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV {
                            MipLevels: 1,
                            ..Default::default()
                        },
                    },
                };
                host.device
                    .CreateShaderResourceView(Some(plane.0), Some(&desc), at);
            }
            let rtv = host.rtv(Some(back), None);
            let scene_desc = unsafe { planes[0].0.GetDesc() };
            let (scene_width, scene_height) =
                (scene_desc.Width as f32, scene_desc.Height as f32);
            let constants = [
                u32::from(is_linear_srv(planes[0].1)),
                u32::from(is_linear_srv(planes[1].1)),
                shadow_lift().to_bits(),
                sharpen().to_bits(),
                scene_width.to_bits(),
                scene_height.to_bits(),
            ];
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(views.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            list.SetGraphicsRoot32BitConstants(0, 6, constants.as_ptr().cast(), 0);
            list.SetGraphicsRootDescriptorTable(1, gpu);
            list.IASetPrimitiveTopology(
                windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            );
            list.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            list.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            list.DrawInstanced(3, 1, 0, 0);
        }
        Ok(())
    }
}

/// Shadow lift factor in compositor (`VICTORY_SHADOW_LIFT`, default 1.2 in runtime, 1.0 in test).
fn shadow_lift() -> f32 {
    static LIFT: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *LIFT.get_or_init(|| {
        std::env::var("VICTORY_SHADOW_LIFT")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .filter(|v: &f32| v.is_finite() && *v > 0.0)
            .unwrap_or(if cfg!(test) { 1.0 } else { 1.2 })
    })
}

/// Whether an SRV of `format` yields linear-space values while the presenter's
/// `R8G8B8A8_UNORM` swap chain expects sRGB-encoded output.
fn is_linear_srv(format: DXGI_FORMAT) -> bool {
    matches!(format.0, 9 | 10 | 11 | 13 | 26 | 29 | 67 | 91)
}

/// Select a legal float-sampled view of a display plane, preserving a typed
/// resource's format. Typeless resources use the corresponding display type.
pub(crate) fn view(d: &D3D12_RESOURCE_DESC) -> Option<DXGI_FORMAT> {
    if d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || d.DepthOrArraySize != 1
        || d.SampleDesc.Count != 1
        || d.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
    {
        return None;
    }
    match d.Format.0 {
        9 => Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
        23 => Some(DXGI_FORMAT_R10G10B10A2_UNORM),
        27 => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        90 => Some(DXGI_FORMAT_B8G8R8A8_UNORM),
        10 | 11 | 13 | 24 | 26 | 28 | 29 | 31 | 67 | 87 | 91 => Some(d.Format),
        _ => None,
    }
}

#[cfg(all(test, feature = "diagnostics"))]
mod tests {
    use super::*;

    fn create_test_rt(host: &Host, width: u64, format: DXGI_FORMAT) -> ID3D12Resource {
        let mut resource = None;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        // SAFETY: plain default-heap render target allocation for test readback.
        unsafe {
            host.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    None,
                    &mut resource,
                )
                .unwrap()
        };
        resource.unwrap()
    }

    fn run_compose_readback(
        base_format: DXGI_FORMAT,
        base_clear: [f32; 4],
        overlay_format: DXGI_FORMAT,
        overlay_colors: [[f32; 4]; 3],
    ) -> Option<[u8; 12]> {
        let Some(host) = crate::host::host() else {
            eprintln!("skipping display-plane readback: no D3D12 device");
            return None;
        };
        let out_format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut compositor = Composer::new(host, out_format).unwrap();
        let list = host.new_list().unwrap();
        let base = create_test_rt(host, 1, base_format);
        let overlay = create_test_rt(host, 3, overlay_format);
        let output = create_test_rt(host, 3, out_format);
        let target = D3D12_RESOURCE_STATE_RENDER_TARGET;
        let read = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        let cmds = &list.list;
        // SAFETY: valid test resources recorded into an exclusive open command list.
        unsafe {
            cmds.ClearRenderTargetView(host.rtv(Some(&base), None), &base_clear, None);
            let overlay_rtv = host.rtv(Some(&overlay), None);
            for (i, color) in overlay_colors.iter().enumerate() {
                let rect = windows::Win32::Foundation::RECT {
                    left: i as i32,
                    right: i as i32 + 1,
                    top: 0,
                    bottom: 1,
                };
                cmds.ClearRenderTargetView(overlay_rtv, color, Some(&[rect]));
            }
            cmds.ResourceBarrier(&[
                crate::host::transition(&base, target, read),
                crate::host::transition(&overlay, target, read),
            ]);
            compositor
                .record(
                    host,
                    0,
                    cmds,
                    [(&base, base_format), (&overlay, overlay_format)],
                    &output,
                    (3, 1),
                )
                .unwrap();
            cmds.ResourceBarrier(&[crate::host::transition(
                &output,
                target,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            let (buffer, footprint) =
                crate::capture::read_back(&host.device, cmds, &output).unwrap();
            list.close();
            host.execute(&[&list]);
            host.device.GetDeviceRemovedReason().unwrap();
            let mut mapped = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut mapped)).unwrap();
            let start = mapped.cast::<u8>().add(footprint.Offset as usize);
            let pixels: [u8; 12] = std::slice::from_raw_parts(start, 12).try_into().unwrap();
            buffer.Unmap(0, None);
            Some(pixels)
        }
    }

    #[test]
    fn composes_scaled_premultiplied_plane_on_gpu() {
        let Some(pixels) = run_compose_readback(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            [0.5, 0.0, 0.0, 1.0],
            DXGI_FORMAT_R8G8B8A8_UNORM,
            [[0.0, 0.0, 0.0, 0.0], [0.0, 0.5, 0.0, 0.5], [0.0, 0.0, 1.0, 1.0]],
        ) else {
            return;
        };
        for (actual, expected) in pixels
            .iter()
            .zip([128, 0, 0, 255, 64, 128, 0, 255, 0, 0, 255, 255])
        {
            assert!(
                actual.abs_diff(expected) <= 1,
                "unexpected composite {pixels:?}"
            );
        }
        eprintln!("D3D12 display-plane readback RGBA: {pixels:?}");
    }

    #[test]
    fn composes_srgb_scene_into_unorm_backbuffer_on_gpu() {
        // Linear 0.214 encodes to ~0.500 sRGB (~128/255) instead of being written
        // unencoded (~55/255) into an R8G8B8A8_UNORM swap chain.
        let Some(pixels) = run_compose_readback(
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            [0.214, 0.0, 0.0, 1.0],
            DXGI_FORMAT_R8G8B8A8_UNORM,
            [[0.0, 0.0, 0.0, 0.0], [0.0, 0.5, 0.0, 0.5], [0.0, 0.0, 1.0, 1.0]],
        ) else {
            return;
        };
        for (actual, expected) in pixels
            .iter()
            .zip([128, 0, 0, 255, 64, 128, 0, 255, 0, 0, 255, 255])
        {
            assert!(
                actual.abs_diff(expected) <= 2,
                "unexpected sRGB->UNORM composite {pixels:?}"
            );
        }
        assert!(is_linear_srv(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB));
        assert!(is_linear_srv(DXGI_FORMAT_R16G16B16A16_FLOAT));
        assert!(!is_linear_srv(DXGI_FORMAT_R8G8B8A8_UNORM));
    }
}
