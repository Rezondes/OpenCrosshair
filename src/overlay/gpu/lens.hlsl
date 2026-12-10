Texture2D<float4> screen : register(t0);
Texture2D<float4> cross : register(t1);
Texture2D<float4> previous : register(t2); // the frame captured before `screen`, bound only for the motion lens
Texture2D<float4> changedShare : register(t3); // 1 x 1 from share_ps: how much of the motion lens changed
cbuffer P : register(b0) {
    float2 outCenter; float2 srcCenter; // outCenter: render::Sizes::center
    float2 srcSize; float2 crossSize;
    float factor; float crossExt; float levelsLo; float levelsHi;
    float contrast; float brightness; float gamma; float saturation;
    float sharpness; float hdrWhite; float opacity; float smoothing; // hdrWhite: SDR white in scRGB units, 0 for SDR; smoothing: config::Smoothing in order
    float4 lens[4];   // zoom, invert, filter, motion: shape (0 off, 1 circle, 2 rect), half width, half height, border
    float4 border[4]; // premultiplied border colors
    float4 vision[3]; // daltonization matrix rows
    float4 highlight; // on, hue, width
    float4 extra;     // edge outline strength, unused, middle of the zoom lens from the screen center (render::Sizes::zoom_at)
    float4 tint;      // premultiplied color of the motion marks; 0 shows none
    float4 motion;    // change that starts to count, largest changed share of the lens before the view counts as moving (1: any)
};
static const float3 LUMA = float3(0.299, 0.587, 0.114);
// The CPU twin adds the same nudge, so a quotient a hair below .5 rounds alike.
static const float NUDGE = 1e-3;

float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
// render::outside: distance outside the shape edge, half a pixel beyond the last pixel.
float outside(float4 l, float2 d, float scale) {
    float2 h = (l.yz + 0.5) * scale;
    if (l.x < 1.5) return length(d) - h.x;
    float2 q = abs(d) - h;
    return max(q.x, q.y);
}
bool inside(float4 l, float2 d) { return l.x > 0.5 && outside(l, d, 1) <= 0; }
float2 zoomed(float2 d) { return sign(d) * floor(abs(d) / factor + 0.5 + NUDGE); }
float3 srgb(float3 c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055; }
// An HDR desktop arrives as linear scRGB; map SDR white to 1 so lenses look as on an SDR screen.
float3 loadFrom(Texture2D<float4> t, float2 s) {
    float3 c = t.Load(int3(clamp(srcCenter + s, 0, srcSize - 1), 0)).rgb;
    return hdrWhite > 0 ? srgb(saturate(c / hdrWhite)) : c;
}
float3 load(float2 s) { return loadFrom(screen, s); }
float3 grade(float3 c) {
    c = saturate((c - levelsLo) / (levelsHi - levelsLo));
    c = pow(saturate((c - 0.5) * contrast + 0.5 + brightness), gamma);
    float l = dot(c, LUMA);
    c = saturate(l + (c - l) * saturation);
    c = saturate(float3(dot(vision[0].xyz, c), dot(vision[1].xyz, c), dot(vision[2].xyz, c)));
    if (highlight.x > 0.5) {
        // render::hue and render::highlight_factor.
        float mx = max(c.r, max(c.g, c.b)), d = mx - min(c.r, min(c.g, c.b));
        float h = 0;
        if (d > 0) {
            h = mx == c.r ? (c.g - c.b) / d : mx == c.g ? (c.b - c.r) / d + 2 : (c.r - c.g) / d + 4;
            h *= 60;
            if (h < 0) h += 360;
        }
        float dh = abs(h - highlight.y);
        float w = saturate((highlight.z - min(dh, 360 - dh)) / (highlight.z / 2));
        l = dot(c, LUMA);
        c = saturate(l + (c - l) * (0.15 + 1.45 * w));
    }
    return c;
}
float3 sharpen(float3 c, float2 s) {
    float3 blur = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            blur += load(s + float2(x, y) * 2);
    return saturate(c + (c - blur / 9) * sharpness);
}
// Sobel on the screen luma around s; edges are drawn toward white, a flat area stays as it is.
float3 outline(float3 c, float2 s) {
    float2 g = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            g += dot(load(s + float2(x, y)), LUMA) * float2(x * (2 - abs(y)), y * (2 - abs(x)));
    // Auto contrast stretches the image, so the edges are measured on the same scale.
    return lerp(c, 1, saturate(length(g) * 2 / (levelsHi - levelsLo)) * extra.x);
}
// How strongly the screen at s changed since the previous frame, 0..1.
float moved(float2 s) {
    float3 d = abs(load(s) - loadFrom(previous, s));
    return saturate((max(d.r, max(d.g, d.b)) - motion.x) * 8);
}
float4 over(float4 dst, float4 src) { return src + dst * (1 - src.a); }
// Zoom smoothing. Positions are in screen pixels from the center, a whole number at a pixel center.
float3 bilinear(float2 p, bool sharp) {
    float2 b = floor(p), t = p - b;
    // Sharp bilinear: a block stays flat and only blends over one output pixel at its edge.
    if (sharp) t = saturate((t - 0.5) * factor + 0.5);
    return lerp(lerp(load(b), load(b + float2(1, 0)), t.x), lerp(load(b + float2(0, 1)), load(b + 1), t.x), t.y);
}
float4 catmullRom(float t) {
    return float4(t * (-0.5 + t * (1 - 0.5 * t)), 1 + t * t * (-2.5 + 1.5 * t), t * (0.5 + t * (2 - 1.5 * t)), t * t * (-0.5 + 0.5 * t));
}
float3 bicubic(float2 p) {
    float2 b = floor(p), t = p - b;
    float4 wx = catmullRom(t.x), wy = catmullRom(t.y);
    float3 c = 0;
    [unroll] for (int y = 0; y < 4; y++)
        [unroll] for (int x = 0; x < 4; x++)
            c += wx[x] * wy[y] * load(b + float2(x - 1, y - 1));
    return saturate(c);
}
// The zoom's pixel blocks at an output offset between output pixels, bilinear over them.
float3 blocks(float2 q) {
    float2 b = floor(q), t = q - b;
    return lerp(lerp(load(zoomed(b)), load(zoomed(b + float2(1, 0))), t.x), lerp(load(zoomed(b + float2(0, 1))), load(zoomed(b + 1)), t.x), t.y);
}
// FXAA (the compact variant by Timothy Lottes) over the pixel blocks at output offset d.
float3 fxaa(float2 d) {
    float nw = dot(load(zoomed(d + float2(-1, -1))), LUMA), ne = dot(load(zoomed(d + float2(1, -1))), LUMA);
    float sw = dot(load(zoomed(d + float2(-1, 1))), LUMA), se = dot(load(zoomed(d + float2(1, 1))), LUMA);
    float m = dot(load(zoomed(d)), LUMA);
    float lo = min(m, min(min(nw, ne), min(sw, se))), hi = max(m, max(max(nw, ne), max(sw, se)));
    // Along the edge: across the luma gradient.
    float2 dir = float2((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    float reduce = max((nw + ne + sw + se) * (0.25 / 8), 1.0 / 128);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), -8, 8);
    float3 a = 0.5 * (blocks(d + dir * (1.0 / 3 - 0.5)) + blocks(d + dir * (2.0 / 3 - 0.5)));
    float3 b = a * 0.5 + 0.25 * (blocks(d - dir * 0.5) + blocks(d + dir * 0.5));
    float lb = dot(b, LUMA);
    return lb < lo || lb > hi ? a : b;
}
// Screen color in the zoom lens at output offset d; s is the screen pixel nearest to it.
float3 zoomColor(float2 d, float2 s) {
    if (smoothing < 0.5) return load(s);
    if (smoothing < 2.5) return bilinear(d / factor, smoothing < 1.5);
    if (smoothing < 3.5) return bicubic(d / factor);
    return fxaa(d);
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 d = floor(pos.xy) - outCenter;
    float2 z = d - extra.zw; // from the middle of the zoom lens, which shows the screen center
    bool inZoom = inside(lens[0], z);
    float2 s = inZoom ? zoomed(z) : d;
    bool inInvert = inside(lens[1], s);
    bool inFilter = inside(lens[2], s);
    float4 px = 0;
    if (inZoom || inInvert || inFilter) {
        float3 c = inZoom ? zoomColor(z, s) : load(s);
        if (inFilter) {
            if (sharpness > 0) c = sharpen(c, s);
            c = grade(c);
            if (extra.x > 0) c = outline(c, s);
        }
        if (inInvert) c = 1 - c;
        px = float4(c, 1);
    }
    // The marks lie over the other lenses, or over the live screen outside them; none while
    // most of the lens changed at once (the camera moves).
    if (tint.a > 0 && inside(lens[3], s) && changedShare.Load(int3(0, 0, 0)).r <= motion.y) px = over(px, tint * moved(s));
    if (inZoom && crossSize.x > 0) {
        float2 u = floor(z / factor + crossExt + 0.5 + NUDGE);
        if (all(u >= 0) && all(u < crossSize)) px = over(px, cross.Load(int3(u, 0)));
    }
    float scale = inZoom ? factor : 1;
    [unroll] for (int i = 0; i < 4; i++) {
        if (lens[i].x > 0.5 && lens[i].w > 0) {
            float e = outside(lens[i], (i == 0 || inZoom) ? z : d, i == 0 ? 1 : scale) + 0.5;
            float cov = saturate(e) - saturate(e - lens[i].w);
            px = over(px, border[i] * cov);
        }
    }
    return px * opacity;
}

// Auto levels: a LUMA_SIDE square grid of screen samples over the filter lens.
float4 luma_ps(float4 pos : SV_Position) : SV_Target {
    float2 t = (floor(pos.xy) + 0.5) / 64 * 2 - 1;
    float2 s = sign(t) * floor(abs(t * lens[2].yz) + 0.5);
    return dot(load(s), LUMA).xxxx;
}

// Motion lens: the share of a 16 x 16 grid over it that changed since the previous frame.
float4 share_ps(float4 pos : SV_Position) : SV_Target {
    float changed = 0, n = 0;
    [loop] for (int y = 0; y < 16; y++) {
        [loop] for (int x = 0; x < 16; x++) {
            float2 t = (float2(x, y) + 0.5) / 16 * 2 - 1;
            float2 s = sign(t) * floor(abs(t * lens[3].yz) + 0.5);
            if (outside(lens[3], s, 1) <= 0) {
                n += 1;
                if (moved(s) > 0) changed += 1;
            }
        }
    }
    return (changed / max(n, 1)).xxxx;
}
