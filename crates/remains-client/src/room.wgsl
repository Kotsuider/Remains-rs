struct Params {
    viewport: vec2f,
    marker: vec2f,
    time: f32,
    paused: f32,
    srgb: f32,
    height: f32,
    options: vec4f,
    camera: vec4f,
    platform: vec4f,
    pip_open: vec4f, // UiLayer (HUD / PipBuck / title), HP, held object index + 1, hit intensity
    magic_color: vec4f,
    horn: vec4f,
    jump: vec4f,
    debris_tint: vec4f,
}
@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var<storage, read> data: array<u32>;
@group(0) @binding(2) var materials: texture_2d<f32>;
@group(0) @binding(3) var bilinear: sampler;

@group(0) @binding(4) var player: texture_2d<f32>;

@group(0) @binding(5) var water: texture_2d<f32>;

@group(0) @binding(6) var boxes: texture_2d<f32>;

@group(0) @binding(9) var weapon_tex: texture_2d<f32>;
@group(0) @binding(11) var loot_tex: texture_2d<f32>;
@group(0) @binding(10) var raider_tex: texture_2d<f32>;

@group(0) @binding(13) var quake_tex: texture_2d<f32>;
@group(0) @binding(12) var checkpoint_tex: texture_2d<f32>;
@group(0) @binding(8) var pip: texture_2d<f32>;
@group(0) @binding(7) var fog: texture_2d<f32>;

// Array layout follows hud.rs. Each object occupies four words.
const lights_offset = 3505u + 64u * 4u;
const panel_offset = lights_offset + 1u + 24u * 6u;
const combat_offset = panel_offset + 1u + 384u * 11u;
const checkpoint_offset = combat_offset + 899u;
const sign_offset = checkpoint_offset + 1u + 8u * 4u;
const fixture_size = vec2f(1024.,1792.);

// Sample only within this frame so neighbouring atlas cells cannot cast a glow.
fn outline(tex:texture_2d<f32>, origin:vec2f, size:vec2f, pixel:vec2f, alpha:f32)->f32 {
    let dims_px=vec2f(textureDimensions(tex));
    var lo=alpha;
    var hi=alpha;
    for(var j=0u;j<4u;j++){
        let shift=select(vec2f(2.,0.),vec2f(0.,2.),j>=2u)*select(-1.,1.,j%2u==0u);
        let sample_pos=origin+clamp(pixel+shift,vec2f(0.5),size-vec2f(0.5));
        let a=textureSampleLevel(tex,bilinear,sample_pos/dims_px,0.).a;
        lo=min(lo,a);
        hi=max(hi,a);
    }
    return min(1.,0.16*alpha+0.9*(hi-lo));
}

fn room_objects(p:vec2f,base:vec3f,debug:bool)->vec3f {
    var rgb=base;
    let cp_count=data[checkpoint_offset];
    for(var i=0u;i<cp_count;i++){
        let k=checkpoint_offset+1u+i*4u;
        let anchor=bitcast<vec2f>(vec2u(data[k],data[k+1u]));
        let frame=data[k+2u];
        let local=p-anchor;
        if local.x>=-41.0 && local.x<42.0 && local.y>=-120.0 && local.y<0.0 {
            let cell=vec2f(f32(frame%7u),f32(frame/7u));
            let uv=(cell*vec2f(132.0,120.0)+clamp(local+vec2f(66.0,120.0),vec2f(0.5),vec2f(131.5,119.5)))/fixture_size;
            if all(uv>=vec2f(0.0)) && all(uv<vec2f(1.0)) {
                let texel=textureSampleLevel(checkpoint_tex,bilinear,uv,0.0);
                rgb=texel.rgb+rgb*(1.0-texel.a);
            }
        }
    }
    let count=u32(bitcast<f32>(data[3504u]));
    for(var i=0u;i<count;i++){
        let k=3505u+i*4u;
        let delta=p-bitcast<vec2f>(vec2u(data[k],data[k+1u]));
        let dims=bitcast<vec2f>(vec2u(data[k+2u],data[k+3u]));
        let gate=dims.x<0.;
        let size=abs(dims);
        let open=gate && dims.y<0.;
        if open && debug {continue;}
        if debug {

            let d=abs(delta+vec2f(0.,size.y*0.5))-size*0.5;
            if all(d<vec2f(0.)){rgb=select(mix(rgb,amber,0.28),amber,any(d>vec2f(-2.)));}
        }else{
            let local=delta+vec2f(64.,select(112.,122.,gate));
            if all(local>=vec2f(0.5)) && all(local<vec2f(127.5)){
                let cell=vec2f(f32(i%8u),f32(i/8u)+select(0.,8.,open));
                let texel=textureSampleLevel(boxes,bilinear,(cell*128.+local)/vec2f(textureDimensions(boxes)),0.);
                rgb=texel.rgb+rgb*(1.-texel.a);
                let held=f32(i+1u)==u.pip_open.z;
                if held {
                    let strength=outline(boxes,cell*128.,vec2f(128.),local,texel.a);
                    rgb=mix(rgb,u.magic_color.rgb,strength);
                }
            }
        }
    }
    return rgb;
}

@vertex fn vertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

const mint = vec3f(0.40, 0.95, 0.79);
const amber = vec3f(1.0, 0.74, 0.33);
const paper = vec3f(0.82,0.90,0.89);
const night = vec3f(0.043,0.073,0.094);

fn solid(i: i32) -> bool {
    return (data[max(0,i)] & 3u) != 0u;
}

fn map_color(p: vec2f) -> vec3f {
    let cell = vec2i(floor(p / 24.0));
    let index = cell.y * 48 + cell.x;
    let tile = data[index];
    let top = f32((tile >> 4u) & 3u)*6.0;
    let base = select(0u,tile & 3u,p.y-f32(cell.y)*24.0>=top);
    let q = p - vec2f(cell) * 24.0;
    var col = vec3f(0.073,0.14,0.17);
    if base == 1u {
        col = vec3f(0.10,0.19,0.22);
        if (i32(p.x + p.y) % 10) < 2 {col += vec3f(0.026);}
    } else if base != 0u {
        col = select(vec3f(0.26,0.46,0.48), vec3f(0.43,0.54,0.52),base==3u);
        if q.y < top+2.0 {col += vec3f(0.08);}
    }
    if min(q.x,q.y) < 1.0 {col *= 0.72;}
    if base != 0u {
        if (q.y < top+2.0 && cell.y>0 && !solid(index-48)) ||
           (q.y >= 22.0 && cell.y<24 && !solid(index+48)) ||
           (q.x < 2.0 && cell.x>0 && !solid(index-1)) ||
           (q.x >= 22.0 && cell.x<47 && !solid(index+1)) {col = mint*0.85;}
    }
    if (tile & 256u)!=0u && base==0u {
        let wave = sin(p.x*0.12-u.time*3.0);
        col=mix(col,vec3f(0.05,0.43,0.68),0.65+0.035*wave);
        if (index<48 || (data[index-48]&256u)==0u) && q.y<2.0+wave {col=vec3f(0.39,0.85,1.0);}
    }
    if (tile & 192u)!=0u {
        let fraction=select(q.x/24.0,1.0-q.x/24.0,(tile&64u)!=0u);
        let ramp=mix(top,24.0,fraction);
        if abs(q.y-ramp)<1.9 {col=amber;}
    }
    if (tile & 8u) != 0u && abs(q.x-12.0)<7.0 {
        if abs(q.x-12.0)>5.0 || (i32(q.y)%8)<2 {col = amber*0.85;}
    }
    if (tile & 4u) != 0u && q.y < 3.0 {col = mix(col,amber,select(1.0,0.55,u.options.x>0.0));}
    let half = vec2f(15.0,u.height*0.3);
    let delta = p - u.marker*0.6 + vec2f(0.0,half.y);
    let d = abs(delta)-half;
    let edge = max(d.x,d.y);
    col += amber * (0.24 * exp(-0.11*abs(edge)));
    if edge <= 0.0 {
        col = mix(col,amber,0.4);
        if edge > -2.0 || length(delta)<2.5 {col=amber;}
    }
    if d.y > 0.0 && delta.y<0.0 && d.y<4.0 && abs(delta.x)<3.0 {
        col=amber;
    }
    return col;
}

// The HUD uses five columns per glyph, plus one blank column.
fn text_pixel(p:vec2f, row:u32, scale:f32) -> bool {
    let v = floor(p/scale);
    if any(v<vec2f(0.0)) || v.x>=384.0 || v.y>=7.0 {return false;}
    return (data[1200u + row*384u + u32(v.x)] & (1u << u32(v.y))) != 0u;
}

fn player_sample(p:vec2f) -> vec4f {
    let local = (p - u.marker) * vec2f(u.options.y, 1.0) + u.options.zw;
    let uv = local / vec2f(textureDimensions(player));
    if all(uv >= vec2f(0.0)) && all(uv < vec2f(1.0)) {
        return textureSampleLevel(player,bilinear,uv,0.0);
    }
    return vec4f(0.0);
}

fn rtx_ign(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

fn rtx_solid_point(p: vec2f, check_boxes: bool) -> bool {
    if p.x < 0.0 || p.y < 0.0 || p.x >= 1920.0 || p.y >= 1000.0 {
        return true;
    }
    let cell = vec2i(floor(p / 40.0));
    let idx = cell.y * 48 + cell.x;
    let tile = data[idx];
    let q = p - vec2f(cell) * 40.0;
    if (tile & 3u) != 0u {
        let top = f32((tile >> 4u) & 3u) * 10.0;
        if (tile & 192u) != 0u {
            let frac = select(q.x / 40.0, 1.0 - q.x / 40.0, (tile & 64u) != 0u);
            let ramp = mix(top, 40.0, frac);
            return q.y >= ramp;
        }
        if q.y >= top {
            return true;
        }
    }
    if check_boxes {
        let count = u32(bitcast<f32>(data[3504u]));
        for (var i = 0u; i < count; i++) {
            let k = 3505u + i * 4u;
            let pos = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
            let size = bitcast<vec2f>(vec2u(data[k + 2u], data[k + 3u]));
            if p.x >= pos.x - size.x * 0.5 && p.x <= pos.x + size.x * 0.5
                && p.y >= pos.y - size.y && p.y <= pos.y
            {
                return true;
            }
        }
    }
    return false;
}

// Single smooth shadow ray integrating continuous thickness through solid geometry.
// Eliminates concentric banding inside walls and floors.
fn rtx_trace_ray(origin: vec2f, dst: vec2f, jitter: f32) -> f32 {
    let delta = dst - origin;
    let dist = length(delta);
    if dist < 2.0 {
        return 1.0;
    }
    let dir = delta / dist;
    let steps = 48;
    let step = dist / f32(steps);
    var d = step * jitter;
    var solid_dist = 0.0;
    for (var i = 0; i < 48; i++) {
        if d >= dist {
            break;
        }
        if rtx_solid_point(origin + dir * d, true) {
            solid_dist += step;
            if solid_dist > 140.0 {
                return 0.0;
            }
        }
        d += step;
    }
    return exp(-solid_dist / 36.0);
}

// Multi-sample area-light soft shadow for smooth physical penumbra without staircase edges.
fn rtx_trace_shadow(origin: vec2f, dst: vec2f, radius: f32, pixel: vec2f) -> f32 {
    let delta = dst - origin;
    let dist = length(delta);
    if dist < 4.0 {
        return 1.0;
    }
    let perp = vec2f(-delta.y, delta.x) / dist;
    let j = rtx_ign(pixel);
    var sum = 0.0;
    // 5 stratified samples across the emitter disk for clean penumbras.
    for (var k = 0; k < 5; k++) {
        let u_off = (f32(k) + j) / 5.0 * 2.0 - 1.0;
        sum += rtx_trace_ray(origin + perp * (u_off * radius), dst, fract(j + f32(k) * 0.37));
    }
    return sum * 0.2;
}

fn rtx_caustic(p: vec2f, t: f32) -> f32 {
    let a = sin(p.x * 0.065 + t * 1.9 + sin(p.y * 0.04 - t * 1.3));
    let b = cos(p.y * 0.085 - t * 1.6 + sin(p.x * 0.05 + t * 1.1));
    let c = pow(max(0.0, a * b * 0.5 + 0.5), 3.0);
    return c;
}

fn rtx_gi_and_ao(p: vec2f, is_opaque: bool, t: f32) -> vec4f {
    // 16 golden-angle rays with IGN jitter and continuous distance attenuation for silky AO + GI.
    var occ = 0.0;
    var bounce = vec3f(0.0);
    let max_reach = 190.0;
    let start_offset = select(1.5, 4.0, is_opaque);
    let jitter = rtx_ign(p + vec2f(17.3, 9.1)) * 0.392699;
    let golden = 2.3999632;
    let torch_pos = u.marker + vec2f(u.options.y * 16.0, -u.height * 0.65);

    for (var r = 0; r < 16; r++) {
        let ang = f32(r) * golden + jitter;
        let dir = vec2f(cos(ang), sin(ang));
        var d = start_offset;
        var hit = false;
        let step_base = 10.0;
        for (var s = 0; s < 14; s++) {
            d += step_base + f32(s) * 1.4;
            if d > max_reach {
                break;
            }
            let sp = p + dir * d;
            if sp.x < 0.0 || sp.y < 0.0 || sp.x >= 1920.0 || sp.y >= 1000.0 {
                let w = 1.0 - d / max_reach;
                occ += w * w * 0.65;
                hit = true;
                break;
            }
            let sc = vec2i(floor(sp / 40.0));
            let sidx = sc.y * 48 + sc.x;
            let stile = data[sidx];
            if (stile & 256u) != 0u && (stile & 3u) == 0u {
                let w = 1.0 - d / max_reach;
                let pulse = 0.85 + 0.15 * sin(t * 2.2 + sp.x * 0.05);
                bounce += vec3f(0.09, 0.55, 0.46) * (w * w * pulse * 0.72);
                hit = true;
                break;
            }
            if rtx_solid_point(sp, false) {
                let w = 1.0 - d / max_reach;
                if !is_opaque {
                    occ += w * w;
                } else {
                    occ += w * w * 0.35;
                }
                // One-bounce warm indirect light from lit walls near the torch.
                let td = length(sp - torch_pos);
                if td < 280.0 {
                    let wt = 1.0 - td / 280.0;
                    let wall_tint = textureSampleLevel(materials, bilinear, sp / vec2f(1920.0, 1000.0), 0.0).rgb;
                    bounce += (wall_tint * 0.65 + vec3f(0.24, 0.16, 0.08)) * (wt * wt * w * 0.26);
                }
                hit = true;
                break;
            }
        }
        if !hit {
            bounce += vec3f(0.11, 0.17, 0.22) * select(0.16, 0.36, dir.y < -0.15);
        }
    }
    let ao = clamp(1.0 - (occ / 16.0) * 1.15, 0.22, 1.0);
    return vec4f(bounce / 4.0, ao);
}

fn rtx_water_reflection(p: vec2f, surf_y: f32, t: f32) -> vec3f {
    let depth = max(0.0, p.y - surf_y);
    let wave_dx = cos(p.x * 0.072 - t * 2.7) * 0.9 + cos(p.x * 0.15 + t * 3.1) * 0.45;
    let rp = vec2f(clamp(p.x + wave_dx * (2.5 + depth * 0.06), 1.0, 1919.0), max(1.0, surf_y - depth * 0.88));
    let tex = textureSampleLevel(materials, bilinear, rp / vec2f(1920.0, 1000.0), 0.0);
    var refl = tex.rgb + night * (1.0 - tex.a);
    refl = room_objects(rp, refl, false);
    if all(abs(rp - u.marker) < vec2f(96.0, 145.0)) {
        let sp = player_sample(rp);
        refl = sp.rgb + refl * (1.0 - sp.a);
    }
    // Brighten the reflected Pip-Boy torch slightly for lively water highlights.
    let tp = u.marker + vec2f(u.options.y * 16.0, -u.height * 0.65);
    let td = length(rp - tp);
    refl += vec3f(1.0, 0.78, 0.42) * exp(-td * td / 26000.0) * 0.9;
    return refl;
}

fn rtx_aces(x: vec3f) -> vec3f {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

fn scene(p:vec2f) -> vec3f {
    let rtx = u.camera.w > 0.5;
    let cell=vec2i(floor(p/40.0));
    let index=cell.y*48+cell.x;
    let tile=data[index];
    let q=p-vec2f(cell)*40.0;
    let top=f32((tile>>4u)&3u)*10.0;
    let opaque=solid(index) && q.y>=top;
    let tex=textureSampleLevel(materials,bilinear,p/vec2f(1920.0,1000.0),0.0);
    var color=tex.rgb+night*(1.0-tex.a);
    if opaque && cell.y>0 && (!solid(index-48) || top>0.0) {
        color+=vec3f(0.11,0.105,0.08)*(1.0-smoothstep(0.0,2.5,q.y-top));
    }

    color=room_objects(p,color,false);
    if !rtx {
        let light=(p-u.marker+vec2f(0.0,42.0))/vec2f(315.0,245.0);
        color*=vec3f(0.85,0.90,0.95)+vec3f(0.38,0.33,0.25)*exp(-dot(light,light));
    }
    let deck=p-u.platform.xy;
    if u.platform.w>0.0 && all(deck>=vec2f(0.0)) && deck.x<u.platform.z && deck.y<13.0 {
        let stripe=fract((deck.x+deck.y)/18.0)<0.5;
        color=select(vec3f(0.12,0.15,0.16),vec3f(0.82,0.54,0.16),stripe);
        if deck.y<2.0 {color=paper;}
        if deck.y>9.0 {color=night;}
    }
    if all(abs(p-u.marker)<vec2f(96.0,145.0)) {
        let shadow=player_sample(p-vec2f(5.0,6.0));
        if !opaque {color*=1.0-0.36*shadow.a;}
        let sprite=player_sample(p);
        if u.jump.w > 0.0 && sprite.a < 1.0 {
            // Approximate Flash's outer GlowFilter with two rings of alpha taps.
            let blur = 2.0 + u.jump.w * 0.25;
            var halo = 0.0;
            for (var j = 0; j < 8; j++) {
                let a = f32(j) * 0.78539816;
                let offset = vec2f(cos(a), sin(a)) * blur;
                halo += player_sample(p + offset * 0.38).a * 0.7;
                halo += player_sample(p + offset * 0.83).a * 0.3;
            }
            color = mix(color, u.magic_color.rgb, min(1.0, halo * u.jump.w / 80.0));
        }
        color=sprite.rgb+color*(1.0-sprite.a);
    }
    if rtx {
        let gi = rtx_gi_and_ao(p, opaque, u.time);
        let torch_pos = u.marker + vec2f(u.options.y * 16.0, -u.height * 0.65);
        let t_delta = p - torch_pos;
        let t_dist = length(t_delta);
        let atten = 1.0 / (1.0 + (t_dist / 195.0) * (t_dist / 195.0) * 1.4);
        let vis_torch = rtx_trace_shadow(torch_pos, p, 14.0, p);
        // Balanced, natural Pip-Boy / headlamp glow (not blowing out nearby brick).
        let cone_dir = normalize(vec2f(u.options.y * 0.94, 0.12));
        let align = dot(select(vec2f(1.0, 0.0), t_delta / t_dist, t_dist > 0.01), cone_dir);
        let cone = 0.62 + 0.38 * smoothstep(-0.25, 0.82, align);
        let torch_light = vec3f(0.62, 0.52, 0.36) * (atten * cone * vis_torch);

        // Room lamps / glowing props extracted from original back_*_l clips.
        let light_count = u32(bitcast<f32>(data[lights_offset]));
        var lamp_light = vec3f(0.0);
        var lamp_halo = vec3f(0.0);
        for (var i = 0u; i < light_count; i++) {
            let k = lights_offset + 1u + i * 6u;
            let lpos = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
            let lrad = max(80.0, bitcast<f32>(data[k + 2u]));
            let lcol = bitcast<vec3f>(vec3u(data[k + 3u], data[k + 4u], data[k + 5u]));
            let ldist = length(p - lpos);
            let max_range = lrad * 2.3;
            if ldist < max_range {
                let d_norm = ldist / lrad;
                let falloff = (1.0 - ldist / max_range);
                let latten = (falloff * falloff) / (1.0 + d_norm * d_norm * 1.6);
                let lvis = rtx_trace_shadow(lpos, p, 12.0, p);
                lamp_light += lcol * (latten * lvis * 1.55);
                // Soft visible yellow/tinted bulb halo even on the lamp fixture itself.
                let bulb = exp(-ldist * ldist / (lrad * lrad * 0.085));
                lamp_halo += lcol * (bulb * 0.34);
            }
        }

        // Cool overhead ambient shaft from open space directly above the room.
        let sky_origin = vec2f(p.x, max(4.0, p.y - 420.0));
        let sky_vis = rtx_trace_shadow(sky_origin, p, 22.0, p);
        let sky_light = vec3f(0.16, 0.24, 0.34) * sky_vis * (1.0 - p.y / 1450.0);

        let total_light = vec3f(0.20, 0.24, 0.28) * gi.w + gi.rgb + sky_light + torch_light + lamp_light;
        color = color * total_light + lamp_halo;
        // Subtle volumetric glow around the player's torch.
        let vol = exp(-t_dist * t_dist / 24000.0) * (0.25 + 0.75 * vis_torch);
        color += vec3f(0.06, 0.045, 0.025) * vol;
    }
    // Grafon draws units and HP bars below both visVoda and visLight.
    color = combat_layer(p, color);
    if !opaque && (tile&256u)!=0u {
        let surface=cell.y==0 || (data[max(0,index-48)]&259u)==0u;
        let wave=sin(p.x*0.072-u.time*2.7)+0.45*sin(p.x*0.15+u.time*3.1);
        let y=select(q.y,40.0+clamp(q.y-wave,0.5,39.5),surface);
        let fluid=textureSampleLevel(water,bilinear,vec2f(q.x/40.0,y/80.0),0.0);
        let depth=select(1.0,smoothstep(0.0,22.0,q.y),surface);
        if rtx {
            var top_cell = cell.y;
            for (var up = 0; up < 10; up++) {
                if top_cell <= 0 || (data[(top_cell - 1) * 48 + cell.x] & 256u) == 0u {
                    break;
                }
                top_cell -= 1;
            }
            let surf_y = f32(top_cell) * 40.0 + wave;
            let w_depth = max(0.0, p.y - surf_y);
            let fresnel = clamp(0.16 + 0.44 * exp(-w_depth / 58.0), 0.14, 0.62);
            let refl = rtx_water_reflection(p, surf_y, u.time);
            let absorb = exp(-vec3f(0.015, 0.006, 0.008) * w_depth);
            let caust = rtx_caustic(p + vec2f(wave * 10.0, 0.0), u.time) * exp(-w_depth / 220.0);
            var underwater = color * absorb + vec3f(0.14, 0.48, 0.42) * caust * 0.42;
            underwater = underwater * (1.0 - fluid.a * 0.36) + fluid.rgb * (0.34 - depth * 0.10);
            color = mix(underwater, refl, fresnel);
            if surface {
                color += vec3f(0.45, 0.72, 0.70) * (1.0 - smoothstep(0.0, 2.2, abs(q.y - 1.5 - wave)));
            }
        } else {
            color=color*(1.0-fluid.a*0.49)+fluid.rgb*(0.44-depth*0.15);
            if surface {color+=vec3f(0.24,0.36,0.38)*(1.0-smoothstep(0.0,1.7,abs(q.y-1.5-wave)));}
        }
    }
    // Grafon.visLight (lightBmp 49x28, offset -20,-60, scale 40x40, bilinear alpha overlay).
    let fog_uv=(p-vec2f(-20.0,-60.0))/vec2f(1960.0,1120.0);
    let fog_alpha=textureSampleLevel(fog,bilinear,fog_uv,0.0).r;
    color*=1.0-fog_alpha;
    // sign1 uses Grafon's layer 4, above visLight.
    for (var i=0u; i<u32(bitcast<f32>(data[sign_offset])); i++) {
        let k=sign_offset+1u+i*3u;
        let local=p-bitcast<vec2f>(vec2u(data[k],data[k+1u]));
        if all(abs(local)<vec2f(95.5)) {
            let frame=u32(bitcast<f32>(data[k+2u]));
            let center=vec2f(96.,1120.)+192.*vec2f(f32(frame%5u),f32(frame/5u));
            let sign_pixel=textureSampleLevel(checkpoint_tex,bilinear,(center+local)/fixture_size,0.);
            color=sign_pixel.rgb+color*(1.-sign_pixel.a);
        }
    }
    if rtx {
        color = rtx_aces(color * 1.06);
    }
    return color;
}

// Panel follows the object and light buffers. See hud::PANEL_OFFSET.
fn weapon_sample(uv: vec2f) -> vec4f {
    if all(uv >= vec2f(0.0)) && all(uv < vec2f(1.0)) {
        return textureSampleLevel(weapon_tex, bilinear, uv, 0.0);
    }
    return vec4f(0.0);
}

fn raider_sample(uv: vec2f) -> vec4f {
    if all(uv >= vec2f(0.0)) && all(uv < vec2f(1.0)) {
        return textureSampleLevel(raider_tex, bilinear, uv, 0.0);
    }
    return vec4f(0.0);
}

// 3x5 bitmap font packed into 15 bits (row-major, bit 14 = top-left).
fn dmg_digit_bit(d: u32, x: i32, y: i32) -> bool {
    if x < 0 || x >= 3 || y < 0 || y >= 5 {
        return false;
    }
    var mask = 0u;
    switch d {
        case 0u: { mask = 0x7b6fu; }
        case 1u: { mask = 0x2492u; }
        case 2u: { mask = 0x73e7u; }
        case 3u: { mask = 0x73cfu; }
        case 4u: { mask = 0x5bc9u; }
        case 5u: { mask = 0x79cfu; }
        case 6u: { mask = 0x79efu; }
        case 7u: { mask = 0x7249u; }
        case 8u: { mask = 0x7befu; }
        case 9u: { mask = 0x7bcfu; }
        default: { mask = 0u; }
    }
    let bit = u32((4 - y) * 3 + (2 - x));
    return ((mask >> bit) & 1u) != 0u;
}

// Panel follows the object and light buffers. See hud::PANEL_OFFSET.
fn combat_layer(p: vec2f, base: vec3f) -> vec3f {
    var rgb = base;
    let base_off = combat_offset;
    let w_off = base_off + 215u;
    let p_off = w_off + 8u;
    let d_off = p_off + 241u;
    let n_off = d_off + 193u;
    let w_flags = data[w_off + 7u];
    let has_weapon_tex = (w_flags & 2u) != 0u;
    let has_raider_tex = (w_flags & 4u) != 0u;

    // Persistent room decals (bullet holes, wall splatters, floor blood pools).
    let decal_count = data[d_off];
    for (var i = 0u; i < decal_count; i++) {
        let k = d_off + 1u + i * 4u;
        let dp = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let rad = max(bitcast<f32>(data[k + 2u]), 1.0);
        let packed = data[k + 3u];
        let kind = packed & 0xffu;
        let seed_f = f32((packed >> 8u) & 0xffu) * 0.17;
        let delta = p - dp;
        if abs(delta.x) > rad * 2.2 || abs(delta.y) > rad * 1.8 {
            continue;
        }
        if kind == 0u {
            // Bullet hole & charred scorch ring.
            let dist = length(delta);
            if dist < rad {
                let core = 1.0 - smoothstep(rad * 0.15, rad * 0.55, dist);
                let rim = smoothstep(rad * 0.3, rad, dist);
                rgb = mix(rgb, vec3f(0.03, 0.03, 0.03), (1.0 - rim) * 0.86);
                rgb = mix(rgb, vec3f(0.16, 0.13, 0.10), core * 0.25);
            }
        } else if kind == 1u {
            // Wall blood splatter with organic radius wobble.
            let ang = atan2(delta.y, delta.x);
            let wob = 0.78 + 0.24 * sin(ang * 5.0 + seed_f);
            let dist = length(delta);
            if dist < rad * wob {
                let edge = smoothstep(rad * wob * 0.4, rad * wob, dist);
                rgb = mix(rgb, vec3f(0.42, 0.04, 0.04), (1.0 - edge * 0.35) * 0.82);
            }
        } else {
            // Flattened floor blood pool.
            let e_dist = length(vec2f(delta.x / (rad * 1.65), delta.y / (rad * 0.42)));
            if e_dist < 1.0 {
                let a = (1.0 - smoothstep(0.65, 1.0, e_dist)) * 0.85;
                rgb = mix(rgb, vec3f(0.36, 0.03, 0.04), a);
            }
        }
    }

    // Foot-aligned SWF clips, packed after the twelve damage labels.
    let loot_off = n_off + 49u;
    for (var i = 0u; i < data[loot_off]; i++) {
        let k = loot_off + 1u + 3u*i;
        let delta = p - bitcast<vec2f>(vec2u(data[k], data[k+1u]));
        let local = delta + vec2f(32.0,62.0);
        if all(local >= vec2f(0.5)) && all(local < vec2f(63.5)) {
            let slot = data[k+2u];
            let origin = vec2f(f32(slot % 32u), f32(slot / 32u))*64.0;
            let pixel = textureSampleLevel(loot_tex,bilinear,(origin+local)/2048.0,0.0);
            rgb = rgb*(1.0-pixel.a)+pixel.rgb;
        }
    }

    let enemy_count = data[base_off];
    for (var i = 0u; i < enemy_count; i++) {
        let k = base_off + 1u + i * 8u;
        let pos = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let dims=data[k+2u];
        let size=vec2f(f32(dims&255u),f32((dims>>8u)&255u));
        let frame_size=vec2f(f32((dims>>16u)&255u),f32(dims>>24u))+vec2f(1.0);
        let origin=vec2f(f32(data[k+3u]&65535u),f32(data[k+3u]>>16u));
        let anchor=vec2f(f32((data[k+4u]>>16u)&255u),f32(data[k+4u]>>24u));
        let hp=f32(data[k+4u]&65535u)/65535.0;
        let flags = data[k + 5u];
        let flash = f32(flags & 7u) / 6.0;
        let facing = select(1.0, -1.0, (flags & 16u) != 0u);
        let dead = (flags & 32u) != 0u;
        let anim_row = (flags >> 8u) & 0x0fu;
        let raider=(flags&128u)!=0u;
        if has_raider_tex && (flags&8u)!=0u {
            // Anchor the hooves while the upper body recoils and settles.
            let upper=clamp((pos.y-p.y)/65.0,0.0,1.0);
            let recoil=f32((flags>>12u)&7u)/5.0;
            let breath=select(0.0,1.2*sin(4.0*u.time+2.1*f32(i)),anim_row==0u && raider);
            let winding = (flags & (1u<<22u)) != 0u;
            let posture = select(6.0, -6.0, data[k+6u]==0u && raider);
            let lean=select(upper*(posture*recoil*recoil+3.0*flash+select(0.0,5.0,winding)),0.0,dead);
            let local_x = (p.x - pos.x) * facing + anchor.x + lean;
            let local_y = (p.y - pos.y) + anchor.y + upper*breath + lean*0.35;
            if local_x >= 0.0 && local_x < frame_size.x && local_y >= 0.0 && local_y < frame_size.y {
                let pixel=clamp(vec2f(local_x,local_y),vec2f(0.5),frame_size-vec2f(0.5));
                let uv=(origin+pixel)/vec2f(textureDimensions(raider_tex));
                let texel = raider_sample(uv);
                if texel.a > 0.01 {
                    var c = texel.rgb;
                    var a = texel.a;
                    if dead {
                        let mode = (flags >> 6u) & 3u;
                        if mode == 0u {
                            c *= 0.85;
                        } else {
                            // Desintegr.step brightens the last pose, then dissolves its pixels.
                            let age = f32(flags >> 24u);
                            let tint = select(vec3f(1.0,0.392,0.0),vec3f(0.0,1.0,0.392),mode==2u);
                            c = min(vec3f(a), c + a*tint*min(age/10.0,1.0));
                            let grain = fract(52.9829189*fract(dot(floor(pixel)+origin,vec2f(0.06711056,0.00583715))));
                            if grain < (age-10.0)/30.0 {
                                a = 0.0;
                                c = vec3f(0.0);
                            }
                        }
                    } else {
                        c = mix(c, vec3f(a, a * 0.80, a * 0.68), flash * 0.75);
                    }
                    rgb = c + rgb * (1.0 - a);
                }
                if (flags & (1u<<15u))!=0u {
                    let strength=outline(raider_tex,origin,frame_size,pixel,texel.a);
                    rgb=mix(rgb,u.magic_color.rgb,strength);
                }
            }
            if dead {
                continue;
            }
        } else {
            if dead {
                continue;
            }

            let center = pos - vec2f(0.0, size.y * 0.5);
            let d = p - center;
            let body_d = max(abs(d.x) - size.x * 0.36, abs(d.y - 6.0) - size.y * 0.34);
            let head_c = vec2f(facing * 4.0, -size.y * 0.34);
            let head_d = length(d - head_c) - 13.0;
            let gun_d = max(abs(d.x - facing * 22.0) - 13.0, abs(d.y + 4.0) - 3.5);
            let visor_d = max(abs(d.x - facing * 10.0) - 5.0, abs(d.y - head_c.y + 2.0) - 2.6);
            let mohawk_d = max(abs(d.x - facing * 1.0) - 3.0, abs(d.y - head_c.y + 15.0) - 5.0);

            if body_d < 0.0 || head_d < 0.0 || gun_d < 0.0 || mohawk_d < 0.0 {
                var col = vec3f(0.26, 0.16, 0.14);
                if head_d < 0.0 {
                    col = vec3f(0.58, 0.42, 0.34);
                }
                if mohawk_d < 0.0 {
                    col = vec3f(0.86, 0.22, 0.18);
                }
                if gun_d < 0.0 {
                    col = vec3f(0.18, 0.20, 0.22);
                }
                if visor_d < 0.0 {
                    col = vec3f(1.0, 0.32, 0.20);
                }
                let rim = (body_d > -2.5 && body_d < 0.0) || (head_d > -2.0 && head_d < 0.0);
                if rim {
                    col = mix(col, vec3f(0.95, 0.36, 0.26), 0.55);
                }
                col = mix(col, vec3f(1.0, 0.85, 0.72), flash * 0.85);
                rgb = select(col,mix(col,u.magic_color.rgb,select(0.16,0.9,rim)),(flags & (1u<<15u))!=0u);
            }
        }

        let clip = data[k+6u];
        if !dead && has_raider_tex && clip != 0u {
            let angle = bitcast<f32>(data[k+7u]);
            let axis = vec2f(cos(angle), sin(angle));
            let kick = f32((flags>>12u)&7u);
            let bob = select(0.0, 2.0*sin(f32((flags>>16u)&127u)*1.57), anim_row!=0u);
            let grip = pos + vec2f(facing*(size.x*0.55-kick), -size.y*0.55+bob);
            let d = (p-grip)*vec2f(facing,1.0);
            let pixel = vec2f(dot(d,axis), dot(d,vec2f(-axis.y,axis.x)))+vec2f(48.0);
            if all(pixel>=vec2f(0.5)) && all(pixel<vec2f(95.5)) {
                let corner = vec2f(f32(clip&65535u), f32(clip>>16u));
                let texel = raider_sample((corner+pixel)/vec2f(textureDimensions(raider_tex)));
                rgb = texel.rgb + rgb * (1.0-texel.a);
            }
        }
        if (flags & (1u<<23u))!=0u {continue;}
        if (flags & 64u)!=0u {
            let d=abs(p-pos+vec2f(0.0,size.y*0.5));
            let queued=flags>>24u;
            if max(d.x,d.y)<45.0 && max(d.x,d.y)>42.0 && min(d.x,d.y)>27.0 {
                rgb=select(mint,amber,queued>0u);
            }
            if d.y>52.0 && d.y<58.0 && d.x<4.0*f32(queued) && d.x%4.0<3.0 {rgb=amber;}
        }
        // HP bar above enemy head.
        let bar_y_off = select(size.y + 16.0, 102.0, raider);
        let bar_p = p - (pos - vec2f(0.0, bar_y_off));
        if abs(bar_p.x) < 27.0 && abs(bar_p.y) < 4.5 {
            if abs(bar_p.x) >= 25.0 || abs(bar_p.y) >= 2.5 {
                rgb = vec3f(0.05, 0.06, 0.07);
            } else {
                let u_bar = (bar_p.x + 25.0) / 50.0;
                if u_bar <= hp {
                    let hp_col = mix(vec3f(0.95, 0.22, 0.18), vec3f(0.28, 0.90, 0.42), hp);
                    rgb = hp_col;
                } else {
                    rgb = vec3f(0.16, 0.08, 0.08);
                }
            }
        }
    }

    if u.jump.z > 0.0 {
        let uv = (p - u.jump.xy) / vec2f(textureDimensions(quake_tex)) + 0.5;
        if all(uv >= vec2f(0.0)) && all(uv < vec2f(1.0)) {
            let wave = textureSampleLevel(quake_tex, bilinear, uv, 0.0);
            // Preserve visualQuake's alpha and shading, using the character palette.
            let intensity = max(wave.r, max(wave.g, wave.b));
            rgb = intensity * u.magic_color.rgb + rgb * (1.0 - wave.a);
        }
    }
    let horn = u.marker + u.horn.xy * vec2f(u.options.y, 1.0);
    let hd = p - horn;
    if u.horn.z > 0.0 && dot(hd,hd) < 625.0 {
        rgb += u.magic_color.rgb * (0.55 * u.horn.z * exp(-dot(hd,hd)/85.0));
    }
    // Equipped weapon sprite with the selected telekinesis glow
    // and subtle magic shimmer tether from her unicorn horn.
    if (w_flags & 1u) != 0u {
        let mount = bitcast<vec2f>(vec2u(data[w_off], data[w_off + 1u]));
        let ang = bitcast<f32>(data[w_off + 2u]);
        let recoil = bitcast<f32>(data[w_off + 3u]);
        let aim_left = (w_flags & 8u) != 0u;
        let w_dir = vec2f(cos(ang), sin(ang));
        let w_pos = mount - w_dir * (recoil * 6.0);
        let pulse = 0.84 + 0.16 * sin(u.time * 5.0);
        let glow_col = u.magic_color.rgb;

        // Delicate telekinesis wisp curve from horn toward floating pistol.

        let h_min = min(horn, w_pos) - vec2f(14.0);
        let h_max = max(horn, w_pos) + vec2f(14.0);
        if u.horn.z > 0.0 && all(p >= h_min) && all(p <= h_max) {
            let seg = w_pos - horn;
            let seg_len = max(dot(seg, seg), 0.001);
            let t = clamp(dot(p - horn, seg) / seg_len, 0.0, 1.0);
            let arc = sin(t * 3.14159) * (3.5 + 1.8 * sin(u.time * 4.5 + t * 6.0));
            let perp = normalize(vec2f(-seg.y, seg.x));
            let curve_pt = horn + seg * t + perp * arc;
            let d_tether = length(p - curve_pt);
            if d_tether < 7.0 {
                let flow = 0.55 + 0.45 * sin(t * 14.0 - u.time * 9.0);
                let fade_end = smoothstep(0.0, 0.18, t) * smoothstep(1.0, 0.82, t);
                rgb += glow_col * (exp(-d_tether * 0.55) * 0.28 * flow * fade_end * pulse);
            }
        }

        let delta = p - w_pos;
        let dist_w = length(delta);
        if dist_w < 58.0 {
            // Soft ambient telekinesis cast around weapon mount.
            rgb += glow_col * (exp(-(dist_w * dist_w) / 900.0) * 0.10 * pulse);

            let rx = delta.x * w_dir.x + delta.y * w_dir.y;
            let ry_raw = -delta.x * w_dir.y + delta.y * w_dir.x;
            let ry = select(ry_raw, -ry_raw, aim_left);
            if has_weapon_tex {
                let uv = (vec2f(rx, ry) + vec2f(48.0, 48.0)) / 96.0;
                if all(uv >= vec2f(0.0)) && all(uv < vec2f(1.0)) {
                    let r1 = 2.6 / 96.0;
                    let r2 = 5.4 / 96.0;
                    var aura = 0.0;
                    aura = max(aura, weapon_sample(uv + vec2f(r1, 0.0)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(-r1, 0.0)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(0.0, r1)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(0.0, -r1)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(r1 * 0.7, r1 * 0.7)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(-r1 * 0.7, r1 * 0.7)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(r1 * 0.7, -r1 * 0.7)).a);
                    aura = max(aura, weapon_sample(uv + vec2f(-r1 * 0.7, -r1 * 0.7)).a);
                    var aura_outer = 0.0;
                    aura_outer += weapon_sample(uv + vec2f(r2, 0.0)).a;
                    aura_outer += weapon_sample(uv + vec2f(-r2, 0.0)).a;
                    aura_outer += weapon_sample(uv + vec2f(0.0, r2)).a;
                    aura_outer += weapon_sample(uv + vec2f(0.0, -r2)).a;
                    aura_outer *= 0.25;
                    let wp = weapon_sample(uv);
                    let glow_strength = clamp(aura * 0.78 + aura_outer * 0.42, 0.0, 1.0) * pulse * (1.0 - wp.a * 0.75);
                    rgb += glow_col * (glow_strength * 0.85);
                    rgb = wp.rgb + rgb * (1.0 - wp.a);
                }
            } else {
                // Fallback procedural pistol silhouette when SWF sprite is absent.
                let barrel = abs(rx - 8.0) < 10.0 && abs(ry + 1.5) < 2.8;
                let grip = abs(rx + 1.0) < 3.0 && ry > -1.0 && ry < 8.0;
                if barrel || grip {
                    rgb = vec3f(0.24, 0.27, 0.30);
                }
            }
        }
    }

    // Bullets / tracers.
    let b_off = base_off + 1u + 8u * 8u;
    let bullet_count = data[b_off];
    for (var i = 0u; i < bullet_count; i++) {
        let k = b_off + 1u + i * 5u;
        let a = bitcast<vec2f>(vec2u(data[k + 2u], data[k + 3u]));
        let b = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let ab = b - a;
        let ab_len = max(dot(ab, ab), 0.001);
        let t = clamp(dot(p - a, ab) / ab_len, 0.0, 1.0);
        let dist = length(p - (a + ab * t));
        if bitcast<f32>(data[k+4u])<0.0 {
            rgb+=vec3f(0.3,0.82,1.0)*(exp(-dist*0.24)+exp(-length(p-b)*0.12));
        }else if dist < 12.0 && ab_len > 0.01 {
            // visualBullet in fixture slot 50. Stretch only along the flight axis.
            let axis = ab * inverseSqrt(ab_len);
            let local = vec2f(dot(p-b, ab) * 100.0 / ab_len, dot(p-b, vec2f(-axis.y, axis.x)));
            if local.x >= -100.0 && local.x < 10.0 && abs(local.y) < 6.0 {
                let texel = textureSampleLevel(checkpoint_tex, bilinear, (vec2f(234.,900.)+local)/fixture_size, 0.);
                rgb = texel.rgb + rgb * (1.0-texel.a);
            }
        }
    }

    // Muzzle flashes, hit sparks/blood, wall dust, and muzzle smoke puffs.
    let fx_off = b_off + 1u + 16u * 5u;
    let fx_count = data[fx_off];
    for (var i = 0u; i < fx_count; i++) {
        let k = fx_off + 1u + i * 4u;
        let fp = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let radius = max(bitcast<f32>(data[k + 2u]), 1.0);
        let raw = bitcast<f32>(data[k + 3u]);
        let kind = u32(floor(max(raw, 0.0) * 0.5));
        let alpha = clamp(raw - f32(kind) * 2.0, 0.0, 1.0);
        let dist = length(p - fp);
        if dist < radius * 2.2 {
            let glow = exp(-(dist * dist) / (radius * radius * 0.45)) * alpha;
            if kind == 0u {
                // Muzzle flash: white-hot core + warm golden halo.
                rgb += vec3f(1.0, 0.84, 0.38) * glow * 1.15;
                if dist < radius * 0.42 {
                    rgb += vec3f(0.85, 0.90, 0.72) * (1.0 - dist / (radius * 0.42)) * alpha;
                }
            } else if kind == 1u {
                // Enemy hit burst: crimson spark/blood spray.
                rgb += vec3f(0.95, 0.16, 0.12) * glow * 0.95;
                if dist < radius * 0.36 {
                    rgb += vec3f(1.0, 0.65, 0.30) * (1.0 - dist / (radius * 0.36)) * alpha * 0.8;
                }
            } else if kind == 2u {
                // Wall impact dust + amber spark core.
                rgb = mix(rgb, vec3f(0.68, 0.66, 0.60), clamp(glow * 0.58, 0.0, 0.68));
                if dist < radius * 0.32 {
                    rgb += vec3f(1.0, 0.78, 0.36) * (1.0 - dist / (radius * 0.32)) * alpha;
                }
            } else {
                // Muzzle smoke puff drifting away.
                rgb = mix(rgb, vec3f(0.76, 0.80, 0.78), clamp(glow * 0.42, 0.0, 0.46));
            }
        }
    }

    // Physical particles: brass shell casings, blood droplets, stone/brick chips.
    let part_count = data[p_off];
    for (var i = 0u; i < part_count; i++) {
        let k = p_off + 1u + i * 5u;
        let pp = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let d = p - pp;
        if abs(d.x) > 28.0 || abs(d.y) > 28.0 {
            continue;
        }
        let ang = bitcast<f32>(data[k + 2u]);
        let fade = bitcast<f32>(data[k + 3u]);
        let particle_info = data[k + 4u];
        let kind = particle_info & 255u;
        if kind == 4u {
            let frame = (particle_info >> 8u) & 255u;
            if abs(d.x) < 21.5 {
                let origin = vec2f(974., 32. + f32(frame - 6u) * 64.);
                let star = textureSampleLevel(checkpoint_tex, bilinear, (origin + d) / fixture_size, 0.);
                rgb += (vec3f(1.) - rgb) * star.rgb;
            }
            continue;
        }
        let cs = cos(ang);
        let sn = sin(ang);
        let rx = d.x * cs + d.y * sn;
        let ry = -d.x * sn + d.y * cs;
        if kind == 0u {
            // Spinning metallic brass shell casing.
            if abs(rx) < 3.0 && abs(ry) < 1.25 {
                let shade = select(vec3f(0.86, 0.68, 0.24), vec3f(1.0, 0.90, 0.48), ry < -0.2);
                rgb = mix(rgb, shade, fade);
            }
        } else if kind == 1u {
            // Glossy crimson blood droplet.
            if (rx * rx) / 11.0 + (ry * ry) / 3.2 < 1.0 {
                rgb = mix(rgb, vec3f(0.76, 0.08, 0.08), fade);
            }
        } else if kind == 5u || kind == 6u {
            let tint = select(vec3f(1.0,0.43,0.07),vec3f(0.13,1.0,0.43),kind == 6u);
            let intensity = exp(-0.3 * dot(d,d)) * fade;
            rgb += (vec3f(1.0) - rgb) * tint * intensity;
        } else if kind == 3u {
            // iskr_bul: 3x3 spark with screen blending.
            let intensity = clamp(1.7 - length(d), 0.0, 1.0) * fade;
            rgb += (vec3f(1.0) - rgb) * vec3f(1.0, 0.8, 0.42) * intensity;
        } else if kind == 2u {
            let slot = (particle_info >> 8u) & 255u;
            let scale = f32(particle_info >> 16u) / 255.0;
            let local = vec2f(rx, ry) / scale;
            if all(abs(local) < vec2f(23.5, 26.5)) {
                let origin = vec2f(424.0, 883.0) + vec2f(f32(slot % 11u), f32(slot / 11u)) * vec2f(48.,54.);
                let chip = textureSampleLevel(checkpoint_tex, bilinear, (origin + local) / fixture_size, 0.) * fade;
                let lit = min(chip.rgb * u.debris_tint.rgb, vec3f(chip.a));
                if slot == 30u {
                    rgb += (vec3f(1.) - rgb) * lit;
                } else {
                    rgb = lit + rgb * (1. - chip.a);
                }
            }
        }
    }

    // Floating damage numbers (crisp 3x5 bitmap digits with dark outline).
    let num_count = data[n_off];
    for (var i = 0u; i < num_count; i++) {
        let k = n_off + 1u + i * 4u;
        let np = bitcast<vec2f>(vec2u(data[k], data[k + 1u]));
        let alpha = bitcast<f32>(data[k + 2u]);
        let packed = data[k + 3u];
        let val = packed & 0xffffu;
        let is_kill = (packed & (1u << 16u)) != 0u;

        var digits = 1u;
        if val >= 1000u {
            digits = 4u;
        } else if val >= 100u {
            digits = 3u;
        } else if val >= 10u {
            digits = 2u;
        }
        let scale = select(2.3, 2.8, is_kill);
        let total_w = f32(digits * 4u - 1u) * scale;
        let local = p - (np - vec2f(total_w * 0.5, 2.5 * scale));
        if local.x < -scale || local.x >= total_w + scale || local.y < -scale || local.y >= 6.0 * scale {
            continue;
        }
        let gx = i32(floor(local.x / scale));
        let gy = i32(floor(local.y / scale));
        let cell_idx = gx / 4;
        let dx = gx - cell_idx * 4;
        var hit_fg = false;
        if gx >= 0 && gy >= 0 && gy < 5 && cell_idx < i32(digits) && dx < 3 {
            var tmp = val;
            let shift = i32(digits) - 1 - cell_idx;
            for (var s = 0; s < 4; s++) {
                if s < shift {
                    tmp /= 10u;
                }
            }
            hit_fg = dmg_digit_bit(tmp % 10u, dx, gy);
        }
        if hit_fg {
            let col = select(vec3f(1.0, 0.88, 0.36), vec3f(1.0, 0.24, 0.18), is_kill);
            rgb = mix(rgb, col, clamp(alpha * 1.4, 0.0, 1.0));
        } else {
            // 1-pixel dark shadow/outline for readability over bright explosions.
            var hit_bg = false;
            for (var oy = -1; oy <= 1; oy++) {
                for (var ox = -1; ox <= 1; ox++) {
                    if ox == 0 && oy == 0 {
                        continue;
                    }
                    let nx = i32(floor((local.x + f32(ox) * 1.1) / scale));
                    let ny = i32(floor((local.y + f32(oy) * 1.1) / scale));
                    let nc = nx / 4;
                    let ndx = nx - nc * 4;
                    if nx >= 0 && ny >= 0 && ny < 5 && nc < i32(digits) && ndx < 3 {
                        var tmp = val;
                        let shift = i32(digits) - 1 - nc;
                        for (var s = 0; s < 4; s++) {
                            if s < shift {
                                tmp /= 10u;
                            }
                        }
                        if dmg_digit_bit(tmp % 10u, ndx, ny) {
                            hit_bg = true;
                        }
                    }
                }
            }
            if hit_bg {
                rgb = mix(rgb, vec3f(0.05, 0.04, 0.04), clamp(alpha * 1.1, 0.0, 0.85));
            }
        }
    }

    // Aiming crosshair.
    let ch_off = fx_off + 1u + 16u * 4u;
    if bitcast<f32>(data[ch_off + 2u]) > 0.5 {
        let aim = bitcast<vec2f>(vec2u(data[ch_off], data[ch_off + 1u]));
        let cd = bitcast<f32>(data[ch_off + 3u]);
        let gap = 5.0 + cd * 6.0;
        let d = abs(p - aim);
        let h_bar = d.y < 1.3 && d.x > gap && d.x < gap + 8.0;
        let v_bar = d.x < 1.3 && d.y > gap && d.y < gap + 8.0;
        let dot_c = length(p - aim) < 1.7;
        if h_bar || v_bar || dot_c {
            rgb = select(vec3f(0.45, 1.0, 0.82), amber, cd > 0.25);
        }
    }
    return rgb;
}

fn play_view(pos:vec2f) -> vec3f {
    if u.pip_open.x==2.0 {
        let dims=vec2f(textureDimensions(pip));
        let fit=min(u.viewport.x/dims.x,u.viewport.y/dims.y);
        let uv=(pos-0.5*u.viewport)/(dims*fit)+0.5;
        if any(uv<vec2f(0.0)) || any(uv>=vec2f(1.0)){return vec3f(0.0);}
        return textureSampleLevel(pip,bilinear,uv,0.0).rgb;
    }
    let world=pos/u.camera.z+u.camera.xy;
    var color=night;
    if all(world>=vec2f(0.0)) && all(world<vec2f(1920.0,1000.0)){
        color=scene(world);
        let radial=pos/u.viewport-0.5;
        color*=1.0-0.22*dot(radial,radial);
    }
    let scale=min(u.viewport.x/1280.0,u.viewport.y/800.0);
    let ui=(pos-0.5*u.viewport)/scale;
    if u.pip_open.x>0.0 {
        let dims=vec2f(textureDimensions(pip));
        let fit=min(u.viewport.x/dims.x,u.viewport.y/dims.y);
        let uv=(pos-0.5*u.viewport)/(dims*fit)+0.5;
        color*=0.3;
        if all(uv>=vec2f(0.0)) && all(uv<vec2f(1.0)){
            let px=textureSampleLevel(pip,bilinear,uv,0.0);
            color=px.rgb+color*(1.0-px.a);
        }
        return color;
    }
    let red=vec3f(0.94,0.19,0.12);
    if u.pip_open.y<=0.0 {
        let glyph=floor(ui/4.0+vec2f(60.0,3.5));
        if all(glyph>=vec2f(0.0)) && glyph.x<120.0 && glyph.y<7.0 {
            if (data[panel_offset+1u+u32(glyph.x)] & (1u<<u32(glyph.y)))!=0u {
                return select(red,paper,glyph.x>=60.0);
            }
        }
        return color*0.28;
    }
    let edge=abs(pos/u.viewport-0.5);
    color=mix(color,red,u.pip_open.w*(0.08+0.52*smoothstep(0.25,0.5,max(edge.x,edge.y))));
    let dims=vec2f(textureDimensions(pip));
    let fit=min(u.viewport.x/dims.x,u.viewport.y/dims.y);
    let uv=(pos-0.5*u.viewport)/(dims*fit)+0.5;
    if all(uv>=vec2f(0.0)) && all(uv<vec2f(1.0)){
        let px=textureSampleLevel(pip,bilinear,uv,0.0);
        color=px.rgb+color*(1.0-px.a);
    }

    if u.paused>0.0 {
        color*=0.43;
        if text_pixel(ui+vec2f(70.0,65.0),4u,4.0){color=paper;}
        if text_pixel(ui+vec2f(150.0,10.0),1u,2.0){color=mint;}
        if text_pixel(ui+vec2f(365.0,-32.0),2u,2.0){color=paper;}
        if text_pixel(ui+vec2f(145.0,-68.0),5u,2.0){color=amber;}
    }
    return color;
}

@fragment fn fragment(@builtin(position) pos:vec4f) -> @location(0) vec4f {
    if u.options.x>0.0 || u.pip_open.x>0.0 {
        var rgb=play_view(pos.xy);
        if u.srgb>0.0 {rgb=pow(rgb,vec3f(2.2));}
        return vec4f(rgb,1.0);
    }
    let scale = min(u.viewport.x/1280.0,u.viewport.y/800.0);
    let p = (pos.xy - u.viewport*0.5)/scale + vec2f(640.0,400.0);
    let m = p-vec2f(64.0,100.0);
    var col = night;
    let border = abs(m-vec2f(576.0,300.0))-vec2f(576.0,300.0);
    if all(border<vec2f(2.0)) {col=vec3f(0.22,0.38,0.4);}
    if all(m>=vec2f(0.0)) && all(m<vec2f(1152.0,600.0)) {col=room_objects(m/0.6,map_color(m),true);}
    let deck=m/0.6-u.platform.xy;
    if u.platform.w>0.0 && all(deck>=vec2f(0.0)) && deck.x<u.platform.z && deck.y<10.0 {col=amber;}
    if all(border>vec2f(-12.0)) && all(border<vec2f(3.0)) && any(border>=vec2f(0.0)) {col=mint;}
    if text_pixel(p-vec2f(64.0,40.0),0u,4.0) {col=paper;}
    if text_pixel(p-vec2f(268.0,50.0),1u,2.0) {col=mint;}
    if text_pixel(p-vec2f(64.0,740.0),2u,2.0) {col=paper;}
    if text_pixel(p-vec2f(1072.0,48.0),select(3u,4u,u.paused>0.0),2.0) {
        col=select(mint,amber,u.paused>0.0);
    }
    if text_pixel(p-vec2f(884.0,740.0),5u,2.0) {col=amber;}
    if u.srgb>0.0 {col=pow(col,vec3f(2.2));}
    return vec4f(col,1.0);
}
