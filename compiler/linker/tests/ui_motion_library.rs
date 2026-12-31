//! End-to-end native ELF64 verification for CXW's `std.ui` (UI/UX) and `std.motion` (Animation & Effects) libraries.
//! Compiles and runs a real static Linux x86-64 binary (zero libc, zero Rust runtime, zero Python).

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

fn compile_and_run_ui_motion(extra_src: &str) -> (i32, String) {
    let root = repo_root();
    let rels = [
        "std/collections/byte_buf.cxw",
        "std/game3d/math3d.cxw",
        "std/ui/theme.cxw",
        "std/ui/layout.cxw",
        "std/ui/components.cxw",
        "std/motion/easing.cxw",
        "std/motion/timeline.cxw",
        "std/motion/effects.cxw",
    ];
    let out_dir = std::env::temp_dir().join(format!("cxw_ui_motion_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let mut sm = SourceMap::new();
    let mut diags = DiagnosticBag::new();
    let mut inputs = Vec::new();
    for r in &rels {
        let content = fs::read_to_string(root.join(r))
            .unwrap_or_else(|e| panic!("failed to read {}: {}", r, e));
        let id = sm.add(*r, content.as_str());
        let parsed = parse_source(id, &content);
        diags.extend(parsed.diagnostics);
        inputs.push(ModuleInput {
            fallback_name: (*r).to_string(),
            program: parsed.program,
        });
    }
    let id = sm.add("tests/ui_motion_verify.cxw", extra_src);
    let parsed = parse_source(id, extra_src);
    diags.extend(parsed.diagnostics);
    inputs.push(ModuleInput {
        fallback_name: "tests/ui_motion_verify.cxw".to_string(),
        program: parsed.program,
    });

    let resolved = resolve_modules(inputs);
    diags.extend(resolved.diagnostics.clone());
    let types = check_types(&resolved);
    diags.extend(types.diagnostics.clone());
    let effects = check_effects(&resolved, &types);
    diags.extend(effects.diagnostics);
    let memory = analyze_memory(&resolved, &types);
    diags.extend(memory.diagnostics);
    assert!(!diags.has_errors(), "compile errors:\n{}", diags.render_all_human(&sm));

    let mut ir = lower_to_ir(&resolved, &types);
    diags.extend(validate_ir(&ir));
    assert!(!diags.has_errors(), "IR errors:\n{}", diags.render_all_human(&sm));
    optimize_module(&mut ir);

    let cg = emit_assembly(&ir, TargetTriple::host(), false);
    assert!(!cg.diagnostics.has_errors(), "codegen errors:\n{}", cg.diagnostics.render_all_human(&sm));

    let bin = out_dir.join("ui_motion_verify");
    let link = link_artifact(&LinkConfig {
        target: TargetTriple::host(),
        emit: EmitKind::Exe,
        profile: BuildProfile::Release,
        output_path: bin.clone(),
        work_dir: out_dir.clone(),
        runtime_dir: root.join("runtime"),
        assembly: cg.assembly,
        has_main: cg.has_main,
    });
    assert!(!link.diagnostics.has_errors(), "link errors:\n{}", link.diagnostics.render_all_human(&sm));

    let out = Command::new(&bin).output().expect("failed to execute binary");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let _ = fs::remove_dir_all(&out_dir);
    (out.status.code().unwrap_or(-1), stdout)
}

#[test]
fn ui_themes_layout_components_easing_timelines_and_effects_verify_natively() {
    let driver = r#"
unit tests.ui_motion_verify

use std.collections.byte_buf
use std.game3d.math3d
use std.ui.theme
use std.ui.layout
use std.ui.components
use std.motion.easing
use std.motion.timeline
use std.motion.effects

op main() -> i32
    var fails: i32 = 0

    -- 1. Design system themes, WCAG 2.1 contrast, HSL->RGB, CSS vars export
    bind td: i64 = theme.theme_new(theme.THEME_DARK)
    bind tl: i64 = theme.theme_new(theme.THEME_LIGHT)
    bind thc: i64 = theme.theme_new(theme.THEME_HIGH_CONTRAST)
    bind tg: i64 = theme.theme_new(theme.THEME_GLASS_DARK)
    bind cr_dark: f64 = theme.theme_contrast_pair(td, theme.TOK_TEXT_PRIMARY, theme.TOK_BG)
    bind cr_light: f64 = theme.theme_contrast_pair(tl, theme.TOK_TEXT_PRIMARY, theme.TOK_BG)
    bind cr_hc: f64 = theme.theme_contrast_pair(thc, theme.TOK_TEXT_PRIMARY, theme.TOK_BG)
    bind css_b: i64 = theme.theme_export_css_vars(td)
    bind css_len: i64 = byte_buf.sbuf_len(css_b)
    byte_buf.sbuf_free(css_b)
    bind rgb_o: i64 = math3d.vec3_zero()
    theme.hsl_to_rgb(120.0, 1.0, 0.5, rgb_o)
    bind green_g: f64 = rt_load_f64(rgb_o, 1)
    math3d.vec3_free(rgb_o)
    bind shd_o: i64 = math3d.fbuf_new(4)
    theme.theme_elevation_shadow(3, true, shd_o)
    bind shd_b: f64 = rt_load_f64(shd_o, 1)
    math3d.fbuf_free(shd_o)
    when theme.wcag_passes_aaa(cr_dark, false) == false or theme.wcag_passes_aaa(cr_light, false) == false or cr_hc < 18.0 or theme.theme_is_glass(tg) == false or css_len < 120 or green_g < 0.95 or shd_b < 20.0
        println_text("FAIL ui_theme_wcag")
        fails += 1
    theme.theme_free(td)
    theme.theme_free(tl)
    theme.theme_free(thc)
    theme.theme_free(tg)

    -- 2. Responsive Flexbox Row/Col, 2D Grid, Breakpoints & Momentum Scroll
    bind cont: i64 = math3d.fbuf_new(6)
    rt_store_f64(cont, 0, 0.0)
    rt_store_f64(cont, 1, 0.0)
    rt_store_f64(cont, 2, 400.0)
    rt_store_f64(cont, 3, 100.0)
    rt_store_f64(cont, 4, 10.0)
    rt_store_f64(cont, 5, 10.0)
    bind items: i64 = math3d.fbuf_new(9)
    rt_store_f64(items, 0, 100.0)
    rt_store_f64(items, 1, 40.0)
    rt_store_f64(items, 2, 0.0)
    rt_store_f64(items, 3, 100.0)
    rt_store_f64(items, 4, 40.0)
    rt_store_f64(items, 5, 1.0)
    rt_store_f64(items, 6, 70.0)
    rt_store_f64(items, 7, 40.0)
    rt_store_f64(items, 8, 1.0)
    bind rects: i64 = math3d.fbuf_new(12)
    layout.layout_flex_row(cont, items, 3, layout.JUSTIFY_START, layout.ALIGN_CENTER, rects)
    bind flex_w1: f64 = rt_load_f64(rects, 6)
    bind flex_y0: f64 = rt_load_f64(rects, 1)
    math3d.fbuf_free(cont)
    math3d.fbuf_free(items)
    math3d.fbuf_free(rects)
    bind gcfg: i64 = math3d.fbuf_new(6)
    rt_store_f64(gcfg, 0, 0.0)
    rt_store_f64(gcfg, 1, 0.0)
    rt_store_f64(gcfg, 2, 420.0)
    rt_store_f64(gcfg, 3, 10.0)
    rt_store_f64(gcfg, 4, 80.0)
    rt_store_f64(gcfg, 5, 10.0)
    bind cspec: i64 = rt_heap_alloc(32)
    rt_store_i64(cspec, 0, 1)
    rt_store_i64(cspec, 1, 2)
    rt_store_i64(cspec, 2, 2)
    rt_store_i64(cspec, 3, 1)
    bind grect: i64 = math3d.fbuf_new(4)
    layout.layout_grid_cell(gcfg, 4, cspec, grect)
    bind gw: f64 = rt_load_f64(grect, 2)
    math3d.fbuf_free(gcfg)
    rt_heap_free(cspec)
    math3d.fbuf_free(grect)
    bind sc: i64 = math3d.fbuf_new(2)
    rt_store_f64(sc, 0, -20.0)
    rt_store_f64(sc, 1, 0.0)
    bind sc_after: f64 = layout.scroll_momentum_step(sc, 500.0, 0.1)
    math3d.fbuf_free(sc)
    when math3d.abs_f64(flex_w1 - 145.0) > 0.1 or math3d.abs_f64(flex_y0 - 30.0) > 0.1 or math3d.abs_f64(gw - 195.0) > 0.1 or sc_after <= -20.0 or layout.breakpoint_class(390.0) != layout.BP_COMPACT or layout.responsive_columns(1280.0) != 12
        println_text("FAIL ui_layout")
        fails += 1

    -- 3. Retained UX components, z-order hit-test, modal trap, focus traversal, slider/toggle, toast & draw list
    bind ut: i64 = components.ui_tree_new(32)
    bind btn_bg: i64 = components.ui_add(ut, 1, components.COMP_BUTTON, 20.0, 20.0, 120.0, 48.0, 1)
    bind tog_i: i64 = components.ui_add(ut, 2, components.COMP_TOGGLE, 20.0, 90.0, 64.0, 48.0, 1)
    bind sld_i: i64 = components.ui_add(ut, 3, components.COMP_SLIDER, 20.0, 160.0, 200.0, 48.0, 1)
    components.ui_set_value(ut, sld_i, 0.0, 0.0, 100.0)
    bind mdl_i: i64 = components.ui_add(ut, 4, components.COMP_MODAL, 10.0, 10.0, 300.0, 220.0, 10)
    components.ui_set_modal_active(ut, mdl_i)
    bind hit_m: i64 = components.ui_pointer_hit(ut, 40.0, 40.0)
    components.ui_set_modal_active(ut, -1)
    components.ui_set_flag(ut, mdl_i, components.ST_HIDDEN, true)
    bind hit_b: i64 = components.ui_pointer_hit(ut, 40.0, 40.0)
    bind hov: i64 = components.ui_pointer_move(ut, 40.0, 40.0)
    bind tog_on: bool = components.ui_toggle_flip(ut, tog_i)
    bind sld_v: f64 = components.ui_slider_drag(ut, sld_i, 122.0, 10.0)
    bind bad_touch: i64 = components.ui_audit_touch_targets(ut, 44.0)
    components.ui_focus_set(ut, btn_bg)
    bind foc_next: i64 = components.ui_focus_step(ut, 1)
    bind tg_dr: i64 = theme.theme_new(theme.THEME_GLASS_DARK)
    bind dl: i64 = components.draw_list_new(64)
    bind dcnt: i64 = components.ui_build_draw_list(ut, tg_dr, dl)
    components.draw_list_free(dl)
    theme.theme_free(tg_dr)
    components.ui_tree_free(ut)
    bind tq: i64 = components.toast_queue_new(8)
    components.toast_push(tq, 10, 1.0)
    components.toast_push(tq, 11, 3.0)
    bind t_rem: i64 = components.toast_step(tq, 1.5)
    components.toast_free(tq)
    when hit_m != mdl_i or hit_b != btn_bg or hov != btn_bg or tog_on == false or math3d.abs_f64(sld_v - 50.0) > 0.1 or bad_touch != 0 or foc_next != tog_i or dcnt < 5 or t_rem != 1
        println_text("FAIL ui_components")
        fails += 1

    -- 4. Easing curves, CSS cubic-bezier solver, harmonic spring & smooth_damp
    bind e_b: f64 = easing.ease_eval(easing.EASE_OUT_BOUNCE, 1.0)
    bind e_bk: f64 = easing.ease_eval(easing.EASE_OUT_BACK, 0.7)
    bind cb_mid: f64 = easing.cubic_bezier(0.5, 0.25, 0.1, 0.25, 1.0)
    bind sp: i64 = math3d.fbuf_new(2)
    rt_store_f64(sp, 0, 0.0)
    rt_store_f64(sp, 1, 0.0)
    var si: i64 = 0
    loop while si < 60
        easing.spring_step(sp, 100.0, 180.0, 18.0, 1.0, 0.016)
        si += 1
    bind sp_v: f64 = rt_load_f64(sp, 0)
    math3d.fbuf_free(sp)
    when math3d.abs_f64(e_b - 1.0) > 0.001 or e_bk <= 1.0 or cb_mid <= 0.70 or math3d.abs_f64(sp_v - 100.0) > 2.5
        println_text("FAIL motion_easing")
        fails += 1

    -- 5. Keyframe timelines, ping-pong wrap, stagger & transition state machine
    bind tr: i64 = timeline.kf_track_new(8, timeline.WRAP_PING_PONG)
    timeline.kf_add_key(tr, 0.0, 0.0, easing.EASE_LINEAR)
    timeline.kf_add_key(tr, 1.0, 100.0, easing.EASE_OUT_CUBIC)
    bind kv_mid: f64 = timeline.kf_sample(tr, 0.5)
    bind kv_pp: f64 = timeline.kf_step(tr, 1.5)
    timeline.kf_track_free(tr)
    bind st_p0: f64 = timeline.stagger_progress(0.25, 0, 0.1, 0.5, easing.EASE_LINEAR)
    bind st_p2: f64 = timeline.stagger_progress(0.25, 2, 0.1, 0.5, easing.EASE_LINEAR)
    bind t_si: i64 = rt_heap_alloc(8)
    bind t_sf: i64 = math3d.fbuf_new(1)
    rt_store_i64(t_si, 0, timeline.TR_ENTER)
    rt_store_f64(t_sf, 0, 0.0)
    bind tp: f64 = timeline.transition_step(t_si, t_sf, 0.2, 0.2, 0.25)
    bind t_st: i64 = rt_load_i64(t_si, 0)
    rt_heap_free(t_si)
    math3d.fbuf_free(t_sf)
    when kv_mid <= 75.0 or kv_pp <= 60.0 or st_p0 <= st_p2 or tp < 0.99 or t_st != timeline.TR_ACTIVE
        println_text("FAIL motion_timeline")
        fails += 1

    -- 6. Pooled particle system, VFX presets, screen shake, hitstop, ripple, shimmer, parallax & shockwave
    bind ps: i64 = effects.fx_particles_new(128, 42)
    bind spw: i64 = effects.fx_emit_preset(ps, effects.FX_SPARKS, 0.0, 1.0, 0.0, 24)
    bind alive_1: i64 = effects.fx_particles_step(ps, 0.05, 1.5)
    bind alive_end: i64 = effects.fx_particles_step(ps, 2.0, 0.0)
    effects.fx_particles_free(ps)
    bind shk: i64 = math3d.vec3_zero()
    effects.fx_screen_shake(0.8, 1.23, 12.0, 0.05, shk)
    bind shk_len: f64 = math3d.v3_len(rt_load_f64(shk, 0), rt_load_f64(shk, 1), rt_load_f64(shk, 2))
    math3d.vec3_free(shk)
    bind hs: i64 = math3d.fbuf_new(1)
    rt_store_f64(hs, 0, 0.05)
    bind hs_on: bool = effects.fx_hitstop_active(hs, 0.016)
    math3d.fbuf_free(hs)
    bind rr: i64 = math3d.fbuf_new(2)
    effects.fx_ripple_eval(0.5, 100.0, rr)
    bind r_rad: f64 = rt_load_f64(rr, 0)
    math3d.fbuf_free(rr)
    bind tilt: i64 = math3d.fbuf_new(2)
    effects.fx_parallax_tilt(0.5, -0.5, 10.0, tilt)
    bind tilt_p: f64 = rt_load_f64(tilt, 0)
    math3d.fbuf_free(tilt)
    bind pop_s: f64 = effects.fx_counter_pop_scale(0.5, 0.35)
    bind ring_w: f64 = effects.fx_shockwave_ring(1.0, 1.0, 0.2)
    when spw != 24 or alive_1 != 24 or alive_end != 0 or shk_len <= 0.01 or hs_on == false or r_rad <= 75.0 or math3d.abs_f64(tilt_p - 5.0) > 0.1 or pop_s <= 1.1 or ring_w < 0.99
        println_text("FAIL motion_effects")
        fails += 1

    when fails == 0
        println_text("ALL_6_UI_MOTION_CHECKS_PASS")
    give fails
"#;
    let (ec, stdout) = compile_and_run_ui_motion(driver);
    assert_eq!(ec, 0, "ui_motion_verify failed with exit {}:\n{}", ec, stdout);
    assert!(stdout.contains("ALL_6_UI_MOTION_CHECKS_PASS"), "stdout:\n{}", stdout);
}
