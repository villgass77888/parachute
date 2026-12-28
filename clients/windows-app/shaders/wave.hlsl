// The wave: one pass from the old page to the new one.
// Direct3D 11, vs_4_0 / ps_4_0 (feature level 10_0 and up). Entry points: vs, ps.
// The same maths as the fragment shader in .scratch/design/wave/wave.html.
//
// Draw: three vertices, no vertex buffer, no input layout, triangle list.
// Target: the swap chain's back buffer (B8G8R8A8_UNORM, premultiplied alpha), no blending.
// Colours are used as stored (no sRGB views), as Direct2D paints them.
//
// Textures, all the size of the card in pixels, B8G8R8A8_UNORM, opaque
// (the card's ground painted as a full rectangle, corners too):
//   t0 Old0  the old page, sharp        t3 New0  the new page, sharp
//   t1 Old1  the old page, blur 3 units t4 New1  the new page, blur 3 units
//   t2 Old2  the old page, blur 12      t5 New2  the new page, blur 12
// Sampler s0: linear, clamp.
//
// Lengths are in units (pixels at 96 DPI); times in seconds.

cbuffer Wave : register(b0)   // 176 bytes; the Rust mirror is `#[repr(C)] struct Block` of 44 f32
{
    float2 Size;     //   0  the card
    float2 Src;      //   8  where the wave starts
    float  Radius;   //  16  of the card's corners
    float  Scale;    //  20  pixels in a unit (dpi / 96)
    float  T;        //  24  since the start
    float  End;      //  28  from here on the picture is New0 exactly
    float  TA;       //  32  the pull lasts this long
    float  TB;       //  36  the front crosses the card in this time
    float  TF;       //  40  the new page gets sharp in this time
    float  Span;     //  44  how far the front goes: farthest corner + 2 * Band
    float  Band;     //  48  width of the band
    float  Amp;      //  52  strength of light, 0..1
    float  Warp;     //  56  strength of moving, splitting and blur; 0: light only
    float  Pull;     //  60  strength of the pull, 0..1
    float  Sparks;   //  64  how many, 0..28
    float  Edge;     //  68  strength of the light on the edge
    float  Blobs;    //  72  1: drifting blobs, 0: an even rim
    float  Light;    //  76  0 dark look, 1 light look
    float4 Warm;     //  80  outer fringe (rgb; a unused)
    float4 Crest;    //  96
    float4 C1;       // 112  inward from the crest: mint,
    float4 C2;       // 128  emerald,
    float4 C3;       // 144  sky,
    float4 C4;       // 160  violet
};

Texture2D Old0 : register(t0);
Texture2D Old1 : register(t1);
Texture2D Old2 : register(t2);
Texture2D New0 : register(t3);
Texture2D New1 : register(t4);
Texture2D New2 : register(t5);
SamplerState Smooth : register(s0);

float4 vs(uint id : SV_VertexID) : SV_Position
{
    // One triangle that covers the target.
    return float4(float(id == 1) * 4.0 - 1.0, float(id == 2) * -4.0 + 1.0, 0.0, 1.0);
}

float sd_card(float2 p)
{
    float2 q = abs(p - Size * 0.5) - Size * 0.5 + Radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - Radius;
}

float3 level(Texture2D a, Texture2D b, Texture2D c, float2 p, float blur)
{
    float2 uv = clamp(p, 0.5, Size - 0.5) / Size;
    float3 s0 = a.SampleLevel(Smooth, uv, 0).rgb;
    float3 s1 = b.SampleLevel(Smooth, uv, 0).rgb;
    float3 s2 = c.SampleLevel(Smooth, uv, 0).rgb;
    return lerp(lerp(s0, s1, saturate(blur / 3.0)), s2, saturate((blur - 3.0) / 9.0));
}

// How much of the pages there is: glass lets what is behind it through.
float there(float2 p, float m)
{
    float2 uv = clamp(p, 0.5, Size - 0.5) / Size;
    return lerp(Old0.SampleLevel(Smooth, uv, 0).a, New0.SampleLevel(Smooth, uv, 0).a, m);
}

float3 old_page(float2 p, float2 split, float blur)
{
    return float3(level(Old0, Old1, Old2, p + split, blur).r,
                  level(Old0, Old1, Old2, p, blur).g,
                  level(Old0, Old1, Old2, p - split, blur).b);
}

float3 new_page(float2 p, float2 split, float blur)
{
    return float3(level(New0, New1, New2, p + split, blur).r,
                  level(New0, New1, New2, p, blur).g,
                  level(New0, New1, New2, p - split, blur).b);
}

float hash(float n) { return frac(sin(n * 12.9898) * 43758.5453); }

// Inward from the crest: mint, emerald, sky, violet.
float3 inner(float k)
{
    float3 c = lerp(C1.rgb, C2.rgb, saturate((k - 0.10) / 0.30));
    c = lerp(c, C3.rgb, saturate((k - 0.40) / 0.45));
    return lerp(c, C4.rgb, saturate((k - 0.85) / 0.60));
}

// Around the edge; k goes round once from 0 to 1.
float3 around(float k)
{
    float3 c = lerp(C2.rgb, C1.rgb, saturate(k / 0.20));
    c = lerp(c, Crest.rgb, saturate((k - 0.20) / 0.14));
    c = lerp(c, C3.rgb, saturate((k - 0.34) / 0.16));
    c = lerp(c, C4.rgb, saturate((k - 0.52) / 0.14));
    c = lerp(c, Warm.rgb, saturate((k - 0.68) / 0.10));
    return lerp(c, C2.rgb, saturate((k - 0.82) / 0.18));
}

float4 ps(float4 at : SV_Position) : SV_Target
{
    float2 p = at.xy / Scale;
    float sd = sd_card(p);
    float mask = saturate(0.5 - sd * Scale);
    float t = T;
    float2 uv0 = at.xy / (Size * Scale);
    if (t < 0.0)  return Old0.SampleLevel(Smooth, uv0, 0) * mask;
    if (t >= End) return New0.SampleLevel(Smooth, uv0, 0) * mask;

    float2 v = p - Src;
    float d = length(v);
    float2 dir = v / max(d, 0.001);
    float ang = atan2(v.y, v.x);

    // A. The pull.
    float pull = smoothstep(0.0, 1.0, saturate(t / TA)) * Pull * Warp;
    float near = exp(-d / 280.0);

    // B. The front: a ring around the source, a little uneven, easing out.
    float wob = (9.0 * sin(ang * 3.0 + t * 2.2) + 5.0 * sin(ang * 7.0 - t * 3.1)) * saturate(d / 220.0);
    float dd = d + wob;
    float u = saturate((t - TA) / TB);
    float R = Span * (1.0 - pow(1.0 - u, 3.0));
    float x = (dd - R) / Band;                       // > 0 ahead of the crest, < 0 behind it
    float passed = TA + TB * (1.0 - pow(saturate(1.0 - dd / Span), 1.0 / 3.0));
    float tau = t - passed;                          // seconds since the crest was here
    float grow = smoothstep(0.0, 0.10, u);           // the band comes out of the source
    float crest = exp(-(x * x) / (0.15 * 0.15));
    float warm = x > 0.0 ? pow(max(1.0 - x / 1.4, 0.0), 2.0) : 0.0;
    float cool = x < 0.0 ? exp(x / 1.1) : 0.0;
    float lens = exp(-pow((x - 0.35) / 0.6, 2.0)) * grow * Warp;

    // The old page, ahead of the front: pulled to the source, leaning, rippling, pushed by the front.
    float2 o_old = dir * (5.0 * pull * near + 1.4 * pull * sin(d / 13.0 - t * 16.0) * exp(-d / 200.0))
                 + float2(-v.y * 0.018 * pull * near, 0.0)
                 - dir * 16.0 * lens;
    float2 s_old = dir * (2.2 * pull * near + 7.0 * lens);
    float b_old = 1.6 * pull * near + 11.0 * exp(-pow(max(x, 0.0) / 0.8, 2.0)) * grow * Warp;

    // The new page, behind it: blurred, dim, a little nearer the source; then it settles.
    float f = (1.0 - smoothstep(0.08, 0.08 + TF, tau)) * Warp;
    float2 o_new = -dir * 10.0 * f * f;
    float2 s_new = dir * 5.0 * f;
    float b_new = 14.0 * f;

    float m = (1.0 - smoothstep(-0.45, 0.15, x)) * step(TA, t);
    float3 c_old = old_page(p + o_old, s_old, b_old);
    float3 c_new = new_page(p + o_new, s_new, b_new);
    c_new = lerp(c_new * (1.0 - 0.5 * f), lerp(c_new, 1.0, 0.35 * f), Light);
    float3 col = lerp(c_old, c_new, m);

    // Light.
    float hue = 0.22 * sin(ang * 2.0 + t * 1.3);
    float3 L = 0.0;
    float fade = 1.0 - smoothstep(TA + TB, TA + TB + 0.25, t);
    float3 c_warm = lerp(lerp(Crest.rgb, Warm.rgb, saturate(x * 2.5)), C4.rgb, saturate((x - 0.7) / 0.7) * 0.6);
    L += (Crest.rgb * crest * 0.60
        + c_warm * warm * 0.60 * smoothstep(0.0, 0.25, x)
        + inner(-x * 1.15 + hue) * cool * 0.85 * (1.0 - smoothstep(-0.2, 0.0, x))) * grow * fade * Amp;
    L += inner(0.9 + hue) * 0.14 * f * m * Amp;                                   // a wash behind the front
    L += lerp(C1.rgb, Crest.rgb, 0.5) * 0.45 * pull * exp(-d * d / 4900.0) * (1.0 - smoothstep(0.0, 0.35, u)); // glow at the source

    // D. Light that clings to the edge, as blobs that drift, shrink and fade.
    float inside = max(-sd, 0.0);
    float k = smoothstep(TA + TB, End, t);
    float g_env = smoothstep(-0.02, 0.15, tau) * (1.0 - smoothstep(TA + TB + 0.30, End, t));
    float fall = 0.95 * exp(-inside / lerp(9.0, 5.0, k)) + 0.32 * exp(-inside / lerp(30.0, 14.0, k));
    float2 c = (p - Size * 0.5) / Size;
    float th = atan2(c.y, c.x);
    float blob = (0.5 + 0.5 * sin(th * 2.0 + 1.3 + t * 0.9)) * (0.5 + 0.5 * sin(th * 3.0 - t * 1.4 + 2.0));
    blob = 0.25 + 0.75 * blob;
    blob = saturate((blob - 0.55 * k) / (1.0 - 0.55 * k));
    blob = lerp(1.0 - 0.5 * k, blob, Blobs);
    float3 e_col = lerp(Crest.rgb, around(frac(th / 6.2832 + 0.5 + 0.10 * t + 0.08 * sin(th * 3.0 + t))), lerp(0.5, 1.0, Blobs));
    L += e_col * fall * blob * g_env * Edge * Amp;

    // Sparks: small points that leave the source, drift and twinkle.
    float sp = 0.0;
    for (int i = 0; i < 28; i++)
    {
        float fi = float(i);
        float born = hash(fi + 1.0) * (TA + TB + 0.4);
        float life = 0.5 + 0.4 * hash(fi + 31.0);
        float age = (t - born) / life;
        float on = step(fi + 0.5, Sparks) * step(0.0, age) * step(age, 1.0);
        float a = 6.2832 * hash(fi + 57.0);
        float far = 16.0 + (50.0 + 190.0 * hash(fi + 83.0)) * pow(saturate(age), 0.6);
        float2 spot = Src + float2(cos(a), sin(a)) * far + float2(0.0, -14.0 * age);
        float r = 0.7 + 0.8 * hash(fi + 101.0);
        float2 e = p - spot;
        sp += on * exp(-dot(e, e) / (r * r)) * sin(3.1416 * saturate(age)) * (0.6 + 0.4 * sin(t * 30.0 + fi * 2.4));
    }
    L += lerp(Crest.rgb, C1.rgb, 0.3) * sp * Amp;

    // Dark look: light is added the way a screen adds it. Light look: light tints, the crest whitens.
    L = saturate(L);
    float3 dark = 1.0 - (1.0 - col) * (1.0 - L);
    float la = max(L.r, max(L.g, L.b));
    float3 lite = lerp(col, L / max(la, 0.001) * 0.92, la * 0.55);
    lite = lerp(lite, 1.0, saturate(crest * grow * fade * Amp * 0.8 + sp));
    col = lerp(dark, lite, Light);
    float solid = there(p, m);
    solid = saturate(solid + (1.0 - solid) * la);
    return float4(min(col, solid) * mask, solid * mask);
}
