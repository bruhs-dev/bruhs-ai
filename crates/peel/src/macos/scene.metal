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

struct Sprite { float4 position [[position]]; float2 uv; };

vertex Sprite sprite_vertex(constant float4 &rect [[buffer(0)]],
                            uint id [[vertex_id]]) {
    float2 uv = float2(id & 1, id >> 1);
    float2 p = rect.xy + uv * rect.zw;
    return {float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), uv};
}

fragment float4 sprite_fragment(Sprite in [[stage_in]],
                                texture2d<float> image [[texture(0)]]) {
    constexpr sampler tex(filter::nearest, address::clamp_to_edge);
    return image.sample(tex, in.uv);
}

struct Shape { float4 endpoints; float4 fill; float4 ink; float4 style; };
struct Edge {
    float4 position [[position]];
    float2 local;
    float2 span [[flat]];
    float2 pen [[flat]];
    float4 fill [[flat]];
    float4 ink;
};

float edge_distance(float2 a, float2 b, float2 p) {
    float2 v = b - a;
    return dot(float2(-v.y, v.x), p - a) / max(length(v), 0.00001);
}

vertex Edge shape_vertex(device const Shape *shapes [[buffer(0)]],
                         constant float2 *origins [[buffer(1)]],
                         uint id [[vertex_id]], uint instance [[instance_id]]) {
    Shape q = shapes[instance];
    float2 a = origins[instance], delta = q.endpoints.zw;
    float2 corner = float2(id & 1, id >> 1);
    if (q.style.y == 3) {
        float2 p = (a + corner * delta) / q.style.zw;
        return {float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1), q.ink.xy + corner * delta,
                float2(0), q.style.xy, q.fill, float4(0)};
    }
    if (q.style.y == 2) {
        float2 b = a + delta, c = a + q.ink.xy;
        float2 pos = mix(min(a, min(b, c)) - 1, max(a, max(b, c)) + 1, corner);
        float2 clip = pos / q.style.zw;
        float3 edges = sign(edge_distance(a, b, c)) * float3(
            edge_distance(a, b, pos), edge_distance(b, c, pos), edge_distance(c, a, pos));
        return {float4(clip.x * 2 - 1, 1 - clip.y * 2, 0, 1), float2(0), float2(0),
                q.style.xy, q.fill, float4(edges, 0)};
    }
    bool line = q.style.y > 0;
    float radius = q.style.x * 0.5;
    float2 span = line ? float2(length(delta), 0) : delta;
    float2 local = mix(float2(-1.0 - radius), span + 1.0 + radius, corner);
    float2 dir = line ? delta / max(span.x, 0.00001) : float2(1, 0);
    float2 p = (a + local.x * dir + local.y * float2(-dir.y, dir.x)) / q.style.zw;
    return {float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1), local, span,
            float2(radius, q.style.y), q.fill, q.ink};
}

float coverage(float2 pos, float2 extent, float2 inset) {
    float2 area = saturate(min(pos + 0.5, extent - inset) - max(pos - 0.5, inset));
    return area.x * area.y;
}

fragment float4 shape_fragment(Edge in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    if (in.pen.y == 3) {
        return in.fill * atlas.read(uint2(in.local)).r;
    }
    float r = in.pen.x;
    if (in.pen.y == 2) {
        return in.fill * saturate(0.5 + min(in.ink.x, min(in.ink.y, in.ink.z)));
    }
    if (in.pen.y > 0) {
        return in.ink * coverage(in.local, in.span, float2(0, -r));
    }
    float fill = coverage(in.local, in.span, float2(0));
    float stroke = coverage(in.local, in.span, float2(-r))
                 - coverage(in.local, in.span, float2(r));
    return in.ink * stroke + in.fill * fill * (1 - stroke * in.ink.a);
}
