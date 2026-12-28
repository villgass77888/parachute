// Casper: a soft body in space, lit from above on the left, with blue flames
// round it. Direct3D 11, ps_4_0 (feature level 10_0 and up). Entry point: ps.
// The vertex shader is that of `wave.hlsl`: one triangle that covers the view.
//
// Target: the swap chain's back buffer (B8G8R8A8_UNORM, premultiplied alpha).
// It is laid BEHIND what Direct2D painted there: INV_DEST_ALPHA / ONE.
//
// Its own units: the head is round (0, -12), 25 wide each way, the hem is at
// 30; x to its left hand as we see it from the front, y down, z to us.

cbuffer Ghost : register(b0)    // 224 bytes; the Rust mirror is `ghost::Block` of 56 f32
{
    float2 At;       //   0  where its (0, 0) is, in units of the picture
    float  Zoom;     //   8  units of the picture in one of its own
    float  Scale;    //  12  pixels in a unit of the picture (dpi / 96)
    float  T;        //  16  seconds
    float  Roll;     //  20  it is turned so far as the clock goes, in radians
    float  Clip;     //  24  nothing is painted beyond this x,
    float  Way;      //  28  which is 1: to the right of it, -1: to the left, 0: no such place
    float  Yaw;      //  32  it looks so far to the right, in radians
    float  Pitch;    //  36  and so far down
    float  Lean;     //  40  over its foot
    float  Hit;      //  44  the key that is down; under 0: none
    float  Wide;     //  48
    float  High;     //  52
    float  Desk;     //  56  the keyboard is there, 0..1
    float  Ask;      //  60  its mouth is round, 0..1
    float2 Look;     //  64
    float  Lids;     //  72  so far its eyes are closed
    float  Smile;    //  76
    float  Joy;      //  80
    float  Laugh;    //  84
    float  Tongue;   //  88
    float  Squint;   //  92
    float  Shine;    //  96  the light round it, 0..1
    float2 Sway;     // 100  its skirt trails so far behind
    float  There;    // 108  of 1
    float3 Tint;     // 112  the light round it
    float  Reach;    // 124  the light is gone so far from `Middle`
    float4 HandL;    // 128  where the hand is, and how long its fingers are
    float4 HandR;    // 144
    float4 Point;    // 160  where the fingers of the left and the right hand point
    float4 FingersL; // 176  how far each is lifted
    float4 FingersR; // 192
    float2 Middle;   // 208  of the picture
    float2 Unused;   // 216
};

float2 turned(float2 p, float a)
{
    float s = sin(a), c = cos(a);
    return float2(c * p.x - s * p.y, s * p.x + c * p.y);
}

float hash(float2 p)
{
    p = frac(p * float2(0.1031, 0.1030) + 0.37);
    p += dot(p, p.yx + 33.33);
    return frac((p.x + p.y) * p.x * 57.31);
}

float noise(float2 p)
{
    float2 i = floor(p), f = frac(p);
    f = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x),
                lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), f.x), f.y);
}

float clouds(float2 p)
{
    return 0.55 * noise(p) + 0.29 * noise(p * 2.03 + 7.1) + 0.16 * noise(p * 4.1 + 3.7);
}

float melt(float a, float b, float k)
{
    float h = saturate(0.5 + 0.5 * (b - a) / k);
    return lerp(b, a, h) - k * h * (1.0 - h);
}

// A limb from a to b that gets thinner.
float limb(float3 p, float3 a, float3 b, float ra, float rb)
{
    float3 v = p - a, w = b - a;
    float h = saturate(dot(v, w) / max(dot(w, w), 1e-4));
    return length(v - w * h) - lerp(ra, rb, h);
}

float hand(float3 p, float side, float4 at, float2 way, float4 lifted)
{
    float d = limb(p, float3(side * 21.0, 3.0, 5.0), at.xyz, 6.4, 4.5);
    d = melt(d, length((p - at.xyz) * float3(0.86, 1.0, 1.0)) - 5.0, 3.0);
    if (at.w > 0.05 && length(p - at.xyz) < 26.0)
    {
        float2 across = float2(-way.y, way.x) * (way.y < 0.0 ? 1.0 : -1.0);
        float all = 1e3;
        for (int n = 0; n < 4; n++)
        {
            float k = n - 1.5;
            float3 a = at.xyz + float3(across * k * 4.5, 1.5);
            float far = at.w * (1.0 - 0.055 * k * k) + 3.0 * lifted[n] * (way.y < 0.0 ? 1.0 : -1.0);
            float3 b = a + float3(way * far, 1.6);
            all = min(all, limb(p, a, b, 2.5, 2.35));
        }
        d = melt(d, all, 1.7);
    }
    return d;
}

float body(float3 p)
{
    float u = saturate((p.y + 12.0) / 42.0);
    float low = u * u;
    p.xz -= float2(Sway.x, 0.0) * low;
    float round = atan2(p.z, p.x);
    // The cloth: smooth over the head, in folds to the hem.
    float folds = sin(6.0 * round + 1.3 * sin(T * 1.1) + 2.0 * u) + 0.45 * sin(11.0 * round - T * 1.4);
    float wide = 25.0 - 1.7 * sin(3.14159 * saturate(u * 1.35)) + 6.4 * low * u + 1.55 * low * folds;
    // On its axis every direction meets: no waves there.
    float waves = 2.7 * sin(5.0 * round + 2.2 * T) + 1.1 * sin(9.0 * round - 1.5 * T);
    float hem = 30.5 + Sway.y * 0.5 + waves * smoothstep(4.0, 20.0, length(p.xz));
    float3 q = p - float3(0, -12, 0);
    float over = length(q * float3(1.0, 1.02, 1.05)) - 25.0;
    float side = length(p.xz * float2(1.0, 1.05)) - wide;
    float d = p.y < -12.0 ? over : side;
    // A round edge below.
    float2 e = float2(d + 3.0, p.y - hem + 3.0);
    d = min(max(e.x, e.y), 0.0) + length(max(e, 0.0)) - 3.0;
    // A wisp on its head.
    float bend = 2.6 * sin(T * 1.7) - 0.45 * Sway.x;
    float3 a = float3(0.5, -34.0, 0), b = float3(3.0 + 0.5 * bend, -41.0, 0), c = float3(7.5 + bend, -44.5, 0);
    float wisp = melt(limb(p, a, b, 5.0, 2.5), limb(p, b, c, 2.5, 0.7), 1.5);
    return melt(d, wisp, 5.0);
}

float flesh(float3 p)
{
    float d = body(p);
    // Far away the hands are not looked at.
    if (abs(p.x) > 6.0)
    {
        float h = p.x < 0.0 ? hand(p, -1.0, HandL, Point.xy, FingersL) : hand(p, 1.0, HandR, Point.zw, FingersR);
        d = melt(d, h, 3.4);
    }
    return d;
}

// Its outline alone, smooth: what the light round it keeps to.
float outline(float2 p)
{
    float u = saturate((p.y + 12.0) / 42.0);
    p.x -= Sway.x * u * u;
    float d = length(p - float2(0, clamp(p.y, -12.0, 3.0))) - 25.0 - 2.0 * u * u;
    d = melt(d, length(p - HandL.xy) - 7.0, 9.0);
    d = melt(d, length(p - HandR.xy) - 7.0, 9.0);
    return melt(d, length(p - float2(4, -40)) - 3.0, 8.0);
}

// The keyboard in front of it, tilted to us.
float3 on_board(float3 p)
{
    p -= float3(0.0, 37.0 + 12.0 * (1.0 - Desk), 24.0);
    p.yz = turned(p.yz, 0.95);
    return p;
}

float board(float3 p)
{
    if (Desk < 0.02) return 1e3;
    float3 q = abs(on_board(p)) - float3(29.0 * Desk, 1.2, 11.5 * Desk);
    return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - 1.4;
}

float scene(float3 p)
{
    return min(flesh(p), board(p));
}

// From the picture to the ghost, still seen from the front.
float2 inwards(float2 p)
{
    p = turned((p - At) / Zoom, -Roll);
    p.y -= 34.0;
    p = turned(p, -Lean);
    p /= float2(Wide, High);
    p.y += 34.0;
    return p;
}

float3 spun(float3 p)
{
    p.y += 4.0;
    p.yz = turned(p.yz, -Pitch);
    p.y -= 4.0;
    p.xz = turned(p.xz, Yaw);
    return p;
}

float ellipse(float2 p, float2 r)
{
    float k = length(p / r);
    return k * (k - 1.0) / max(length(p / (r * r)), 1e-3);
}

float cover(float d, float soft)
{
    return 1.0 - smoothstep(-soft, soft, d);
}

// Its face on its skin at p. `soft`: a pixel.
float3 face(float3 skin, float3 p, float soft)
{
    const float3 INK = float3(0.030, 0.050, 0.170);
    float3 c = skin;
    float open = max(1.0 - Lids, 0.07);
    for (int n = 0; n < 2; n++)
    {
        float side = n * 2.0 - 1.0;
        float2 cheek = (p.xy - float2(side * 16.5, 0.0)) / float2(5.6, 3.6);
        c = lerp(c, float3(0.45, 0.68, 1.0), (0.42 + 0.35 * Joy) * exp(-1.6 * dot(cheek, cheek)));
        float2 at = float2(side * (9.3 - 1.8 * Squint), -11.0) + Look * float2(0.55, 0.50) * (1.0 - Squint);
        float2 q = p.xy - at;
        if (Joy > 0.5)
        {
            // Shut with joy: an arch.
            float x = clamp(q.x, -5.6, 5.6) / 5.6;
            float2 on = float2(5.6 * x, 1.8 - 5.0 * (1.0 - x * x));
            float bent = length(float2(1.0, 10.0 * x / 5.6));
            float away = abs(q.x) > 5.6 ? length(q - on) : abs(q.y - on.y) / bent;
            c = lerp(c, INK, cover(away - 1.35, soft));
            continue;
        }
        float2 r = float2(6.0, 8.5 * open);
        float eye = ellipse(q, r);
        // A soft hollow round it.
        c = lerp(c, float3(0.42, 0.62, 1.0), 0.38 * exp(-max(eye, 0.0) / 1.5));
        // Dark water, with blue light in its depth.
        float2 k = q / r;
        float deep = saturate(1.0 - length((k - float2(0.06, 0.52) - Look * 0.03) / float2(0.86, 0.60)));
        float3 water = lerp(INK, float3(0.05, 0.27, 0.98), smoothstep(0.0, 0.75, deep));
        water = lerp(water, float3(0.40, 0.80, 1.0), smoothstep(0.50, 1.0, deep) * 0.85);
        water += float3(0.10, 0.25, 0.60) * smoothstep(0.72, 1.0, length(k)) * saturate(0.3 - k.y);
        float2 spot = (k - float2(-0.30, -0.42) - Look * 0.035) / float2(0.34, 0.27);
        water = lerp(water, 1.0, cover((length(spot) - 1.0) * 2.0, soft + 0.10) * step(0.35, open));
        spot = (k - float2(0.36, 0.34) - Look * 0.02) / float2(0.15, 0.12);
        water = lerp(water, 1.0, 0.85 * cover(length(spot) - 1.0, soft + 0.2) * step(0.35, open));
        c = lerp(c, water, cover(eye, soft));
    }
    float2 m = p.xy - float2(0.35 * Look.x, 0.6 + 0.25 * Look.y);
    if (Ask > 0.5)
    {
        return lerp(c, INK, cover(ellipse(m - float2(0, 1.0), float2(2.6, 3.2)), soft));
    }
    float x = clamp(m.x / 5.0, -1.0, 1.0);
    if (Laugh > 0.15)
    {
        // Open: straight above and round below, with a tongue in it.
        float below = (2.0 + 6.2 * Laugh) * (1.0 - x * x);
        float in_it = max(max(-m.y, (m.y - below) * 0.7), abs(m.x) - 5.2);
        c = lerp(c, INK, cover(in_it - 0.4, soft));
        float tongue = max(ellipse(m - float2(0, 5.6 * Laugh), float2(3.2, 2.5 * Laugh)), in_it);
        return lerp(c, float3(0.96, 0.52, 0.66), cover(tongue, soft));
    }
    if (Tongue > 0.1)
    {
        float far = limb(float3(m, 0), float3(1.4, 1.6, 0), float3(1.7, 1.6 + 4.6 * Tongue, 0), 2.4, 2.5);
        c = lerp(c, float3(0.96, 0.52, 0.66), cover(far, soft));
    }
    float bow = 4.0 * Smile * (1.0 - x * x) - 1.2 * Smile;
    float slope = length(float2(1.0, 8.0 * Smile * x / 5.0));
    float line_at = abs(m.x) > 5.0 ? length(float2(abs(m.x) - 5.0, m.y - bow)) : abs(m.y - bow) / slope;
    return lerp(c, INK, cover(line_at - 0.95, soft));
}

float3 keys(float3 p, float3 n, float soft)
{
    float3 q = on_board(p);
    float3 c = float3(0.055, 0.085, 0.21) + 0.10 * saturate(-n.y);
    if (q.y < -0.6)
    {
        float2 cell = float2((q.x / Desk + 28.0) / 7.0, (q.z / Desk + 10.5) / 7.0);
        float2 id = floor(cell);
        if (id.x >= 0.0 && id.x < 8.0 && id.y >= 0.0 && id.y < 3.0)
        {
            float2 e = abs(frac(cell) - 0.5) - 0.30;
            float key = cover((length(max(e, 0.0)) - 0.12) * 7.0, soft);
            float number = id.y * 8.0 + id.x;
            float down = Hit < 0.0 ? 0.0 : step(abs(number - fmod(Hit, 24.0)), 0.5)
                                         + step(abs(number - fmod(Hit + 5.0, 24.0)), 0.5);
            c = lerp(c, lerp(float3(0.24, 0.44, 0.92), float3(0.86, 0.96, 1.0), saturate(down)), key);
        }
    }
    return c + float3(0.2, 0.45, 1.0) * pow(1.0 - saturate(n.z), 3.0);
}

// At p in the ghost: `n` as seen on the screen, `out_of` as it is in the ghost.
float3 lit(float3 p, float3 n, float3 out_of, float soft)
{
    const float3 KEY = normalize(float3(-0.50, -0.72, 0.62));
    const float3 HALF_WAY = normalize(KEY + float3(0, 0, 1));
    // In front of a wall of light, on blue ground.
    float wrap = saturate(0.5 + 0.5 * dot(n, KEY));
    float3 c = lerp(float3(0.36, 0.58, 1.0), float3(0.78, 0.88, 1.0), smoothstep(0.10, 0.55, wrap));
    c = lerp(c, float3(1.0, 1.0, 1.0), smoothstep(0.45, 0.86, wrap));
    // It is white all through: light comes out of it where it faces us.
    c = lerp(c, 1.0, 0.16 * smoothstep(0.45, 1.0, n.z));
    // Folds and arms keep light from each other.
    float open = saturate(0.35 + 0.65 * flesh(p + 3.0 * out_of) / 3.0);
    c = lerp(c * float3(0.62, 0.78, 1.0), c, open);
    // The hem is thin: blue light goes through it.
    float low = smoothstep(4.0, 32.0, p.y);
    c = lerp(c, float3(0.40, 0.66, 1.0), 0.50 * low * (1.0 - 0.6 * wrap));
    if (p.z > 2.0) c = face(c, p, soft);
    // What it mirrors: blue from below and from the sides, a window above.
    float away = 1.0 - saturate(n.z);
    float edge = away * away;
    c = lerp(c, float3(0.24, 0.52, 1.0), 0.62 * edge * saturate(0.55 + 0.75 * n.y + 0.25 * n.x));
    float3 r = float3(2.0 * n.z * n.xy, 2.0 * n.z * n.z - 1.0);
    float band = smoothstep(0.30, 0.50, r.y) * (1.0 - smoothstep(0.62, 0.92, r.y)) * smoothstep(-0.95, 0.2, r.x);
    c += float3(0.10, 0.26, 0.55) * band * 0.40;
    float gloss = pow(saturate(dot(n, HALF_WAY)), 70.0);
    c += 0.55 * gloss;
    // A thin bright line where it turns away.
    c = lerp(c, float3(0.90, 0.97, 1.0), 0.75 * smoothstep(0.62, 0.98, away) * saturate(0.75 - 0.5 * n.y));
    return saturate(c);
}

float4 flames(float2 p)
{
    // They rise, whichever way it lies.
    float2 q = (p - At) / Zoom;
    float slow = clouds(q * float2(0.030, 0.022) + float2(0.2 * sin(T * 0.4), T * 0.50));
    float fast = clouds(q * float2(0.062, 0.040) + float2(4.0, T * 0.95));
    float rises = saturate(0.5 - q.y / 90.0);
    float2 from = p + Zoom * float2(20.0 * (slow - 0.5) + 9.0 * (fast - 0.5), (26.0 * fast - 6.0) * rises);
    float d = max(outline(inwards(from)), 0.0);
    float close = max(outline(inwards(p)), 0.0);
    float tongues = smoothstep(0.22, 0.78, 0.55 * slow + 0.45 * fast);
    float far = exp(-d / 21.0) * (0.42 + 0.80 * tongues);
    float near = exp(-close / 6.5);
    float a = 0.70 * far + 0.42 * near;
    float2 e = (p - Middle) / Reach;
    a *= 1.0 - smoothstep(0.45, 1.0, length(e));
    a = saturate(a * (0.45 + 0.65 * Shine)) * saturate(8.0 * Shine);
    float3 c = lerp(float3(0.07, 0.25, 0.98), Tint, saturate(1.25 * far));
    c = lerp(c, float3(0.80, 0.92, 1.0), 0.75 * near * near);
    return float4(c * a, a);
}

float4 ps(float4 pixel : SV_Position) : SV_Target
{
    float2 p = pixel.xy / Scale;
    float side = Way == 0.0 ? 1.0 : saturate((Clip - p.x) * Way * Scale + 0.5);
    if (side <= 0.0 || There <= 0.0 || length(p - Middle) >= Reach) return 0.0;
    float4 light = flames(p);
    float2 q = inwards(p);
    float soft = 1.0 / (Scale * Zoom);
    float4 c = light;
    if (abs(q.x) < 48.0 && q.y > -56.0 && q.y < 58.0)
    {
        float z = 48.0, best = 1e3, at = z;
        [loop] for (int n = 0; n < 56; n++)
        {
            float d = scene(spun(float3(q, z)));
            if (d < best) { best = d; at = z; }
            if (d < 0.04 || z < -36.0) break;
            z -= max(d * 0.72, 0.05);
        }
        float covers = saturate(1.0 - (best - 0.04) / soft);
        if (covers > 0.0)
        {
            float3 v = float3(q, at);
            float2 h = float2(0.35, -0.35);
            float3 n = h.xyy * scene(spun(v + h.xyy)) + h.yyx * scene(spun(v + h.yyx))
                     + h.yxy * scene(spun(v + h.yxy)) + h.xxx * scene(spun(v + h.xxx));
            n = normalize(n);
            float3 in_it = spun(v);
            float3 out_of = spun(v + n) - in_it;
            // Lit from above on the screen, whichever way it lies.
            float3 seen = float3(turned(n.xy, Roll + Lean), n.z);
            float3 skin = lit(in_it, seen, out_of, 0.75 * soft);
            if (board(in_it) < flesh(in_it)) skin = keys(in_it, seen, soft);
            c = float4(skin * covers + light.rgb * (1.0 - covers), covers + light.a * (1.0 - covers));
        }
    }
    return c * side * There;
}
