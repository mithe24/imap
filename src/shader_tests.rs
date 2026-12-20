use naga::{Binding, ScalarKind, ShaderStage, TypeInner, VectorSize};
use std::mem::{offset_of, size_of};

use crate::camera::ViewUniform;
use crate::mesh::Vertex;
use crate::overlay::{Marker, Segment};
use crate::palette::Palette;

#[test]
fn renderer_shader_matches_buffer_layouts() {
    let shader =
        naga::front::wgsl::parse_str(include_str!("renderer/shader.wgsl"))
            .expect("valid renderer WGSL");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&shader)
    .expect("shader validates with baseline capabilities");

    use ScalarKind::{Float, Uint};
    use VectorSize::Bi;
    for (name, stride, expected) in [
        (
            "vs_main",
            size_of::<Vertex>(),
            &[
                (offset_of!(Vertex, position), Float, Some(Bi)),
                (offset_of!(Vertex, color), Uint, None),
                (offset_of!(Vertex, symbol_uv), Float, Some(Bi)),
            ][..],
        ),
        (
            "vs_marker",
            size_of::<Marker>(),
            &[
                (offset_of!(Marker, position), Float, Some(Bi)),
                (offset_of!(Marker, color), Uint, None),
                (offset_of!(Marker, radius), Float, None),
            ][..],
        ),
        (
            "vs_segment",
            size_of::<Segment>(),
            &[
                (offset_of!(Segment, a), Float, Some(Bi)),
                (offset_of!(Segment, b), Float, Some(Bi)),
                (offset_of!(Segment, color), Uint, None),
                (offset_of!(Segment, width), Float, None),
            ][..],
        ),
    ] {
        let entry = shader
            .entry_points
            .iter()
            .find(|entry| {
                entry.name == name && entry.stage == ShaderStage::Vertex
            })
            .unwrap_or_else(|| panic!("missing vertex entry {name}"));
        let attributes: Vec<_> = entry
            .function
            .arguments
            .iter()
            .filter_map(|arg| {
                let Some(Binding::Location { location, .. }) = &arg.binding
                else {
                    return None;
                };
                let (scalar, size) = match shader.types[arg.ty].inner {
                    TypeInner::Scalar(scalar) => (scalar, None),
                    TypeInner::Vector { scalar, size } => (scalar, Some(size)),
                    ref other => panic!("unexpected attribute type {other:?}"),
                };
                let bytes = usize::from(scalar.width)
                    * size.map_or(1, |size| size as usize);
                Some((*location, scalar.kind, size, bytes))
            })
            .collect();
        assert_eq!(attributes.len(), expected.len(), "{name}");
        let mut offset = 0;
        for (index, ((location, kind, size, bytes), expected)) in
            attributes.into_iter().zip(expected).enumerate()
        {
            assert_eq!(location as usize, index, "{name}");
            assert_eq!((offset, kind, size), *expected, "{name}");
            offset += bytes;
        }
        assert_eq!(offset, stride, "{name}");
    }

    let uniform = |binding| {
        shader
            .global_variables
            .iter()
            .find(|(_, variable)| {
                variable.binding
                    == Some(naga::ResourceBinding { group: 0, binding })
                    && variable.space == naga::AddressSpace::Uniform
            })
            .unwrap()
            .1
            .ty
    };
    let TypeInner::Struct { members, span } = &shader.types[uniform(0)].inner
    else {
        panic!("view uniform should be a struct");
    };
    assert_eq!(*span as usize, size_of::<ViewUniform>());
    let fields: Vec<_> = members
        .iter()
        .map(|field| (field.name.as_deref(), field.offset as usize))
        .collect();
    assert_eq!(
        fields,
        [
            (Some("center"), offset_of!(ViewUniform, center)),
            (Some("scale"), offset_of!(ViewUniform, scale)),
            (Some("pixel"), offset_of!(ViewUniform, pixel)),
            (Some("pad"), offset_of!(ViewUniform, pad)),
        ]
    );
    let mut layouts = naga::proc::Layouter::default();
    layouts.update(shader.to_ctx()).unwrap();
    assert_eq!(layouts[uniform(1)].size as usize, size_of::<Palette>());
}
