// One instance per cut-paper shape. Only the supporting quad is clipped or
// rounded to pixel boundaries. Its contours stay at their subpixel positions.
// Kinds: 0 solid, 1 vertical gradient, 2 polygon, 3 oval, 4 dome, 5 arch, 6 glow.
struct Shape {
    float4 quad;          // left, top, right, bottom in clip space
    float4 color;
    float4 style;         // kind, optional bottom color or rim width
    float4 a, b, c;
};
cbuffer Shapes : register(b0) { Shape shapes[512]; };

struct Varyings {
    float4 pos : SV_Position;
    nointerpolation float4 color : COLOR0;
    nointerpolation float4 style : TEXCOORD0;
    nointerpolation float4 a : TEXCOORD1;
    nointerpolation float4 b : TEXCOORD2;
    nointerpolation float4 c : TEXCOORD3;
};

Varyings vs(uint corner : SV_VertexID, uint id : SV_InstanceID) {
    Shape s = shapes[id];
    Varyings o;
    o.pos = float4((corner & 1) ? s.quad.z : s.quad.x, (corner & 2) ? s.quad.w : s.quad.y, 0, 1);
    o.color = s.color;
    o.style = s.style;
    o.a = s.a;
    o.b = s.b;
    o.c = s.c;
    return o;
}

// Opposite half-planes bound each strip. Subtract the uncovered parts of
// both edges so that even a moving hairline thinner than a pixel stays dim.
float coverage(float4 distances, float width) {
    float4 inside = saturate(0.5 + distances / width);
    float2 strips = saturate(inside.xy + inside.zw - 1);
    return strips.x * strips.y;
}

float4 ps(Varyings i) : SV_Target {
    float2 p = i.pos.xy;
    float3 rgb = i.color.rgb;
    float alpha = i.color.a;
    float kind = i.style.x;
    if (kind <= 1) {
        // Axis-aligned rectangles, optionally with a vertical color ramp.
        alpha *= coverage(float4(p - i.a.xy, i.a.zw - p), 1.0);
        if (kind == 1) {
            rgb = lerp(rgb, i.style.yzw, saturate((p.y - i.a.y) / (i.a.w - i.a.y)));
        }
    } else if (kind == 2) {
        // Four inward-facing normalized edge equations, including strokes.
        alpha *= coverage(i.a * p.x + i.b * p.y + i.c, 1.15);
    } else {
        float2 n = (p - i.a.xy) * i.a.zw;
        float f = 1 - dot(n, n);
        if (kind < 6) {
            // Convert the implicit ellipse to distance in display pixels.
            // Using the length of its gradient keeps the feather isotropic
            // both at the ends of a flat ellipse and around a clock face.
            float2 g = n * i.a.zw;
            float dist = f * 0.5 * rsqrt(max(dot(g, g), 1e-12));
            float mask = saturate(0.5 + dist / 1.15);
            if (kind >= 4) {
                alpha *= saturate(0.5 + (i.a.y - p.y) / 1.15);
            }
            if (kind == 5) {
                mask -= saturate(0.5 + (dist - i.style.y) / 1.15);
            } else {
                float ramp = (n.y + 1) * (kind == 4 ? 1 : 0.5);
                rgb = lerp(rgb, i.style.yzw, saturate(ramp));
            }
            alpha *= mask;
        } else {
            alpha *= saturate(f) * saturate(f);
        }
    }
    return float4(rgb * alpha, alpha);
}
