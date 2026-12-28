// Casper: a soft body in space, lit from above on the left, with blue flames
// round it. Direct3D 11, ps_4_0 (feature level 10_0 and up). Entry point: ps.
// The vertex shader is that of `wave.hlsl`: one triangle that covers the view.
//
// Target: the swap chain's back buffer (B8G8R8A8_UNORM, premultiplied alpha).
// It is laid BEHIND what Direct2D painted there: INV_DEST_ALPHA / ONE.
//
// A cloth over a round head, and it lets a quarter of what is behind it through.
//
// Its own units: the head is round (0, -16.5), 21.5 wide each way, the hem is at
// about 31; x to its left hand as we see it from the front, y down, z to us.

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
    // A sleeve of the same cloth, wide where it leaves the body.
    float d = limb(p, float3(side * 14.5, -1.0, 2.0), at.xyz, 7.8, 3.9);
    // A mitten: the hand, and a thumb on the side of the head.
    float far = 2.5 + 0.45 * at.w;
    float lifts = 0.7 * (lifted.x + lifted.y + lifted.z + lifted.w) * (way.y < 0.0 ? 1.0 : -1.0);
    float3 tip = at.xyz + float3(way * (far + lifts), 1.2);
    d = melt(d, limb(p, at.xyz, tip, 4.2, 3.5), 2.5);
    float2 across = float2(way.y, -way.x) * (way.x * way.y < 0.0 ? 1.0 : -1.0);
    across *= across.x * side > 0.0 ? -1.0 : 1.0;
    float3 thumb = at.xyz + float3(across * 5.4 + way * 3.4, 1.0);
    return melt(d, limb(p, at.xyz, thumb, 2.4, 1.7), 1.5);
}

// The side of the cloth at p: under 0 inside. `hem`: where it ends there.
float cloth(float3 p, out float hem)
{
    float u = saturate((p.y + 16.5) / 48.0);
    float low = u * u;
    p.x -= Sway.x * low;
    float round = atan2(p.z, p.x);
    // Smooth over the head, then long folds that open to the hem.
    float slow = 0.35 * sin(T * 0.9);
    float folds = sin(7.0 * round + 0.6 + slow + 0.8 * u) + 0.42 * sin(12.0 * round - 1.1 - slow);
    float wide = 21.5 + 6.6 * low + 2.3 * low * smoothstep(0.12, 0.7, u) * folds;
    // On its axis every direction meets: no waves there.
    float waves = 1.5 * folds + 1.3 * sin(3.0 * round + 1.6 * T) + 0.8 * sin(5.0 * round - 1.2 * T);
    hem = 30.5 + Sway.y * 0.5 + waves * smoothstep(4.0, 20.0, length(p.xz));
    return length(p.xz * float2(1.0, 1.08)) - wide;
}

float body(float3 p)
{
    float hem;
    float side = cloth(p, hem);
    float d = p.y < -16.5 ? length((p - float3(0, -16.5, 0)) * float3(1.0, 1.0, 1.08)) - 21.5 : side;
    // It is hollow below.
    float hollow = max(side + 2.6, 15.0 - p.y);
    d = max(d, -hollow);
    // A round edge.
    float2 e = float2(d + 1.2, p.y - hem + 1.2);
    return min(max(e.x, e.y), 0.0) + length(max(e, 0.0)) - 1.2;
}

float flesh(float3 p)
{
    float d = body(p);
    // Far away the hands are not looked at.
    if (abs(p.x) > 6.0)
    {
        float h = p.x < 0.0 ? hand(p, -1.0, HandL, Point.xy, FingersL) : hand(p, 1.0, HandR, Point.zw, FingersR);
        d = melt(d, h, 6.5);
    }
    return d;
}

// Its outline alone, smooth: what the light round it keeps to.
float outline(float2 p)
{
    float u = saturate((p.y + 16.5) / 48.0);
    p.x -= Sway.x * u * u;
    float d = length(p - float2(0, clamp(p.y, -16.5, 6.0))) - 21.5 - 5.0 * u * u;
    d = melt(d, length(p - HandL.xy) - 6.0, 10.0);
    return melt(d, length(p - HandR.xy) - 6.0, 10.0);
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

// Its face on its skin at p. `soft`: a pixel. `inked`: how much of it is face.
float3 face(float3 skin, float3 p, float soft, out float inked)
{
    const float3 INK = float3(0.085, 0.070, 0.095);
    const float3 PINK = float3(1.0, 0.62, 0.76);
    float3 c = skin;
    inked = 0.0;
    float open = max(1.0 - Lids, 0.07);
    for (int n = 0; n < 2; n++)
    {
        float side = n * 2.0 - 1.0;
        float2 cheek = (p.xy - float2(side * 13.6, -12.0)) / float2(3.2, 2.2);
        float blush = (0.40 + 0.35 * Joy) * exp(-1.1 * dot(cheek, cheek));
        c = lerp(c, PINK, blush);
        inked = max(inked, 0.8 * blush);
        float2 at = float2(side * (8.4 - 1.4 * Squint), -20.0) + Look * float2(0.55, 0.50) * (1.0 - Squint);
        float2 q = p.xy - at;
        float in_it;
        if (Joy > 0.5)
        {
            // Shut with joy: an arch.
            float x = clamp(q.x, -4.4, 4.4) / 4.4;
            float2 on = float2(4.4 * x, 1.8 - 4.2 * (1.0 - x * x));
            float bent = length(float2(1.0, 8.4 * x / 4.4));
            float away = abs(q.x) > 4.4 ? length(q - on) : abs(q.y - on.y) / bent;
            in_it = cover(away - 1.25, soft);
            c = lerp(c, INK, in_it);
            inked = max(inked, in_it);
            continue;
        }
        // Two dark beads, a little tilted.
        q = turned(q, -0.09 * side);
        float2 r = float2(3.9, 5.9 * open);
        float eye = ellipse(q, r);
        c = lerp(c, float3(0.62, 0.66, 0.92), 0.30 * exp(-max(eye, 0.0) / 0.9));
        float2 k = q / r;
        // Light from below in its depth, and the sky on top of it.
        float deep = saturate(1.0 - length((k - float2(0.10, 0.62)) / float2(0.80, 0.55)));
        float3 water = lerp(INK, float3(0.30, 0.25, 0.33), smoothstep(0.0, 0.9, deep));
        water += float3(0.20, 0.26, 0.42) * smoothstep(0.70, 1.0, length(k)) * saturate(0.2 - k.y);
        float2 spot = (k - float2(-0.26, -0.46) - Look * 0.035) / float2(0.24, 0.18);
        water = lerp(water, 1.0, cover((length(spot) - 1.0) * 1.3, soft + 0.14) * step(0.35, open));
        spot = (k - float2(0.34, 0.40) - Look * 0.02) / float2(0.14, 0.10);
        water = lerp(water, 1.0, 0.45 * cover(length(spot) - 1.0, soft + 0.3) * step(0.35, open));
        in_it = cover(eye, soft);
        c = lerp(c, water, in_it);
        inked = max(inked, in_it);
    }
    float2 m = p.xy - float2(0.35 * Look.x, -10.6 + 0.25 * Look.y);
    float3 mouth = INK;
    float said = 0.0;
    if (Ask > 0.5)
    {
        said = cover(ellipse(m - float2(0, 0.8), float2(2.0, 2.6)), soft);
    }
    else if (Laugh > 0.15)
    {
        // Open: straight above and round below, with a tongue in it.
        float x = clamp(m.x / 4.2, -1.0, 1.0);
        float below = (1.6 + 5.0 * Laugh) * (1.0 - x * x);
        float inside = max(max(-m.y, (m.y - below) * 0.7), abs(m.x) - 4.3);
        said = cover(inside - 0.4, soft);
        float tongue = max(ellipse(m - float2(0, 4.6 * Laugh), float2(2.6, 2.0 * Laugh)), inside);
        mouth = lerp(INK, float3(0.98, 0.56, 0.68), cover(tongue, soft));
    }
    else
    {
        // At rest it has none; a real smile or a worry draws a small one.
        float x = clamp(m.x / 3.6, -1.0, 1.0);
        if (Tongue > 0.1)
        {
            float far = limb(float3(m, 0), float3(1.0, 1.2, 0), float3(1.3, 1.2 + 3.8 * Tongue, 0), 1.9, 2.0);
            float out_ = cover(far, soft);
            c = lerp(c, float3(0.98, 0.56, 0.68), out_);
            inked = max(inked, out_);
        }
        float bow = 3.2 * Smile * (1.0 - x * x) - 1.0 * Smile;
        float slope = length(float2(1.0, 6.4 * Smile * x / 3.6));
        float away = abs(m.x) > 3.6 ? length(float2(abs(m.x) - 3.6, m.y - bow)) : abs(m.y - bow) / slope;
        float shows = max(smoothstep(0.62, 0.85, Smile), smoothstep(0.05, -0.2, Smile));
        said = cover(away - 0.75, soft) * max(shows, smoothstep(0.1, 0.3, Tongue));
    }
    inked = max(inked, said);
    return lerp(c, mouth, said);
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
// `solid`: how little shows through it.
float3 lit(float3 p, float3 n, float3 out_of, float soft, out float solid)
{
    const float3 KEY = normalize(float3(-0.42, -0.70, 0.62));
    const float3 HALF_WAY = normalize(KEY + float3(0, 0, 1));
    const float3 LILAC = float3(0.62, 0.69, 1.0);
    // White cloth in soft light: its shadows are lilac and blue, never grey.
    float wrap = saturate(0.5 + 0.5 * dot(n, KEY));
    float3 c = lerp(LILAC, float3(0.89, 0.92, 1.0), smoothstep(0.20, 0.68, wrap));
    c = lerp(c, float3(1.0, 0.995, 1.0), smoothstep(0.62, 0.95, wrap));
    // Folds and arms keep light from each other.
    float open = saturate(0.30 + 0.70 * flesh(p + 3.5 * out_of) / 3.5);
    c = lerp(c * float3(0.66, 0.73, 0.97), c, open);
    float low = smoothstep(-8.0, 30.0, p.y);
    c = lerp(c, float3(0.60, 0.70, 1.0), 0.72 * low * (1.0 - 0.72 * wrap));
    // It mirrors a blue sky on the right, and a little warmth on the left.
    float away = 1.0 - saturate(n.z);
    float band = smoothstep(0.30, 0.62, n.x) * (1.0 - smoothstep(0.72, 0.98, n.x));
    c = lerp(c, float3(0.50, 0.87, 1.0), 0.62 * band * smoothstep(-14.0, 6.0, p.y));
    c = lerp(c, float3(0.58, 0.72, 1.0), 0.45 * smoothstep(0.55, 1.0, n.x));
    c = lerp(c, float3(1.0, 0.93, 0.93), 0.38 * smoothstep(0.45, 0.95, -n.x) * saturate(0.6 + 0.5 * n.y));
    c += 0.20 * pow(saturate(dot(n, HALF_WAY)), 46.0);
    // A thin bright line where it turns away.
    c = lerp(c, 1.0, 0.65 * smoothstep(0.66, 0.98, away) * saturate(0.8 - 0.5 * n.y));
    // Thin where it faces us, thicker where we look along it.
    solid = lerp(0.70, 0.90, smoothstep(0.25, 0.95, away));
    float hem;
    if (cloth(p, hem) < -1.5 && p.y > 15.0 && abs(p.x) < 27.0)
    {
        // The inside, seen under the hem.
        c = lerp(float3(0.55, 0.60, 0.88), float3(0.78, 0.80, 0.97), saturate((p.y - 18.0) / 14.0));
        return c;
    }
    if (p.z > 2.0)
    {
        float inked;
        c = face(c, p, soft, inked);
        solid = lerp(solid, 0.97, inked);
    }
    return saturate(c);
}

float4 flames(float2 p)
{
    // A wide, soft light that breathes and slowly rises, whichever way it lies.
    float2 q = (p - At) / Zoom;
    float slow = clouds(q * float2(0.022, 0.017) + float2(0.2 * sin(T * 0.4), T * 0.34));
    float fast = clouds(q * float2(0.045, 0.030) + float2(4.0, T * 0.62));
    float rises = saturate(0.5 - q.y / 90.0);
    float2 from = p + Zoom * float2(16.0 * (slow - 0.5), (20.0 * fast - 4.0) * rises);
    float d = max(outline(inwards(from)), 0.0);
    float tongues = smoothstep(0.18, 0.82, 0.6 * slow + 0.4 * fast);
    float far = exp(-d * d / 1900.0) * (0.62 + 0.38 * tongues);
    float near = exp(-d / 9.0);
    float a = 0.62 * far + 0.16 * near;
    float2 e = (p - Middle) / Reach;
    a *= 1.0 - smoothstep(0.25, 1.0, length(e));
    a = saturate(a * (0.45 + 0.65 * Shine)) * saturate(8.0 * Shine);
    float3 c = lerp(Tint, float3(0.62, 0.88, 1.0), 0.42 + 0.40 * far);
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
        [loop] for (int n = 0; n < 72; n++)
        {
            float d = scene(spun(float3(q, z)));
            if (d < best) { best = d; at = z; }
            if (d < 0.04 || z < -36.0) break;
            z -= max(d * 0.58, 0.05);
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
            float solid;
            float3 skin = lit(in_it, seen, out_of, 0.75 * soft, solid);
            if (board(in_it) < flesh(in_it))
            {
                skin = keys(in_it, seen, soft);
                solid = 0.96;
            }
            // Half of its own light is in it too: over something dark it glows
            // instead of going grey, and what is behind it still shows.
            c = lerp(light, float4(skin * solid, solid) + 0.55 * light * (1.0 - solid), covers);
        }
    }
    return c * side * There;
}
