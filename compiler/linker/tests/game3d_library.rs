//! End-to-end native ELF64 verification for CXW's `std.game3d` 3D Game Engine library.
//! Compiles and executes real static x86-64 binaries (zero libc, zero Rust runtime, zero Python)
//! covering all 20 modules in `std/game3d/`.

use cxw_backend::{emit_assembly, TargetTriple};
use cxw_diagnostics::{DiagnosticBag, SourceMap};
use cxw_effects::check_effects;
use cxw_ir::{lower_to_ir, validate_ir};
use cxw_linker::{link_artifact, BuildProfile, EmitKind, LinkConfig};
use cxw_memory::analyze_memory;
use cxw_optimizer::optimize_module;
use cxw_parser::parse_source;
use cxw_resolver::{resolve_modules, ModuleInput};
use cxw_types::check_types;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn load_game3d_files() -> Vec<(String, String)> {
    let root = repo_root();
    let rels = [
        "std/collections/byte_buf.cxw",
        "std/game3d/math3d.cxw",
        "std/game3d/camera.cxw",
        "std/game3d/mesh.cxw",
        "std/game3d/texture.cxw",
        "std/game3d/material.cxw",
        "std/game3d/lighting.cxw",
        "std/game3d/culling.cxw",
        "std/game3d/spatial.cxw",
        "std/game3d/lod.cxw",
        "std/game3d/streaming.cxw",
        "std/game3d/ecs.cxw",
        "std/game3d/physics.cxw",
        "std/game3d/animation.cxw",
        "std/game3d/humanoid.cxw",
        "std/game3d/vehicle_bike.cxw",
        "std/game3d/ui.cxw",
        "std/game3d/audio.cxw",
        "std/game3d/mobile_target.cxw",
        "std/game3d/web3d.cxw",
        "std/game3d/pipeline.cxw",
        "std/game3d/shadows.cxw",
        "std/game3d/environment.cxw",
        "std/game3d/terrain.cxw",
        "std/game3d/foliage.cxw",
        "std/game3d/ibl.cxw",
        "std/game3d/ssao.cxw",
        "std/game3d/postfx.cxw",
        "std/game3d/raytracer.cxw",
        "std/game3d/shader_gen.cxw",
        "std/game3d/real_physics.cxw",
        "std/game3d/asset_loader.cxw",
        "std/game3d/virtual_world.cxw",
        "std/game3d/shapes_pixel.cxw",
        "std/wasm/wasm.cxw",
        "std/core/core.cxw",
        "std/io/io.cxw",
        "std/ai/ai.cxw",
        "std/gpu/gpu.cxw",
        "std/net/net.cxw",
        "std/os/os.cxw",
        "std/data/data.cxw",
        "std/concurrency/concurrency.cxw",
        "std/graphics/graphics.cxw",
    ];
    rels.iter()
        .map(|r| {
            let text = fs::read_to_string(root.join(r))
                .unwrap_or_else(|e| panic!("failed to read {}: {}", r, e));
            ((*r).to_string(), text)
        })
        .collect()
}

fn compile_and_run_game3d(name: &str, extra_name: &str, extra_src: &str) -> (i32, String) {
    let out_dir = std::env::temp_dir().join(format!("cxw_g3d_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let mut files = load_game3d_files();
    files.push((extra_name.to_string(), extra_src.to_string()));

    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let mut inputs = Vec::new();
    for (fname, text) in &files {
        let id = sm.add(fname.as_str(), text.as_str());
        let parsed = parse_source(id, text);
        diags.extend(parsed.diagnostics);
        inputs.push(ModuleInput {
            fallback_name: fname.clone(),
            program: parsed.program,
        });
    }
    let resolved = resolve_modules(inputs);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let memory = analyze_memory(&resolved, &types);
    diags.extend(memory.diagnostics);
    assert!(
        !diags.has_errors(),
        "game3d compile errors:\n{}",
        diags.render_all_human(&sm)
    );

    let mut ir = lower_to_ir(&resolved, &types);
    let vdiags = validate_ir(&ir);
    assert!(!vdiags.has_errors(), "IR validation failed: {:?}", vdiags.items());
    optimize_module(&mut ir);
    let cg = emit_assembly(&ir, TargetTriple::LinuxX86_64, false);
    assert!(!cg.diagnostics.has_errors(), "codegen errors: {:?}", cg.diagnostics.items());

    let bin = out_dir.join(name);
    let link = link_artifact(&LinkConfig {
        target: TargetTriple::LinuxX86_64,
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: bin.clone(),
        work_dir: out_dir.join("work"),
        runtime_dir: repo_root().join("runtime"),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    assert!(!link.diagnostics.has_errors(), "link failed: {:?}", link.diagnostics.items());

    let out = Command::new(&bin).output().expect("run binary");
    let _ = fs::remove_dir_all(&out_dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn game3d_math_pbr_culling_streaming_mobile_and_web_verify_natively() {
    let driver = r#"
unit tests.game3d_verify

use std.collections.byte_buf
use std.game3d.math3d
use std.game3d.camera
use std.game3d.mesh
use std.game3d.texture
use std.game3d.material
use std.game3d.lighting
use std.game3d.culling
use std.game3d.spatial
use std.game3d.lod
use std.game3d.streaming
use std.game3d.ecs
use std.game3d.physics
use std.game3d.animation
use std.game3d.humanoid
use std.game3d.vehicle_bike
use std.game3d.ui
use std.game3d.audio
use std.game3d.mobile_target
use std.game3d.web3d
use std.game3d.pipeline
use std.game3d.shadows
use std.game3d.environment
use std.game3d.terrain
use std.game3d.foliage
use std.game3d.ibl
use std.game3d.ssao
use std.game3d.postfx
use std.game3d.raytracer
use std.game3d.shader_gen
use std.game3d.real_physics
use std.game3d.asset_loader
use std.game3d.virtual_world
use std.game3d.shapes_pixel
use std.wasm.wasm
use std.core
use std.io
use std.ai
use std.gpu
use std.net
use std.os
use std.data
use std.concurrency
use std.graphics

op main() -> i32
    var fails: i32 = 0

    -- 1. Pure SSE2 + polynomial math accuracy
    bind s: f64 = math3d.sin_f64(math3d.half_pi())
    bind c: f64 = math3d.cos_f64(0.0)
    bind sq: f64 = math3d.sqrt_f64(144.0)
    bind e1: f64 = math3d.exp_f64(1.0)
    bind l_e: f64 = math3d.ln_f64(e1)
    bind p_val: f64 = math3d.pow_f64(2.0, 10.0)
    when math3d.abs_f64(s - 1.0) > 0.0001 or math3d.abs_f64(c - 1.0) > 0.0001 or math3d.abs_f64(sq - 12.0) > 0.0001 or math3d.abs_f64(l_e - 1.0) > 0.001 or math3d.abs_f64(p_val - 1024.0) > 0.5
        println_text("FAIL math3d")
        fails += 1

    -- 2. Quaternion rotation (90 deg around +Y maps +X to -Z)
    bind q: i64 = math3d.quat_identity()
    math3d.quat_set_axis_angle(q, 0.0, 1.0, 0.0, math3d.half_pi())
    bind vx: i64 = math3d.vec3_new(1.0, 0.0, 0.0)
    bind vo: i64 = math3d.vec3_zero()
    math3d.quat_rotate_vec3_into(vo, q, vx)
    when math3d.abs_f64(math3d.vec3_x(vo)) > 0.001 or math3d.abs_f64(math3d.vec3_z(vo) + 1.0) > 0.001
        println_text("FAIL quat_rotate")
        fails += 1
    math3d.quat_free(q)
    math3d.vec3_free(vx)
    math3d.vec3_free(vo)

    -- 3. Procedural mesh + normal recomputation + OBJ export
    bind m: i64 = mesh.mesh_new(64, 128)
    mesh.mesh_add_ramp(m, 0.0, 0.0, 0.0, 4.0, 2.0, 6.0)
    mesh.mesh_recompute_normals(m)
    bind obj: i64 = mesh.mesh_export_obj(m, "Ramp")
    when mesh.mesh_tri_count(m) != 6 or byte_buf.sbuf_len(obj) < 80
        println_text("FAIL mesh")
        fails += 1
    byte_buf.sbuf_free(obj)
    mesh.mesh_free(m)

    -- 4. Cook-Torrance PBR energy + SSS skin + ACES + sRGB
    bind skin: i64 = material.preset_human_skin(0.78, 0.56, 0.40)
    bind nrm: i64 = math3d.vec3_new(0.0, 0.0, 1.0)
    bind view: i64 = math3d.vec3_new(0.0, 0.0, 1.0)
    bind lgt: i64 = math3d.vec3_new(0.0, 0.0, 1.0)
    bind out_rgb: i64 = math3d.vec3_zero()
    lighting.eval_pbr_directional(skin, nrm, view, lgt, 3.0, out_rgb)
    bind tm: f64 = lighting.tonemap_aces_channel(math3d.vec3_x(out_rgb))
    when tm <= 0.1 or tm > 1.0
        println_text("FAIL pbr")
        fails += 1
    material.mat_free(skin)
    math3d.vec3_free(nrm)
    math3d.vec3_free(view)
    math3d.vec3_free(lgt)
    math3d.vec3_free(out_rgb)

    -- 5. Frustum + Hi-Z occlusion culling
    bind cam: i64 = camera.cam_new(60.0, 1.6, 0.5, 100.0)
    camera.cam_set_pos(cam, 0.0, 1.0, 0.0)
    camera.cam_set_target(cam, 0.0, 1.0, 10.0)
    camera.cam_update_matrices(cam)
    bind f_in: bool = culling.frustum_test_sphere(camera.cam_frustum(cam), 0.0, 1.0, 15.0, 1.0)
    bind f_out: bool = culling.frustum_test_sphere(camera.cam_frustum(cam), 0.0, 1.0, -20.0, 1.0)
    bind occ: i64 = culling.occ_new(16, 16)
    culling.occ_write_rect(occ, 0.2, 0.2, 0.8, 0.8, 0.2)
    bind is_hid: bool = culling.occ_is_rect_occluded(occ, 0.4, 0.4, 0.6, 0.6, 0.5)
    bind is_vis: bool = culling.occ_is_rect_occluded(occ, 0.4, 0.4, 0.6, 0.6, 0.1)
    when !f_in or f_out or !is_hid or is_vis
        println_text("FAIL culling")
        fails += 1
    culling.occ_free(occ)
    camera.cam_free(cam)

    -- 6. Spatial hash grid + Ray-AABB slab
    bind sg: i64 = spatial.sgrid_new(10.0, 32, 64)
    spatial.sgrid_insert(sg, 1, 2.0, 2.0)
    spatial.sgrid_insert(sg, 2, 11.0, 3.0)
    spatial.sgrid_insert(sg, 3, 200.0, 200.0)
    when spatial.sgrid_query_nearby_count(sg, 1.0, 1.0, 1) != 2
        println_text("FAIL spatial_grid")
        fails += 1
    spatial.sgrid_free(sg)

    -- 7. Streaming lookahead & object pool reuse
    bind st_ahead: i64 = streaming.chunk_eval_state(40.0, 0.0, 0.0, 0.0, 30.0, 0.0, 25.0, 50.0)
    bind pool: i64 = streaming.pool_new(8)
    bind slot0: i64 = streaming.pool_acquire(pool)
    bind slot1: i64 = streaming.pool_acquire(pool)
    streaming.pool_release(pool, slot0)
    bind slot2: i64 = streaming.pool_acquire(pool)
    when st_ahead != streaming.CHUNK_ACTIVE or slot2 != slot0 or streaming.pool_active_count(pool) != 2
        println_text("FAIL streaming_pool")
        fails += 1
    streaming.pool_free(pool)

    -- 8. Mobile thermal governor & ASTC selection
    bind mob: i64 = mobile_target.mobile_profile_new(mobile_target.PLATFORM_IOS_METAL, 6)
    mobile_target.mobile_governor_update(mob, 24.0, 2)
    when mobile_target.mobile_drs_scale(mob) >= 1.0 or mobile_target.mobile_pick_tex_format(mobile_target.PLATFORM_IOS_METAL, true) != texture.TEX_FMT_ASTC_4X4
        println_text("FAIL mobile_target")
        fails += 1
    mobile_target.mobile_profile_free(mob)

    -- 9. Web3D binary delta round-trip (only moved entity encoded!)
    bind p_old: i64 = math3d.fbuf_new(30)
    bind p_new: i64 = math3d.fbuf_new(30)
    bind p_dec: i64 = math3d.fbuf_new(30)
    rt_store_f64(p_new, 6, 12.34)
    rt_store_f64(p_new, 7, 1.50)
    rt_store_f64(p_new, 8, -45.67)
    bind pkt: i64 = web3d.encode_delta_packet(10, p_old, p_new, 0.01)
    bind applied: i64 = web3d.decode_delta_packet(pkt, p_dec)
    when applied != 1 or byte_buf.sbuf_len(pkt) != 10 or math3d.abs_f64(rt_load_f64(p_dec, 6) - 12.34) > 0.02 or math3d.abs_f64(rt_load_f64(p_dec, 8) + 45.67) > 0.02
        println_text("FAIL web3d_delta")
        fails += 1
    byte_buf.sbuf_free(pkt)
    math3d.fbuf_free(p_old)
    math3d.fbuf_free(p_new)
    math3d.fbuf_free(p_dec)

    -- 10. UI multi-touch hit-test & Audio Doppler
    bind hud: i64 = ui.ui_new(2400.0, 1080.0, 16)
    ui.ui_build_mobile_vehicle_hud(hud, 0.0, 0.0, 0.0, 0.0)
    bind hit: i64 = ui.ui_hit_test(hud, 2320.0, 960.0)
    bind dop: f64 = audio.doppler_pitch(30.0, 0.0)
    when hit != 201 or dop <= 1.05
        println_text("FAIL ui_audio")
        fails += 1
    ui.ui_free(hud)

    -- 11. Physics fixed timestep & ground bounce
    bind acc: i64 = math3d.fbuf_new(1)
    bind ticks: i64 = physics.fixed_step_ticks(acc, 0.05, 0.0166667, 4)
    when ticks != 3
        println_text("FAIL physics_ticks")
        fails += 1
    math3d.fbuf_free(acc)

    -- 12. ECS dirty-flag transform propagation
    bind w: i64 = ecs.ecs_new(32)
    bind parent: i64 = ecs.ecs_spawn(w, ecs.CMP_MESH, 10.0, 0.0, 5.0, 1.0)
    bind child: i64 = ecs.ecs_spawn(w, ecs.CMP_MESH, 0.0, 2.0, 0.0, 0.5)
    ecs.ecs_set_parent(w, child, parent)
    ecs.ecs_propagate_transforms(w)
    when math3d.abs_f64(ecs.ecs_get_world_x(w, child) - 10.0) > 0.001 or math3d.abs_f64(ecs.ecs_get_world_y(w, child) - 2.0) > 0.001
        println_text("FAIL ecs")
        fails += 1
    ecs.ecs_free(w)

    -- 13. Texture procedural gen + LOD hysteresis
    bind tx: i64 = texture.tex_gen_human_skin(16, 199, 143, 102, 7)
    bind mip: i64 = texture.tex_gen_mipmap_half(tx)
    bind l_near: i64 = lod.select_lod(2.0, 5.0, math3d.deg_to_rad(60.0), 1.0)
    bind l_far: i64 = lod.select_lod(2.0, 180.0, math3d.deg_to_rad(60.0), 1.0)
    when texture.tex_width(mip) != 8 or l_near != lod.LOD_0_HERO or l_far <= lod.LOD_1_MEDIUM
        println_text("FAIL tex_lod")
        fails += 1
    texture.tex_free(tx)
    texture.tex_free(mip)

    -- 14. Procedural humanoid, vehicle physics/model, two-bone IK, and unified pipeline
    bind h_char: i64 = humanoid.humanoid_build(1, 0.8, 0.4, 0.2, true)
    bind b_mod: i64 = vehicle_bike.bike_model_build(0.8, 0.1, 0.1)
    bind b_phys: i64 = vehicle_bike.bike_new(vehicle_bike.STYLE_SPORT)
    var fi: i64 = 0
    loop while fi < 20
        vehicle_bike.bike_step(b_phys, 1.0, 0.0, 0.1, 0.5, false, 0.0166667)
        fi += 1
    bind ik_buf: i64 = math3d.fbuf_new(2)
    bind ik_ok: bool = animation.solve_two_bone_ik(0.30, 0.28, 0.44, ik_buf)
    bind pw: i64 = ecs.ecs_new(32)
    bind pe0: i64 = ecs.ecs_spawn(pw, ecs.CMP_MESH, 0.0, 1.0, 15.0, 1.5)
    bind pe1: i64 = ecs.ecs_spawn(pw, ecs.CMP_MESH, 0.0, 1.0, -30.0, 1.5)
    ecs.ecs_set_mesh_mat(pw, pe0, 1, 1)
    ecs.ecs_set_mesh_mat(pw, pe1, 1, 1)
    bind pcam: i64 = camera.cam_new(60.0, 1.6, 0.5, 120.0)
    camera.cam_set_pos(pcam, 0.0, 1.0, 0.0)
    camera.cam_set_target(pcam, 0.0, 1.0, 10.0)
    camera.cam_update_matrices(pcam)
    bind pmob: i64 = mobile_target.mobile_profile_new(mobile_target.PLATFORM_ANDROID_VULKAN, 6)
    bind pbq: i64 = lod.batch_queue_new(32)
    bind pstats: i64 = culling.vis_stats_new()
    bind pbatches: i64 = pipeline.pipeline_run_render_pass(pw, pcam, 0, pmob, pbq, pstats)
    when humanoid.humanoid_total_tris(h_char) < 100 or vehicle_bike.bike_model_total_tris(b_mod) < 100 or vehicle_bike.bike_speed_kmh(b_phys) <= 10.0 or !ik_ok or pbatches != 1 or culling.vis_stats_cull_pct(pstats) != 50
        println_text("FAIL humanoid_vehicle_pipeline")
        fails += 1
    culling.vis_stats_free(pstats)
    lod.batch_queue_free(pbq)
    mobile_target.mobile_profile_free(pmob)
    camera.cam_free(pcam)
    ecs.ecs_free(pw)
    math3d.fbuf_free(ik_buf)
    vehicle_bike.bike_free(b_phys)
    vehicle_bike.bike_model_free(b_mod)
    humanoid.humanoid_free(h_char)

    -- 15. AAA visual upgrades: PCF shadows, volumetric clouds, terrain splatting, branching/palm foliage & new textures
    bind sm: i64 = shadows.shadow_new(64, 15.0, 40.0)
    shadows.shadow_setup_light(sm, 0.5, 0.7, 0.5, 0.0, 0.0, 0.0)
    shadows.shadow_splat_sphere(sm, 0.0, 2.0, 0.0, 1.4)
    bind sh_in: f64 = shadows.shadow_sample_pcf(sm, -1.4, 0.0, -1.4, 0.8)
    bind sh_out: f64 = shadows.shadow_sample_pcf(sm, 8.0, 0.0, 8.0, 0.8)
    shadows.shadow_free(sm)
    bind sky_rgb: i64 = math3d.vec3_zero()
    environment.env_eval_sky_clouds(0.2, 0.35, -0.9, 0.3, 0.25, -0.9, 0.85, sky_rgb)
    bind sky_r: f64 = math3d.vec3_x(sky_rgb)
    bind gr_s: f64 = environment.env_god_ray_scatter(0.95, 25.0, 0.9)
    math3d.vec3_free(sky_rgb)
    bind tw_buf: i64 = math3d.vec3_zero()
    terrain.terrain_splat_weights(0.0, -10.0, 0.98, 2.5, tw_buf)
    bind path_w: f64 = math3d.vec3_y(tw_buf)
    math3d.vec3_free(tw_buf)
    bind tr_m: i64 = mesh.mesh_new(128, 256)
    bind lf_m: i64 = mesh.mesh_new(256, 512)
    foliage.foliage_add_broadleaf_tree(tr_m, lf_m, 0.0, 0.0, 0.0, 1.0, 7)
    foliage.foliage_add_palm_tree(tr_m, lf_m, 5.0, 0.0, 0.0, 6.0, 13)
    foliage.foliage_add_grass_tuft(lf_m, 1.0, 0.0, 1.0, 0.45, 0.2, 3)
    mesh.mesh_add_rock_cliff(tr_m, -6.0, 2.0, -10.0, 3.0, 4.0, 3.0, 5)
    mesh.mesh_add_stone_slab(tr_m, 0.0, 0.05, 2.0, 2.0, 0.2, 1.6)
    bind tr_tris: i64 = mesh.mesh_tri_count(tr_m)
    bind lf_tris: i64 = mesh.mesh_tri_count(lf_m)
    mesh.mesh_free(tr_m)
    mesh.mesh_free(lf_m)
    bind cob_t: i64 = texture.tex_gen_cobblestone(32, 9)
    bind leaf_t: i64 = texture.tex_gen_leaf_cluster(32, 19)
    bind grs_t: i64 = texture.tex_gen_lush_grass(32, 29)
    bind rk_t: i64 = texture.tex_gen_cliff_rock(32, 39)
    bind ok_tex: bool = texture.tex_width(cob_t) == 32 and texture.tex_width(leaf_t) == 32 and texture.tex_width(grs_t) == 32 and texture.tex_width(rk_t) == 32
    texture.tex_free(cob_t)
    texture.tex_free(leaf_t)
    texture.tex_free(grs_t)
    texture.tex_free(rk_t)
    when sh_in >= 0.99 or sh_out < 0.99 or sky_r <= 0.0 or gr_s <= 0.05 or path_w <= 0.5 or tr_tris < 100 or lf_tris < 100 or !ok_tex
        println_text("FAIL aaa_upgrades")
        fails += 1

    -- 16. Split-sum IBL, SSAO/Halton, EV100/TAA/AgX postfx, SDF raytracer, and GPU PBR shader gen
    bind sb_out: i64 = math3d.fbuf_new(2)
    ibl.ibl_env_brdf_approx(0.25, 0.85, sb_out)
    bind ms_gain: f64 = ibl.ibl_multiscatter_gain(0.9, rt_load_f64(sb_out, 0), rt_load_f64(sb_out, 1))
    math3d.fbuf_free(sb_out)
    bind jit: i64 = math3d.fbuf_new(2)
    postfx.taa_halton_jitter(3, jit)
    bind jx: f64 = rt_load_f64(jit, 0)
    math3d.fbuf_free(jit)
    bind ev_day: f64 = postfx.ev100_to_exposure(14.0)
    bind agx_m: f64 = postfx.tonemap_agx_channel(1.0)
    bind r_o: i64 = math3d.vec3_new(0.0, 0.0, 5.0)
    bind r_d: i64 = math3d.vec3_new(0.0, 0.0, -1.0)
    bind r_hit: f64 = raytracer.ray_sphere_hit(r_o, r_d, 0.0, 0.0, 0.0, 1.0, 0.01)
    math3d.vec3_free(r_o)
    math3d.vec3_free(r_d)
    bind smin_v: f64 = raytracer.sdf_smin(0.2, 0.25, 0.3)
    bind glsl_b: i64 = shader_gen.generate_pbr_shader(shader_gen.SHADER_GLSL_VULKAN)
    bind wgsl_b: i64 = shader_gen.generate_pbr_shader(shader_gen.SHADER_WGSL_WEBGPU)
    bind msl_b: i64 = shader_gen.generate_pbr_shader(shader_gen.SHADER_MSL_METAL)
    bind sh_ok: bool = byte_buf.sbuf_len(glsl_b) > 200 and byte_buf.sbuf_len(wgsl_b) > 100 and byte_buf.sbuf_len(msl_b) > 100
    byte_buf.sbuf_free(glsl_b)
    byte_buf.sbuf_free(wgsl_b)
    byte_buf.sbuf_free(msl_b)
    bind ao_g: f64 = ssao.contact_ao_ground(0.0, 0.0, 0.5, 0.7)
    when ms_gain < 1.0 or ev_day <= 0.0 or agx_m <= 0.2 or agx_m > 1.0 or math3d.abs_f64(r_hit - 4.0) > 0.01 or smin_v >= 0.2 or !sh_ok or ao_g >= 0.5 or jx < -0.5 or jx > 0.5
        println_text("FAIL ibl_ssao_postfx_ray_shader")
        fails += 1

    -- 17. Real-world physics phenomena, RK4, anti-penetration MTV, 2-bone IK & 9-f64 ABI call
    bind rho_0: f64 = real_physics.air_density_at_altitude(0.0)
    bind rho_hi: f64 = real_physics.air_density_at_altitude(5000.0)
    bind drag: f64 = real_physics.aero_drag_force(30.0, 0.55, 0.65, rho_0)
    bind dop_hi: f64 = real_physics.doppler_observed_freq(440.0, 343.0, 0.0, 30.0)
    bind mu_dry: f64 = real_physics.road_friction_coeff(0.0)
    bind mu_wet: f64 = real_physics.road_friction_coeff(1.0)
    bind hot_t: f64 = real_physics.brake_temp_step(450.0, 85000.0, 15.0, 1.0)
    bind fade: f64 = real_physics.brake_fade_factor(700.0)
    bind lean_45: f64 = real_physics.gyro_lean_angle_rad(math3d.sqrt_f64(9.80665 * 20.0), 20.0)
    bind lat_pk: f64 = real_physics.pacejka_lateral_force(0.12, 2000.0, 0.95)
    bind sp_xv: i64 = math3d.fbuf_new(2)
    rt_store_f64(sp_xv, 0, 1.0)
    rt_store_f64(sp_xv, 1, 0.0)
    var rki: i64 = 0
    loop while rki < 40
        real_physics.rk4_step_1d_spring(sp_xv, 20.0, 1.5, 2.0, 0.0, 0.025)
        rki += 1
    bind rk_x: f64 = rt_load_f64(sp_xv, 0)
    math3d.fbuf_free(sp_xv)
    bind cap_a: i64 = math3d.vec3_new(0.0, 0.0, 0.0)
    bind cap_b: i64 = math3d.vec3_new(0.0, 1.0, 0.0)
    bind sph_c: i64 = math3d.vec3_new(0.15, 0.5, 0.0)
    bind mtv_o: i64 = math3d.vec3_zero()
    bind pen_d: f64 = real_physics.capsule_vs_sphere_mtv(cap_a, cap_b, 0.15, sph_c, 0.15, mtv_o)
    bind mtv_x: f64 = rt_load_f64(mtv_o, 0)
    math3d.vec3_free(cap_a)
    math3d.vec3_free(cap_b)
    math3d.vec3_free(sph_c)
    math3d.vec3_free(mtv_o)
    bind b_pt: i64 = math3d.vec3_new(0.05, 0.88, 0.16)
    bind b_min: i64 = math3d.vec3_new(-0.17, 0.72, -0.10)
    bind b_max: i64 = math3d.vec3_new(0.17, 1.02, 0.44)
    bind pushed: bool = real_physics.push_point_outside_aabb(b_pt, 0.05, b_min, b_max)
    bind pushed_ok: bool = pushed and (rt_load_f64(b_pt, 0) >= 0.219 or rt_load_f64(b_pt, 1) >= 1.069)
    math3d.vec3_free(b_pt)
    math3d.vec3_free(b_min)
    math3d.vec3_free(b_max)
    -- Live 9-f64 ABI call verifying fixed SysV64 stack parameter passing!
    bind pose: i64 = math3d.fbuf_new(39)
    real_physics.solve_rider_sport_pose(0.79, -0.22, 0.17, 0.34, 0.99, 0.43, 0.20, 0.36, -0.14, pose)
    bind pelvis_gap: f64 = rt_load_f64(pose, 37)
    bind knee_clear: f64 = rt_load_f64(pose, 36)
    math3d.fbuf_free(pose)
    when rho_hi >= rho_0 or drag <= 100.0 or dop_hi <= 440.0 or mu_wet >= mu_dry or hot_t <= 450.0 or fade >= 1.0 or math3d.abs_f64(lean_45 - 0.7854) > 0.03 or lat_pk <= 500.0 or math3d.abs_f64(rk_x) >= 1.0 or math3d.abs_f64(pen_d - 0.15) > 0.01 or mtv_x <= 0.10 or !pushed_ok or pelvis_gap < 0.08 or knee_clear < 0.05
        println_text("FAIL real_physics_ik")
        fails += 1

    -- 18. Pure-CXW Wavefront .OBJ import round-trip & std.wasm linear-memory / RGBA helpers
    bind src_m: i64 = mesh.mesh_new(32, 64)
    mesh.mesh_add_box(src_m, 0.0, 1.0, 0.0, 2.0, 2.0, 2.0)
    bind obj_buf: i64 = mesh.mesh_export_obj(src_m, "Hero")
    bind obj_data: i64 = byte_buf.sbuf_ptr(obj_buf)
    bind obj_len: i64 = byte_buf.sbuf_len(obj_buf)
    bind imp_m: i64 = asset_loader.obj_parse_mesh(obj_data, obj_len, 64, 128)
    bind imp_tris: i64 = mesh.mesh_tri_count(imp_m)
    mesh.mesh_free(imp_m)
    byte_buf.sbuf_free(obj_buf)
    mesh.mesh_free(src_m)
    bind ts: i64 = asset_loader.pbr_texset_new(10, 20, 30, 0, 0)
    bind ts_cnt: i64 = asset_loader.pbr_texset_bound_count(ts)
    asset_loader.pbr_texset_free(ts)
    bind hdr: i64 = rt_heap_alloc(24)
    wasm.bump_init(hdr, 4096, 1024)
    bind p1: i64 = wasm.bump_alloc(hdr, 12, 8)
    bind p2: i64 = wasm.bump_alloc(hdr, 16, 8)
    rt_heap_free(hdr)
    bind px_u: i64 = wasm.pack_rgba_u32(255, 0, 128, 255)
    when imp_tris != 12 or ts_cnt != 3 or p1 != 4096 or p2 != 4112 or wasm.bytes_to_pages(70000) != 2 or px_u == 0
        println_text("FAIL asset_loader_wasm")
        fails += 1

    -- 19. 3-Trillion Virtual Shape World (hierarchical frustum/LOD culling) + 8 parametric SDF shapes
    bind vw: i64 = virtual_world.vw_new_3_trillion(777)
    bind vw_tot: i64 = virtual_world.vw_total_shapes(vw)
    bind vw_mem: i64 = virtual_world.vw_memory_bytes(vw)
    bind vw_cam: i64 = math3d.fbuf_new(7)
    rt_store_f64(vw_cam, 0, 32000.0)
    rt_store_f64(vw_cam, 1, 8.0)
    rt_store_f64(vw_cam, 2, 32000.0)
    rt_store_f64(vw_cam, 3, 0.0)
    rt_store_f64(vw_cam, 4, 0.0)
    rt_store_f64(vw_cam, 5, 1.0)
    rt_store_f64(vw_cam, 6, 320.0)
    bind vw_stats: i64 = rt_heap_alloc(48)
    bind vis_r: i64 = virtual_world.vw_cull_world(vw, vw_cam, 0.707, 1080.0, 0.577, vw_stats)
    bind culled_n: i64 = rt_load_i64(vw_stats, 1)
    bind xf_a: i64 = math3d.fbuf_new(5)
    bind xf_b: i64 = math3d.fbuf_new(5)
    virtual_world.vw_eval_shape_transform(vw, 500, 500, 12, 99, xf_a)
    virtual_world.vw_eval_shape_transform(vw, 500, 500, 12, 99, xf_b)
    bind det_ok: bool = math3d.abs_f64(rt_load_f64(xf_a, 0) - rt_load_f64(xf_b, 0)) < 0.0001
    math3d.fbuf_free(xf_a)
    math3d.fbuf_free(xf_b)
    math3d.fbuf_free(vw_cam)
    rt_heap_free(vw_stats)
    virtual_world.vw_free(vw)
    bind s_se: f64 = virtual_world.sdf_superellipsoid(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)
    bind s_bc: f64 = virtual_world.sdf_beveled_cube(0.0, 0.0, 0.0, 1.0, 0.1)
    bind s_oc: f64 = virtual_world.sdf_octahedron(0.0, 0.0, 0.0, 1.0)
    bind s_hx: f64 = virtual_world.sdf_hex_prism(0.0, 0.0, 0.0, 1.0, 1.0)
    bind s_ar: f64 = virtual_world.sdf_arch_portal(0.0, 0.2, 0.0, 2.0, 3.0, 1.0, 0.5)
    bind s_gr: f64 = virtual_world.sdf_gear(0.5, 0.0, 0.0, 1.0, 12.0, 0.2, 0.1)
    bind s_dm: f64 = virtual_world.sdf_dome_shell(0.0, 1.0, 0.0, 1.0, 0.05)
    bind s_tt: f64 = virtual_world.sdf_twisted_torus(1.0, 0.0, 0.0, 1.0, 0.2, 6.0)
    bind shapes_ok: bool = s_se < 0.0 and s_bc < 0.0 and s_oc < 0.0 and s_hx < 0.0 and s_ar > 0.0 and s_gr < 0.0 and s_dm < 0.0 and s_tt < 0.0
    when vw_tot != 3000000000000 or vw_mem != 64 or vis_r <= 0 or culled_n < 2999000000000 or det_ok == false or shapes_ok == false
        println_text("FAIL virtual_world_3t")
        fails += 1

    -- 20. Complex shapes (pentagon, hexagon, octagon, N-gon, star, cylinder, sphere,
    --     semi-sphere, spear, semi-spear), line-to-curve, CSG & pixel-level editable PBR renderer
    bind sp_pent: f64 = shapes_pixel.sdf2d_pentagon(0.0, 0.0, 1.0)
    bind sp_pent_out: f64 = shapes_pixel.sdf2d_pentagon(0.0, 2.0, 1.0)
    bind sp_hex: f64 = shapes_pixel.sdf2d_hexagon(0.0, 0.0, 1.0)
    bind sp_oct: f64 = shapes_pixel.sdf2d_octagon(0.0, 0.0, 1.0)
    bind sp_ng7: f64 = shapes_pixel.sdf2d_ngon(0.0, 0.0, 1.0, 7)
    bind sp_star: f64 = shapes_pixel.sdf2d_star(0.0, 0.0, 1.0, 0.45, 5)
    bind sp_cyl: f64 = shapes_pixel.sdf3d_cylinder(0.0, 0.0, 0.0, 1.0, 1.0)
    bind sp_sph: f64 = shapes_pixel.sdf3d_sphere(0.0, 0.0, 0.0, 1.0)
    bind sp_hemi_in: f64 = shapes_pixel.sdf3d_hemisphere(0.0, 0.5, 0.0, 1.0)
    bind sp_hemi_out: f64 = shapes_pixel.sdf3d_hemisphere(0.0, -0.5, 0.0, 1.0)
    bind sp_spear: f64 = shapes_pixel.sdf3d_spear(0.0, 1.0, 0.0, 0.1, 2.0, 0.35, 0.8)
    bind sp_sspear: f64 = shapes_pixel.sdf3d_semi_spear(0.0, 0.5, 0.0, 0.4, 2.0)
    bind sp_cone: f64 = shapes_pixel.sdf3d_cone(0.0, 0.2, 0.0, 1.0, 2.0)
    bind sp_torus: f64 = shapes_pixel.sdf3d_torus(1.0, 0.0, 0.0, 1.0, 0.25)
    bind sp_pyr: f64 = shapes_pixel.sdf3d_pyramid(0.0, 0.3, 0.0, 1.0, 2.0)
    bind sp_csg_u: f64 = shapes_pixel.csg_smooth_union(0.1, 0.1, 0.5)
    bind sp_sdfs_ok: bool = sp_pent < 0.0 and sp_pent_out > 0.0 and sp_hex < 0.0 and sp_oct < 0.0 and sp_ng7 < 0.0 and sp_star < 0.0 and sp_cyl < 0.0 and sp_sph < 0.0 and sp_hemi_in < 0.0 and sp_hemi_out > 0.0 and sp_spear < 0.0 and sp_sspear < 0.0 and sp_cone < 0.0 and sp_torus < 0.0 and sp_pyr < 0.0 and sp_csg_u < 0.1

    -- Line-to-curve Bézier + Catmull-Rom + arc length
    bind c_pt: i64 = math3d.fbuf_new(2)
    shapes_pixel.curve_bend_line_eval_into(0.0, 0.0, 10.0, 0.0, 4.0, 0.5, c_pt)
    bind bend_y: f64 = rt_load_f64(c_pt, 1)
    bind arc_l: f64 = shapes_pixel.bezier3_arc_length(0.0, 0.0, 3.0, 4.0, 7.0, 4.0, 10.0, 0.0, 16)
    bind d_bez: f64 = shapes_pixel.sdf2d_cubic_bezier(5.0, 3.0, 0.0, 0.0, 3.0, 4.0, 7.0, 4.0, 10.0, 0.0, 16)
    math3d.fbuf_free(c_pt)
    bind curve_ok: bool = bend_y > 1.5 and arc_l > 10.0 and d_bez < 0.5

    -- Pixel-level editable canvas: set, undo, brush, AA pentagon/hexagon/star/curve/sphere/hemi/cylinder/spear, blur, smooth PBR
    bind px: i64 = shapes_pixel.px_new(64, 64)
    shapes_pixel.px_set(px, 5, 5, 250, 120, 40, 255)
    bind px_r0: i64 = shapes_pixel.px_get_ch(px, 5, 5, 0)
    shapes_pixel.px_save_undo(px)
    shapes_pixel.px_set(px, 5, 5, 0, 0, 0, 0)
    bind undone_ok: bool = shapes_pixel.px_undo(px)
    bind px_r1: i64 = shapes_pixel.px_get_ch(px, 5, 5, 0)
    shapes_pixel.px_rasterize_ngon_aa(px, 20.0, 20.0, 10.0, 5, 0.0, 230.0, 90.0, 60.0, 1.5, 255.0, 220.0, 120.0, 1.0)
    shapes_pixel.px_rasterize_ngon_aa(px, 44.0, 20.0, 10.0, 6, 0.0, 70.0, 160.0, 240.0, 1.0, 220.0, 240.0, 255.0, 1.0)
    shapes_pixel.px_rasterize_star_aa(px, 20.0, 44.0, 10.0, 0.45, 5, 0.0, 250.0, 200.0, 50.0, 1.0)
    shapes_pixel.px_draw_line_to_curve_aa(px, 4.0, 56.0, 60.0, 56.0, -8.0, 1.5, 1.0, 100.0, 240.0, 160.0, 1.0)
    shapes_pixel.px_rasterize_sphere_shaded(px, 44.0, 44.0, 9.0, 200.0, 80.0, 140.0, 0.5, 0.6, 0.7, false)
    shapes_pixel.px_rasterize_sphere_shaded(px, 32.0, 32.0, 8.0, 120.0, 200.0, 220.0, 0.4, 0.7, 0.6, true)
    shapes_pixel.px_rasterize_cylinder_shaded(px, 10.0, 32.0, 4.0, 9.0, 180.0, 185.0, 200.0, 0.6, 0.5, 0.6)
    shapes_pixel.px_rasterize_spear_shaded(px, 56.0, 32.0, 24.0, 4.0, 1.5, 220.0, 230.0, 245.0, false)
    shapes_pixel.px_stamp_brush(px, 32.0, 10.0, 4.0, 0.3, 255.0, 255.0, 255.0, 0.8, 0.5)
    shapes_pixel.px_smooth_blur(px, 1)
    bind pbr_tex: i64 = texture.tex_new(64, 64)
    shapes_pixel.px_render_pbr_smooth(px, pbr_tex, 0.4, 0.7, 0.8, 0.45, 0.25, 2.0)
    bind center_a: i64 = texture.tex_get_channel(pbr_tex, 20, 20, 3)
    bind sph_a: i64 = texture.tex_get_channel(pbr_tex, 44, 44, 3)
    bind bi_r: f64 = shapes_pixel.px_sample_bilinear_ch(px, 0.3125, 0.3125, 0)
    texture.tex_free(pbr_tex)
    shapes_pixel.px_free(px)
    when sp_sdfs_ok == false or curve_ok == false or px_r0 != 250 or undone_ok == false or px_r1 != 250 or center_a < 200 or sph_a < 200 or bi_r < 50.0
        println_text("FAIL shapes_pixel")
        fails += 1

    -- 21. Upgraded core std libraries verification
    bind std_core_ok: bool = core.popcount_u64(15) == 4 and core.next_pow2(19) == 32 and core.is_pow2(64) and core.div_ceil_i64(10, 3) == 4
    bind ai_sig: f64 = ai.sigmoid_f64(0.0)
    bind ai_gelu: f64 = ai.gelu_approx_f64(1.0)
    bind ai_buf: i64 = math3d.fbuf_new(3)
    rt_store_f64(ai_buf, 0, 1.0)
    rt_store_f64(ai_buf, 1, 2.0)
    rt_store_f64(ai_buf, 2, 3.0)
    ai.softmax_inplace(ai_buf, 3)
    bind sm_sum: f64 = rt_load_f64(ai_buf, 0) + rt_load_f64(ai_buf, 1) + rt_load_f64(ai_buf, 2)
    math3d.fbuf_free(ai_buf)
    bind gpu_ok: bool = gpu.tensor_bytes(100, 4) == 512 and gpu.supports_mobile_tbdr(gpu.BACKEND_VULKAN) and gpu.supports_web_compute(gpu.BACKEND_WEBGPU)
    bind ip_p: i64 = net.pack_ipv4(192, 168, 1, 10)
    bind net_ok: bool = net.is_ipv4_private(ip_p) and net.is_http_retryable(503) and net.is_ephemeral_port(50000)
    bind os_ok: bool = os.is_sandbox_safe(os.PERM_READ) and os.is_mobile_platform(os.PLATFORM_ANDROID)
    bind dbuf: i64 = rt_heap_alloc(16)
    data.write_u32_le(dbuf, 0, 305419896)
    bind u32_rt: i64 = data.read_u32_le(dbuf, 0)
    bind fnv_v: i64 = data.fnv1a_bytes(dbuf, 4)
    rt_heap_free(dbuf)
    bind conc_ok: bool = concurrency.worker_slice_start(100, 4, 1) == 25 and concurrency.worker_slice_end(100, 4, 3) == 100
    bind gfx_ok: bool = graphics.luma_rec709(255, 255, 255) == 255 and graphics.unpack_r(graphics.blend_rgba_over(graphics.pack_rgba(0, 0, 0, 255), graphics.pack_rgba(200, 0, 0, 255))) == 200
    when std_core_ok == false or math3d.abs_f64(ai_sig - 0.5) > 0.001 or ai_gelu < 0.7 or math3d.abs_f64(sm_sum - 1.0) > 0.001 or gpu_ok == false or net_ok == false or os_ok == false or u32_rt != 305419896 or fnv_v == 0 or conc_ok == false or gfx_ok == false
        println_text("FAIL upgraded_std")
        fails += 1

    when fails == 0
        println_text("ALL_21_GAME3D_AND_STD_CHECKS_PASS")
    give fails
"#;
    let (ec, stdout) = compile_and_run_game3d("game3d_verify", "tests/game3d_verify.cxw", driver);
    assert_eq!(ec, 0, "game3d_verify failed with exit {}:\n{}", ec, stdout);
    assert!(stdout.contains("ALL_21_GAME3D_AND_STD_CHECKS_PASS"), "stdout:\n{}", stdout);
}
