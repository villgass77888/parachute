// The aurora: colour that flows round the edge of a card, laid over a finished frame.
// Direct3D 11, ps_4_0 (feature level 10_0 and up). Entry point: ps. The vertex
// shader is that of `wave.hlsl`: one triangle that covers the target.
//
// Target: the swap chain's back buffer (B8G8R8A8_UNORM, premultiplied alpha).
// Blending: colour DEST_ALPHA / INV_SRC_ALPHA, alpha ZERO / ONE, so that nothing
// is painted where the card is not, and the card stays as solid as it is.
// Colours are used as stored (no sRGB views), as Direct2D paints them.
//
// Lengths are in units (pixels at 96 DPI); times in seconds.

cbuffer Aurora : register(b0)   // 144 bytes; the Rust mirror is `aurora::Block` of 36 f32
{
    float2 Size;     //   0  the card
    float  Radius;   //   8  of the card's corners
    float  Scale;    //  12  pixels in a unit (dpi / 96)
    float  Turn;     //  16  how far it has gone round, 0..1
    float  T;        //  20  since it began
    float  Strength; //  24  at the edge, 0..1
    float  Cap;      //  28  the most there may be where words are
    float  Green;    //  32  how far every colour is on its way to emerald, 0..1
    float3 Unused;   //  36
    float4 C0;       //  48  once round: emerald (rgb; a unused),
    float4 C1;       //  64  blue,
    float4 C2;       //  80  violet,
    float4 C3;       //  96  magenta,
    float4 C4;       // 112  gold, and back
    float4 Crest;    // 128
};

float sd_card(float2 p)
{
    float2 q = abs(p - Size * 0.5) - Size * 0.5 + Radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - Radius;
}

// How far round the border the place nearest to p is, by length, 0..1. It begins
// at the left end of the top and goes as the clock goes.
float along(float2 p)
{
    const float QUARTER = 1.5707963;
    float2 c = p - Size * 0.5;
    float2 h = Size * 0.5 - Radius;
    float2 d = c - clamp(c, -h, h);
    float2 n = clamp(c, -h, h);
    float2 e = abs(c) - Size * 0.5;
    float wide = 2.0 * h.x, high = 2.0 * h.y, arc = QUARTER * Radius;
    float whole = 2.0 * (wide + high) + 4.0 * arc;
    float s;
    if (all(d != 0.0))
    {
        // In a corner: which one, and how far round it.
        float2 a = abs(d);
        if (d.x > 0.0 && d.y < 0.0)      s = wide + Radius * atan2(a.x, a.y);
        else if (d.x > 0.0)              s = wide + arc + high + Radius * atan2(a.y, a.x);
        else if (d.y > 0.0)              s = 2.0 * wide + 2.0 * arc + high + Radius * atan2(a.x, a.y);
        else                             s = 2.0 * wide + 3.0 * arc + 2.0 * high + Radius * atan2(a.y, a.x);
    }
    else if (e.y >= e.x)
    {
        s = c.y < 0.0 ? n.x + h.x : wide + 2.0 * arc + high + h.x - n.x;
    }
    else
    {
        s = c.x > 0.0 ? wide + arc + n.y + h.y : 2.0 * wide + 3.0 * arc + high + h.y - n.y;
    }
    return s / whole;
}

float3 lap(float k)
{
    float3 c = lerp(C0.rgb, C1.rgb, saturate(k / 0.14));
    c = lerp(c, C2.rgb, saturate((k - 0.14) / 0.28));
    c = lerp(c, C3.rgb, saturate((k - 0.42) / 0.26));
    c = lerp(c, C4.rgb, saturate((k - 0.68) / 0.20));
    return lerp(c, C0.rgb, saturate((k - 0.88) / 0.12));
}

float4 ps(float4 at : SV_Position) : SV_Target
{
    const float TURN = 6.2831853;
    float2 p = at.xy / Scale;
    float d = max(-sd_card(p), 0.0);
    if (d > 28.0) return 0.0;
    float s = along(p);
    float3 c = lap(frac(s - Turn + 0.08 * sin(TURN * 3.0 * s + T) + 1.0));
    c = lerp(c, C0.rgb, Green);
    c = lerp(c, Crest.rgb, 0.5 * (1.0 - smoothstep(0.5, 1.5, d)));
    float cloud = 0.50 + 0.50 * (0.5 + 0.5 * sin(TURN * 2.0 * s + 1.3 + 0.9 * T))
                              * (0.5 + 0.5 * sin(TURN * 3.0 * s + 2.0 - 1.4 * T));
    float falls = 0.95 * exp(-d / 6.0) + 0.30 * exp(-d / 22.0);
    float ceiling = Cap * exp(max(12.0 - d, 0.0) / 4.0);
    float a = min(min(Strength * cloud * falls, ceiling), 1.0) * (1.0 - smoothstep(20.0, 28.0, d));
    return float4(c * a, a);
}
