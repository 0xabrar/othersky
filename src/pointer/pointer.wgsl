// The arrow as a distance, so its outline is even and its edge is crisp at every size.
// It points up here, with its middle at the origin, in points. The ink ends ROUND past TIP, which
// is what `motion::TIP` says.
const TIP = vec2<f32>(0.0, -11.0);
const WING = vec2<f32>(9.0, 7.0);
const NOTCH = vec2<f32>(0.0, 2.2);
const ROUND = 3.0;
const EDGE = 2.4;

fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b-a;
    return length(p-a-ab*clamp(dot(p-a,ab)/dot(ab,ab),0.0,1.0));
}
fn side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return (b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
}

fn arrow(at: vec2<f32>, shape: vec2<f32>) -> f32 {
    // Only the corners move closer. The roundness stays, so a narrow arrow is still chubby.
    let scale = ((WING+ROUND)*shape-ROUND)/WING;
    let tip = vec2<f32>(0.0,(TIP.y-ROUND)*shape.y+ROUND);
    let wing = WING*scale;
    let notch = NOTCH*shape;
    // Both halves are the same. Rounding the fold makes the notch soft.
    let p = vec2<f32>(abs(at.x),at.y);
    let back = vec2<f32>(sqrt(at.x*at.x+6.0),at.y);
    let d = min(segment(p,tip,wing),segment(back,wing,notch));
    let inside = side(p,tip,wing)>0.0 && side(back,wing,notch)>0.0;
    return select(d,-d,inside)-ROUND;
}

fn over(top: vec4<f32>, below: vec4<f32>) -> vec4<f32> {
    return top+below*(1.0-top.a);
}

@fragment
fn fs_main(input: RuneShaderIn) -> @location(0) vec4<f32> {
    let place = u_rune.params[0];
    let look = u_rune.params[1];
    let ink = u_rune.params[2];
    let edge = u_rune.params[3];
    let zoom = place.w;
    let tip = place.xy;
    let shape = look.xy;
    let glow = look.z;
    let soft = look.w;

    let c = cos(place.z);
    let s = sin(place.z);
    let middle = tip+vec2<f32>(-s,c)*(ROUND-TIP.y)*shape.y*zoom;
    let from = (input.uv*u_rune.size-middle)/zoom;
    let p = vec2<f32>(c*from.x+s*from.y,c*from.y-s*from.x);
    let d = arrow(p,shape);
    let blur = 0.5/(u_rune.scale*zoom)+soft;
    let body = 1.0-smoothstep(-blur,blur,d);
    let rim = 1.0-smoothstep(-blur,blur,d-EDGE);

    // The light falls from above whichever way the arrow points.
    let q = vec2<f32>(p.x-s*1.6,p.y-c*1.6);
    let dark = 0.34*(1.0-smoothstep(-2.0,5.5+soft,arrow(q,shape)-EDGE));
    let r = length(from);
    let halo = glow*max(0.0,0.42*exp(-r*r/576.0)-0.011);

    var out = vec4<f32>(vec3<f32>(0.2,0.612,1.0)*halo,halo);
    out = over(vec4<f32>(0.0,0.0,0.0,dark),out);
    out = over(vec4<f32>(rune_linear_to_srgb(edge.rgb),1.0)*rim*edge.a,out);
    out = over(vec4<f32>(rune_linear_to_srgb(ink.rgb),1.0)*body*ink.a,out);
    return rune_from_srgb(vec4<f32>(out.rgb/max(out.a,0.0001),out.a));
}
