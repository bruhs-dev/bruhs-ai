#include <metal_stdlib>
using namespace metal;

struct Quad { float4 rect; float4 color; };
struct Paint { float4 position [[position]]; float4 color; };

vertex Paint vertex_main(constant Quad *quads [[buffer(0)]],
                         uint vertex_id [[vertex_id]],
                         uint instance_id [[instance_id]]) {
    Quad q = quads[instance_id];
    float2 corner = float2(vertex_id & 1, vertex_id >> 1);
    float2 p = q.rect.xy + corner * q.rect.zw;
    return {float4(2.0 * p.x - 1.0, 1.0 - 2.0 * p.y, 0.0, 1.0), q.color};
}

fragment float4 fragment_main(Paint in [[stage_in]]) {
    return in.color;
}
