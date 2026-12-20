// Copyright (C) 2026 CRV Science Network (https://crvscience.com)
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://gnu.org>.

//! End-to-end integration tests for QuantaCrypt Studio (`v2.2.0`, 23 modules).

use quantacrypt_studio::cryptanalysis::{run_grover_key_search, run_shor_cryptanalysis};
use quantacrypt_studio::curriculum::ModuleId;
use quantacrypt_studio::gui::{
    build_palette_entries, search_palette_entries, AppStage, PaletteAction, QuantaCryptApp,
};
use quantacrypt_studio::density::{
    simulate_decoherence_trajectory, simulate_three_qubit_qec, NoiseChannelKind, QecCodeKind,
};
use quantacrypt_studio::icon::app_icon_rgba;
use quantacrypt_studio::pqc_lattice::{
    run_ml_dsa_parameter_sweep, run_ml_dsa_profile_lab, run_ml_kem_lab, run_ml_kem_lab_params,
    run_ml_kem_parameter_sweep, run_pqc_signature_lab, sample_sparse_challenge,
    MlDsaParameterScorecard, MlDsaProfile, MlKemParameterScorecard, MlKemProfile, RingPoly,
    ML_KEM_Q,
};
use quantacrypt_studio::qkd::{
    run_depolarizing_threshold_scorecard, simulate_b92, simulate_bb84, simulate_e91,
};
use quantacrypt_studio::qudit::{run_qudit_lab, QuditPreset, QuditRegister};
use quantacrypt_studio::rng_sha256::{sha256_hex, DeterministicRng};
use quantacrypt_studio::statevector::{simulate_teleportation, GateOp, QuantumCircuit, Statevector};
use quantacrypt_studio::stochastic_sim::{
    double_slit_analytical_bin_probs, double_slit_intensity, qaoa_cut_value, StochasticArena,
};
use quantacrypt_studio::workset::{PortableWorksetEnvelope, WorksetRepository, WorksetState};
use std::path::Path;

#[test]
fn sha256_matches_nist_fips_180_4_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn stochastic_arena_advances_all_twenty_three_modules() {
    let mut ws = WorksetState::default();
    assert_eq!(ModuleId::ALL.len(), 23);
    for m in ModuleId::ALL {
        ws.active_module = m;
        let mut arena = StochasticArena::new(2026, m);
        for _ in 0..30 {
            arena.step(0.033, &ws);
        }
        assert!(arena.sim_time > 0.5);
        assert!(arena.total_events > 0, "Expected stochastic events in {:?}", m);
    }
}

#[test]
fn bell_ghz_entanglement_and_openqasm_roundtrip() {
    let bell = QuantumCircuit::preset_bell_phi_plus();
    let sv_bell = Statevector::execute_circuit(&bell, None, 101);
    let ebits = sv_bell.bipartite_entanglement_ebits(1);
    assert!((ebits - 1.0).abs() < 1e-6);

    let qasm = bell.to_openqasm();
    let parsed = QuantumCircuit::from_openqasm(&qasm).expect("valid OpenQASM 2.0");
    let sv_parsed = Statevector::execute_circuit(&parsed, None, 101);
    for (a, b) in sv_bell.amps.iter().zip(sv_parsed.amps.iter()) {
        assert!(a.approx_eq(*b, 1e-6));
    }

    let ghz4 = QuantumCircuit::preset_ghz(4);
    let sv_ghz = Statevector::execute_circuit(&ghz4, None, 202);
    assert!((sv_ghz.bipartite_entanglement_ebits(2) - 1.0).abs() < 1e-6);
}

#[test]
fn noiseless_teleportation_recovers_unit_fidelity() {
    let rep = simulate_teleportation(1.23, -0.77, 0.0, 999);
    assert!((rep.state_fidelity - 1.0).abs() < 1e-9);
}

#[test]
fn kraus_trace_preservation_and_three_qubit_qec_recovery() {
    let (rho_final, hist) = simulate_decoherence_trajectory(
        std::f64::consts::FRAC_PI_2,
        0.3,
        NoiseChannelKind::Depolarizing,
        0.15,
        20,
    );
    assert!((rho_final.trace().re - 1.0).abs() < 1e-9);
    assert!(hist.last().unwrap().purity < 0.60);

    for fault_q in [None, Some(0), Some(1), Some(2)] {
        let bit_qec = simulate_three_qubit_qec(QecCodeKind::ThreeQubitBitFlip, 1.1, 0.6, 0.05, fault_q);
        assert!(bit_qec.single_fault_recovered_exact);
        let phase_qec = simulate_three_qubit_qec(QecCodeKind::ThreeQubitPhaseFlip, 1.1, 0.6, 0.05, fault_q);
        assert!(phase_qec.single_fault_recovered_exact);
    }
}

#[test]
fn high_dimensional_qudit_weyl_algebra_and_ebits() {
    for d in [2usize, 3, 4, 6, 8] {
        let rep = run_qudit_lab(d, QuditPreset::BellMaximallyEntangledPair, 1, 2);
        assert!(rep.weyl_residual < 1e-11);
        assert!(rep.qft_is_unitary);
        assert!((rep.entanglement_ebits - (d as f64).log2()).abs() < 1e-5);
    }
}

#[test]
fn qkd_bb84_e91_b92_security_regimes() {
    let clean_bb84 = simulate_bb84(2048, 0.0, 0.01, 42);
    assert!(clean_bb84.channel_secure && clean_bb84.keys_identical);
    let eve_bb84 = simulate_bb84(2048, 0.80, 0.01, 42);
    assert!(!eve_bb84.channel_secure);

    let clean_e91 = simulate_e91(6000, 0.0, 0.99, 77);
    assert!(clean_e91.bell_violated && clean_e91.chsh_s_observed > 2.55);

    let b92 = simulate_b92(4000, 45.0, 0.0, 19);
    assert!(b92.observed_qber < 1e-9 && b92.sifted_conclusive_len > 700);
}

#[test]
fn shor_factors_semiprimes_and_grover_amplifies_key() {
    for (n, a) in [(15, 2), (21, 2), (35, 2), (77, 2)] {
        let rep = run_shor_cryptanalysis(n, a, 8);
        let (p, q) = rep.recovered_factors.expect("Shor should recover factors");
        assert_eq!(p * q, n);
    }
    let grover_probe = run_grover_key_search(7, 89, 1);
    let grover_opt = run_grover_key_search(7, 89, grover_probe.optimal_iterations);
    assert!(grover_opt.target_success_prob > 0.96);
}

#[test]
fn ml_kem_fips_203_and_signature_rejection_sampling() {
    for prof in MlKemProfile::ALL {
        let rep = run_ml_kem_lab(prof, prof.default_eta(), 2026);
        assert!(rep.decapsulation_exact);
    }
    let sig = run_pqc_signature_lab(128, 2, 8, true, 2026);
    assert!(sig.acceptance_rate > 0.10 && sig.merkle_lamport.valid_original && !sig.merkle_lamport.valid_tampered);
}

#[test]
fn sqlite_worksets_and_portable_envelope_tamper_detection() {
    let repo = WorksetRepository::open_in_memory().expect("in-memory SQLite");
    let mut st = WorksetState::default();
    st.active_module = ModuleId::D1QuditWeylLab;
    repo.save_slot("alpha", &st).expect("save slot");
    let loaded = repo.load_slot("alpha").expect("load slot");
    assert_eq!(loaded.active_module, ModuleId::D1QuditWeylLab);

    let mut env = PortableWorksetEnvelope::pack("alpha", &st).expect("pack");
    env.payload_json.push(' ');
    assert!(env.unpack().is_err());
}

#[test]
fn openqasm_nested_parens_bounds_distinct_qubits_and_full_gate_roundtrip() {
    let nested = "OPENQASM 2.0;\ninclude \"qelib1.inc\";\nqreg q[2];\nid q[0];\nrx((pi/2)) q[1];\ncx q[1],q[0];\n";
    let parsed_nested = QuantumCircuit::from_openqasm(nested).expect("nested parens and id gate should parse");
    assert_eq!(parsed_nested.num_qubits, 2);
    assert_eq!(parsed_nested.ops.len(), 3);

    // Out-of-bounds qreg index must fail instead of silently expanding
    let oob = "OPENQASM 2.0;\nqreg q[2];\ncx q[0],q[3];\n";
    assert!(QuantumCircuit::from_openqasm(oob).is_err());

    // Self-target multi-qubit gates must fail
    assert!(QuantumCircuit::from_openqasm("OPENQASM 2.0;\nqreg q[2];\ncx q[0],q[0];\n").is_err());
    assert!(QuantumCircuit::from_openqasm("OPENQASM 2.0;\nqreg q[2];\nswap q[1],q[1];\n").is_err());
    assert!(QuantumCircuit::from_openqasm("OPENQASM 2.0;\nqreg q[3];\nccx q[0],q[1],q[1];\n").is_err());

    // Full gate roundtrip across all 19 GateOp variants
    let circ = QuantumCircuit {
        num_qubits: 3,
        ops: vec![
            GateOp::Id(0),
            GateOp::H(0),
            GateOp::X(1),
            GateOp::Y(2),
            GateOp::Z(0),
            GateOp::S(1),
            GateOp::Sdg(1),
            GateOp::T(2),
            GateOp::Tdg(2),
            GateOp::Rx { target: 0, theta: 0.7 },
            GateOp::Ry { target: 1, theta: 1.1 },
            GateOp::Rz { target: 2, theta: -0.4 },
            GateOp::Phase { target: 0, lambda: 0.9 },
            GateOp::Cnot { control: 0, target: 1 },
            GateOp::Cz { control: 1, target: 2 },
            GateOp::CPhase { control: 0, target: 2, lambda: 0.5 },
            GateOp::Swap(0, 2),
            GateOp::Toffoli { c1: 0, c2: 1, target: 2 },
            GateOp::Measure(2),
        ],
    };
    let qasm = circ.to_openqasm();
    let roundtrip = QuantumCircuit::from_openqasm(&qasm).expect("full gate roundtrip should parse");
    let sv1 = Statevector::execute_circuit(&circ, None, 2026);
    let sv2 = Statevector::execute_circuit(&roundtrip, None, 2026);
    for (a, b) in sv1.amps.iter().zip(sv2.amps.iter()) {
        assert!(a.approx_eq(*b, 1e-5));
    }
}

#[test]
fn q2_density_matrix_full_and_reduced_entanglement_invariants() {
    let ghz4 = QuantumCircuit::preset_ghz(4);
    let sv4 = Statevector::execute_circuit(&ghz4, None, 123);
    let rho_full = sv4.full_density_matrix().expect("4 qubits has 16x16 full rho");
    assert_eq!(rho_full.dim, 16);
    assert!((rho_full.trace().re - 1.0).abs() < 1e-9);
    assert!((rho_full.purity() - 1.0).abs() < 1e-9);
    assert!((rho_full.get(0, 15).norm() - 0.5).abs() < 1e-9);
    let rho_reduced = sv4.reduced_subsystem_rho(2);
    assert_eq!(rho_reduced.dim, 4);
    assert!((rho_reduced.von_neumann_entropy_bits() - 1.0).abs() < 1e-6);

    let bell = QuantumCircuit::preset_bell_phi_plus();
    let sv2 = Statevector::execute_circuit(&bell, None, 123);
    let rho2 = sv2.full_density_matrix().expect("2 qubits has 4x4 full rho");
    assert!((rho2.trace().re - 1.0).abs() < 1e-9);
    assert!((rho2.purity() - 1.0).abs() < 1e-9);
    assert!((sv2.bipartite_entanglement_ebits(1) - 1.0).abs() < 1e-6);

    let sv5 = Statevector::zero_state(5);
    assert!(sv5.full_density_matrix().is_none());
}

#[test]
fn i1_double_slit_analytical_curve_matches_monte_carlo_sampling() {
    let theory = double_slit_analytical_bin_probs(4.5, 0.0, 64);
    assert_eq!(theory.len(), 64);
    let sum: f64 = theory.iter().sum();
    assert!((sum - 1.0).abs() < 1e-12);
    // Constructive interference at x=0 exceeds which-path=1.0 intensity at x=0
    assert!(double_slit_intensity(0.0, 4.5, 0.0) > double_slit_intensity(0.0, 4.5, 1.0));

    let mut ws = WorksetState::default();
    ws.active_module = ModuleId::I1DoubleSlit;
    ws.i1_slit_sep = 4.5;
    ws.i1_which_path = 0.0;
    let mut arena = StochasticArena::new(2026, ModuleId::I1DoubleSlit);
    for _ in 0..800 {
        arena.step(0.05, &ws);
    }
    let total: u64 = arena.i1_bins.iter().sum();
    assert!(total > 1500, "Expected >1500 double-slit hits, got {}", total);
    let l1_diff: f64 = arena
        .i1_bins
        .iter()
        .zip(theory.iter())
        .map(|(&cnt, &p)| ((cnt as f64) / (total as f64) - p).abs())
        .sum();
    assert!(l1_diff < 0.25, "Analytical vs empirical L1 discrepancy too high: {}", l1_diff);
}

#[test]
fn k1_bb84_sifted_bit_tape_records_alice_eve_bob_invariants() {
    let mut ws = WorksetState::default();
    ws.active_module = ModuleId::K1Bb84Qkd;
    ws.k1_eve_rate = 0.5;
    ws.k1_channel_noise = 0.0;
    let mut arena = StochasticArena::new(2026, ModuleId::K1Bb84Qkd);
    for _ in 0..120 {
        arena.step(0.05, &ws);
    }
    assert!(!arena.k1_bit_tape.is_empty());
    let mut saw_eve = false;
    let mut saw_clean = false;
    for entry in &arena.k1_bit_tape {
        assert!(entry.sifted_keep);
        assert!(entry.alice_basis == '+' || entry.alice_basis == 'x');
        assert_eq!(entry.alice_basis, entry.bob_basis);
        if entry.eve_intercepted {
            saw_eve = true;
            assert!(entry.eve_basis == '+' || entry.eve_basis == 'x');
        } else {
            saw_clean = true;
            assert_eq!(entry.eve_basis, '-');
        }
        assert_eq!(entry.bit_error, entry.alice_bit != entry.bob_bit);
    }
    assert!(saw_eve && saw_clean);
}

#[test]
fn sqlite_workset_list_delete_and_portable_envelope_error_paths() {
    let repo = WorksetRepository::open_in_memory().expect("in-memory SQLite");
    let mut st_a = WorksetState::default();
    st_a.active_module = ModuleId::K1Bb84Qkd;
    let mut st_b = WorksetState::default();
    st_b.active_module = ModuleId::Q2CircuitEntanglement;

    repo.save_slot("alpha", &st_a).expect("save alpha");
    repo.save_slot("beta", &st_b).expect("save beta");
    let list = repo.list_slots().expect("list slots");
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|s| s.slot_name == "alpha" && s.active_module == "K1"));
    assert!(list.iter().any(|s| s.slot_name == "beta" && s.active_module == "Q2"));

    assert!(repo.delete_slot("alpha").expect("delete alpha"));
    assert!(!repo.delete_slot("nonexistent").expect("delete nonexistent"));
    assert!(repo.load_slot("alpha").is_err());

    let list_after = repo.list_slots().expect("list after delete");
    assert_eq!(list_after.len(), 1);
    assert_eq!(list_after[0].slot_name, "beta");

    assert!(PortableWorksetEnvelope::load_from_path(Path::new("nonexistent_dir_12345/missing.qworkset.json")).is_err());
    let env = PortableWorksetEnvelope::pack("beta", &st_b).expect("pack");
    assert!(env.save_to_path(Path::new("nonexistent_dir_12345/out.qworkset.json")).is_err());
}

#[test]
fn gui_and_plotter_tofu_free_and_eve_interceptor_and_icon_invariants() {
    let plotter_src = include_str!("../src/plotter.rs");
    let gui_src = include_str!("../src/gui.rs");
    let qudit_src = include_str!("../src/qudit.rs");
    assert!(!plotter_src.contains('\u{27E9}'), "Found tofu-prone U+27E9 in src/plotter.rs");
    assert!(!gui_src.contains('\u{27E9}'), "Found tofu-prone U+27E9 in src/gui.rs");
    assert!(!qudit_src.contains('\u{27E9}'), "Found tofu-prone U+27E9 in src/qudit.rs");
    assert!(!plotter_src.contains("Intersector"), "Stale 'Intersector' typo remains in src/plotter.rs");
    assert!(plotter_src.contains("Eve Interceptor"), "Expected 'Eve Interceptor' in src/plotter.rs");
    assert!(gui_src.contains("Copyright CRV Science Network"));

    let rgba = app_icon_rgba(64);
    assert_eq!(rgba.len(), 64 * 64 * 4);
    assert!(rgba.iter().skip(3).step_by(4).any(|&a| a > 0));
}

#[test]
fn openqasm_rejects_usize_max_infer_overflow_and_non_finite_angles() {
    let overflow_qasm = "OPENQASM 2.0;\nh q[18446744073709551615];\n";
    let err_overflow = QuantumCircuit::from_openqasm(overflow_qasm)
        .expect_err("usize::MAX qubit index without qreg must return Err, not panic or wrap");
    assert!(err_overflow.contains("maximum supported is 12"), "Unexpected error: {}", err_overflow);

    let inf_angle_qasm = "OPENQASM 2.0;\nqreg q[1];\nrx(1e999) q[0];\n";
    assert!(
        QuantumCircuit::from_openqasm(inf_angle_qasm).is_err(),
        "1e999 angle literal must return Err instead of infinity/NaN"
    );

    let mul_overflow_qasm = "OPENQASM 2.0;\nqreg q[1];\nrx(1e308 * 10) q[0];\n";
    assert!(
        QuantumCircuit::from_openqasm(mul_overflow_qasm).is_err(),
        "Overflowing angle product must return Err instead of infinity/NaN"
    );
}

#[test]
fn qudit_basis_labels_use_ascii_ket_without_tofu_glyph() {
    let reg = QuditRegister::zero_state(3, 2);
    for idx in 0..reg.amps.len() {
        let lbl = reg.basis_label(idx);
        assert!(!lbl.contains('\u{27E9}'), "Found U+27E9 in basis_label: {}", lbl);
        assert!(lbl.starts_with('|') && lbl.ends_with('>'), "Expected ASCII ket |...>, got {}", lbl);
    }
    assert_eq!(reg.basis_label(0), "|00>");
    assert_eq!(reg.basis_label(1), "|01>");

    let rep = run_qudit_lab(4, QuditPreset::BellMaximallyEntangledPair, 0, 0);
    assert!(rep.basis_labels.iter().all(|l| !l.contains('\u{27E9}')));
}

#[test]
fn shor_arena_locks_classical_non_coprime_factors_for_n35_a5() {
    let mut ws = WorksetState::default();
    ws.active_module = ModuleId::C1ShorRsa;
    ws.c1_modulus_n = 35;
    ws.c1_base_a = 5;
    let mut arena = StochasticArena::new(2026, ModuleId::C1ShorRsa);
    for _ in 0..10 {
        arena.step(0.05, &ws);
    }
    assert_eq!(arena.c1_locked_r, None);
    assert_eq!(arena.c1_locked_factors, Some((5, 7)));
}

#[test]
fn headless_escape_dismisses_modals_before_returning_to_curriculum_hub() {
    let tmp_db = std::env::temp_dir().join(format!(
        "quantacrypt_escape_test_{}.sqlite3",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp_db);

    let ctx = eframe::egui::Context::default();
    let mut app = QuantaCryptApp::new(tmp_db.clone(), true, Some(ModuleId::Q2CircuitEntanglement));
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    let run_frame = |ctx: &eframe::egui::Context,
                     app: &mut QuantaCryptApp,
                     events: Vec<eframe::egui::Event>| {
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1320.0, 840.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |c| app.ui_step(c));
    };

    let esc = || eframe::egui::Event::Key {
        key: eframe::egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: eframe::egui::Modifiers::NONE,
    };

    app.show_about_modal = true;
    app.show_help_modal = true;
    app.show_workset_modal = true;

    run_frame(&ctx, &mut app, vec![esc()]);
    assert!(!app.show_about_modal);
    assert!(app.show_help_modal);
    assert!(app.show_workset_modal);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    run_frame(&ctx, &mut app, vec![esc()]);
    assert!(!app.show_help_modal);
    assert!(app.show_workset_modal);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    run_frame(&ctx, &mut app, vec![esc()]);
    assert!(!app.show_workset_modal);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    run_frame(&ctx, &mut app, vec![esc()]);
    assert_eq!(app.stage, AppStage::CurriculumHub);

    let _ = std::fs::remove_file(&tmp_db);
}

#[test]
fn a3_qaoa_maxcut_records_cut_ten_in_eleventh_bin() {
    assert_eq!(qaoa_cut_value(0b0101_1010), 10);
    let mut arena = StochasticArena::new(2026, ModuleId::A3QaoaMaxCut);
    assert_eq!(arena.a3_cut_bins.len(), 11);
    let recorded = arena.record_a3_cut_sample(0b0101_1010);
    assert_eq!(recorded, 10);
    assert_eq!(arena.a3_cut_bins[10], 1);
    assert_eq!(arena.a3_cut_bins[9], 0);

    let mut ws = WorksetState::default();
    ws.active_module = ModuleId::A3QaoaMaxCut;
    ws.a3_depth_p = 6;
    ws.a3_drive_gamma = 1.0;
    for _ in 0..160 {
        arena.step(0.05, &ws);
    }
    assert!(
        arena.a3_cut_bins[10] > 1,
        "Expected live QAOA simulation to populate optimal bin a3_cut_bins[10], got {:?}",
        arena.a3_cut_bins
    );
}

#[test]
fn bb84_privacy_amplification_subtracts_leaked_parity_bits() {
    for &(n, p_eve, p_ch, seed) in &[
        (256usize, 0.0, 0.0, 11u64),
        (512, 0.0, 0.01, 22),
        (1024, 0.0, 0.03, 33),
        (2048, 0.0, 0.01, 42),
        (2048, 0.20, 0.02, 55),
    ] {
        let rep = simulate_bb84(n, p_eve, p_ch, seed);
        assert!(
            rep.final_amplified_key_bits <= rep.sifted_len.saturating_sub(rep.leaked_parity_bits),
            "Amplified key bits ({}) exceeded sifted - leaked_parity ({} - {} = {}) for n={}, p_eve={}, p_ch={}",
            rep.final_amplified_key_bits,
            rep.sifted_len,
            rep.leaked_parity_bits,
            rep.sifted_len.saturating_sub(rep.leaked_parity_bits),
            n,
            p_eve,
            p_ch
        );
    }
}

#[test]
fn ml_kem_512_uses_distinct_eta1_eta2_compression_noise_and_fo_rejection() {
    let rep = run_ml_kem_lab(MlKemProfile::MlKem512, MlKemProfile::MlKem512.default_eta(), 2026);
    assert_eq!(rep.noise_eta1, 3);
    assert_eq!(rep.noise_eta2, 2);
    assert_eq!(rep.compress_du, 10);
    assert_eq!(rep.compress_dv, 4);
    assert!(
        rep.max_abs_compression_noise > 0,
        "Expected non-zero Compress_{{d_u,d_v}} rounding noise in ML-KEM-512"
    );
    assert!(rep.decapsulation_exact);
    assert!(rep.fo_reencap_matched);
    assert!(!rep.fo_implicit_rejection_used);

    // Ciphertext tamper triggers FO implicit rejection cleanly
    let tampered = run_ml_kem_lab_params(MlKemProfile::MlKem512, 3, 2, true, 2026);
    assert!(!tampered.fo_reencap_matched);
    assert!(tampered.fo_implicit_rejection_used);
    assert!(!tampered.decapsulation_exact);
    assert_ne!(tampered.sender_shared_secret_hex, tampered.receiver_shared_secret_hex);

    // Rejection-sampled uniform_random stays strictly within [0, q) and ML-DSA challenge has exact weight tau
    let mut rng = DeterministicRng::from_seed(909);
    let u = RingPoly::uniform_random(256, &mut rng);
    assert!(u.coeffs.iter().all(|&c| (0..ML_KEM_Q).contains(&c)));
    let c = sample_sparse_challenge(16, 8, &mut rng);
    assert_eq!(c.iter().filter(|&&x| x != 0).count(), 8);
    assert!(c.iter().all(|&x| x == -1 || x == 0 || x == 1));
}

#[test]
fn hotkey_navigation_hub_toggle_and_module_filter() {
    let tmp_db = std::env::temp_dir().join(format!("quantacrypt_hotkeys_{}.sqlite3", std::process::id()));
    let _ = std::fs::remove_file(&tmp_db);
    let ctx = eframe::egui::Context::default();
    let mut app = QuantaCryptApp::new(tmp_db.clone(), true, Some(ModuleId::I1DoubleSlit));
    assert_eq!(app.stage, AppStage::ModuleWorkspace);
    assert_eq!(app.ws.active_module, ModuleId::I1DoubleSlit);

    let key_evt = |key: eframe::egui::Key, pressed: bool| eframe::egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: eframe::egui::Modifiers::NONE,
    };
    let step_evts = |ctx: &eframe::egui::Context, app: &mut QuantaCryptApp, events: Vec<eframe::egui::Event>| {
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1320.0, 840.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |c| app.ui_step(c));
    };

    step_evts(&ctx, &mut app, vec![key_evt(eframe::egui::Key::ArrowRight, true), key_evt(eframe::egui::Key::ArrowRight, false)]);
    assert_eq!(app.ws.active_module, ModuleId::I2MachZehnder);

    step_evts(&ctx, &mut app, vec![key_evt(eframe::egui::Key::ArrowLeft, true), key_evt(eframe::egui::Key::ArrowLeft, false)]);
    assert_eq!(app.ws.active_module, ModuleId::I1DoubleSlit);

    step_evts(&ctx, &mut app, vec![key_evt(eframe::egui::Key::H, true), key_evt(eframe::egui::Key::H, false)]);
    assert_eq!(app.stage, AppStage::CurriculumHub);
    step_evts(&ctx, &mut app, vec![key_evt(eframe::egui::Key::H, true), key_evt(eframe::egui::Key::H, false)]);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    assert!(QuantaCryptApp::module_matches_query(ModuleId::C3MlKemLattice, "ml-kem"));
    assert!(!QuantaCryptApp::module_matches_query(ModuleId::I1DoubleSlit, "ml-kem"));

    let _ = std::fs::remove_file(&tmp_db);
}

#[test]
fn depolarizing_threshold_scorecard_crosses_surface_and_bb84_regimes() {
    let card = run_depolarizing_threshold_scorecard(1024, 2026);
    assert_eq!(card.rows.len(), 8);
    // Low noise p=0.002 is below both surface-code p_th=0.010 and BB84 11% QBER threshold
    let low = &card.rows[0];
    assert!(low.below_surface_threshold);
    assert!(low.surface_d7_fidelity > low.surface_d5_fidelity);
    assert!(low.surface_d5_fidelity > low.surface_d3_fidelity);
    assert!(low.bb84_secure);
    assert!(low.e91_bell_violated);

    // High noise p=0.160 exceeds both surface-code threshold and BB84 QBER threshold
    let high = card.rows.last().expect("last row");
    assert!(!high.below_surface_threshold);
    assert!(!high.bb84_secure);

    let json = card.to_json_pretty().expect("serialize scorecard json");
    let decoded: quantacrypt_studio::qkd::DepolarizingThresholdScorecard =
        serde_json::from_str(&json).expect("roundtrip scorecard json");
    assert_eq!(decoded.rows.len(), 8);

    let csv = card.to_csv();
    assert_eq!(csv.lines().count(), 9);
    assert!(csv.contains("surface_d7_fidelity"));
    assert!(csv.contains("bb84_shor_preskill_rate"));
}

#[test]
fn ctrl_k_palette_searches_modules_openqasm_presets_and_exports() {
    let entries = build_palette_entries();
    assert!(entries.len() >= 30);

    let pqc_hits = search_palette_entries(&entries, "ml-kem", 5);
    assert!(pqc_hits
        .iter()
        .any(|e| matches!(e.action, PaletteAction::OpenModule(ModuleId::C3MlKemLattice))));

    let qudit_hits = search_palette_entries(&entries, "d1", 5);
    assert!(qudit_hits
        .iter()
        .any(|e| matches!(e.action, PaletteAction::OpenModule(ModuleId::D1QuditWeylLab))));

    let qasm_hits = search_palette_entries(&entries, "ghz", 5);
    assert!(qasm_hits
        .iter()
        .any(|e| matches!(e.action, PaletteAction::LoadQasmPreset("ghz4"))));

    let exp_hits = search_palette_entries(&entries, "threshold csv", 5);
    assert!(exp_hits
        .iter()
        .any(|e| matches!(e.action, PaletteAction::ExportThresholdCsv)));
}

#[test]
fn headless_gui_ctrl_k_opens_palette_loads_qasm_and_runs_threshold_sweep() {
    let tmp_db = std::env::temp_dir().join(format!("quantacrypt_ctrl_k_{}.sqlite3", std::process::id()));
    let _ = std::fs::remove_file(&tmp_db);
    let ctx = eframe::egui::Context::default();
    let mut app = QuantaCryptApp::new(tmp_db.clone(), true, Some(ModuleId::I1DoubleSlit));

    let send = |app: &mut QuantaCryptApp, key: eframe::egui::Key, mods: eframe::egui::Modifiers| {
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1320.0, 840.0),
            )),
            modifiers: mods,
            events: vec![eframe::egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw, |c| app.ui_step(c));
    };

    // Ctrl+K opens palette and prevents H from returning to Hub while open
    send(&mut app, eframe::egui::Key::K, eframe::egui::Modifiers::CTRL);
    assert!(app.cmd_palette_open);
    send(&mut app, eframe::egui::Key::H, eframe::egui::Modifiers::NONE);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    // Escape closes palette cleanly
    send(&mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
    assert!(!app.cmd_palette_open);

    // Palette actions load OpenQASM GHZ-4 and run depolarizing threshold sweep
    app.execute_palette_action(PaletteAction::LoadQasmPreset("ghz4"));
    assert_eq!(app.ws.active_module, ModuleId::Q2CircuitEntanglement);
    assert_eq!(app.ws.q2_circuit.num_qubits, 4);

    app.execute_palette_action(PaletteAction::RunThresholdSweep);
    assert!(app.show_threshold_modal);
    assert_eq!(app.last_threshold_scorecard.as_ref().expect("card").rows.len(), 8);

    // Escape dismisses threshold modal before returning to Hub
    send(&mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
    assert!(!app.show_threshold_modal);
    assert_eq!(app.stage, AppStage::ModuleWorkspace);

    // Palette actions also search and trigger FIPS 204 ML-DSA parameter sweep
    let entries = build_palette_entries();
    assert!(search_palette_entries(&entries, "ml-dsa", 5)
        .iter()
        .any(|e| matches!(e.action, PaletteAction::RunMlDsaSweep)));
    app.execute_palette_action(PaletteAction::RunMlDsaSweep);
    assert!(app.show_ml_dsa_modal);
    assert_eq!(app.last_ml_dsa_scorecard.as_ref().expect("ml-dsa").rows.len(), 4);
    send(&mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
    assert!(!app.show_ml_dsa_modal);

    // Palette actions also search and trigger FIPS 203 ML-KEM parameter sweep
    assert!(search_palette_entries(&entries, "ml-kem", 5)
        .iter()
        .any(|e| matches!(e.action, PaletteAction::RunMlKemSweep)));
    app.execute_palette_action(PaletteAction::RunMlKemSweep);
    assert!(app.show_ml_kem_modal);
    assert_eq!(app.last_ml_kem_scorecard.as_ref().expect("ml-kem").rows.len(), 4);
    send(&mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
    assert!(!app.show_ml_kem_modal);

    let _ = std::fs::remove_file(&tmp_db);
}

#[test]
fn fips_204_ml_dsa_parameter_sweep_verifies_rejection_bounds_and_exports() {
    let card = run_ml_dsa_parameter_sweep(256, false, 2026);
    assert_eq!(card.rows.len(), 4);
    assert_eq!(card.rows[1].profile, MlDsaProfile::MlDsa44);
    assert_eq!(card.rows[1].gamma1, 1 << 17);
    assert_eq!(card.rows[1].tau, 39);
    assert_eq!(card.rows[2].profile, MlDsaProfile::MlDsa65);
    assert_eq!(card.rows[2].gamma1, 1 << 19);
    assert_eq!(card.rows[2].tau, 49);
    assert_eq!(card.rows[3].profile, MlDsaProfile::MlDsa87);
    assert_eq!(card.rows[3].tau, 60);

    for r in &card.rows {
        assert!(r.merkle_lamport_valid);
        assert!(r.max_accepted_inf_norm < r.safe_inf_bound);
        assert!(r.theoretical_acceptance_rate > 0.0 && r.theoretical_acceptance_rate < 1.0);
        assert!(r.empirical_acceptance_rate > 0.0 && r.empirical_acceptance_rate <= 1.0);
    }

    let tampered = run_ml_dsa_profile_lab(MlDsaProfile::MlDsa44, 64, true, 2026);
    assert!(!tampered.merkle_lamport_valid);

    let json = card.to_json_pretty().expect("serialize ml-dsa json");
    let parsed: MlDsaParameterScorecard =
        serde_json::from_str(&json).expect("roundtrip ml-dsa json");
    assert_eq!(parsed.rows.len(), 4);

    let csv = card.to_csv();
    assert_eq!(csv.lines().count(), 5);
    assert!(csv.contains("ML-DSA-44"));
    assert!(csv.contains("ML-DSA-65"));
    assert!(csv.contains("ML-DSA-87"));
}

#[test]
fn fips_203_ml_kem_parameter_sweep_verifies_margins_and_fo_rejection() {
    let card = run_ml_kem_parameter_sweep(None, true, 2026);
    assert_eq!(card.rows.len(), 4);
    assert_eq!(card.rows[1].profile, MlKemProfile::MlKem512);
    assert_eq!((card.rows[1].ek_bytes, card.rows[1].ct_bytes), (800, 768));
    assert_eq!(card.rows[2].profile, MlKemProfile::MlKem768);
    assert_eq!((card.rows[2].ek_bytes, card.rows[2].ct_bytes), (1184, 1088));
    assert_eq!(card.rows[3].profile, MlKemProfile::MlKem1024);
    assert_eq!((card.rows[3].ek_bytes, card.rows[3].ct_bytes), (1568, 1568));

    for r in &card.rows {
        assert!(r.decapsulation_exact);
        assert!(r.fo_reencap_matched);
        assert!(r.fo_tamper_rejected);
        assert!(r.decision_margin_ratio > 0.5 && r.decision_margin_ratio <= 1.0);
    }

    let json = card.to_json_pretty().expect("serialize ml-kem json");
    let parsed: MlKemParameterScorecard =
        serde_json::from_str(&json).expect("roundtrip ml-kem json");
    assert_eq!(parsed.rows.len(), 4);

    let csv = card.to_csv();
    assert_eq!(csv.lines().count(), 5);
    assert!(csv.contains("ML-KEM-512"));
    assert!(csv.contains("ML-KEM-768"));
    assert!(csv.contains("ML-KEM-1024"));
}

#[test]
fn finite_key_qkd_audit_converges_monotonically_and_rejects_above_shor_preskill_bound() {
    use quantacrypt_studio::qkd::{run_finite_key_qkd_audit, FiniteKeyQkdAudit};

    let audit = run_finite_key_qkd_audit(0.03, 1e-10);
    assert_eq!(audit.rows.len(), 7);
    assert!(audit.ideal_shor_preskill_rate > audit.realistic_asymptotic_rate);
    assert!(audit.realistic_asymptotic_rate > 0.50);
    assert!(audit.min_sifted_block_for_positive_key.is_some());

    // Serfling fluctuation shrinks monotonically and finite-key rate approaches asymptotic rate as N grows
    for pair in audit.rows.windows(2) {
        assert!(pair[1].serfling_mu < pair[0].serfling_mu);
        assert!(pair[1].finite_key_rate >= pair[0].finite_key_rate);
        assert!(pair[1].e91_bell_z_score > pair[0].e91_bell_z_score);
    }
    let largest = audit.rows.last().expect("largest block row");
    assert!(largest.finite_secret_key_bits > 0);
    assert!(largest.asymptotic_rate_ratio > 0.70);
    assert!(largest.e91_expected_chsh_s > 2.5);
    assert!(largest.e91_bell_z_score > 10.0);

    // Above 11% QBER, finite-key extraction must yield 0 secret bits at all block sizes
    let insecure = run_finite_key_qkd_audit(0.12, 1e-10);
    assert_eq!(insecure.ideal_shor_preskill_rate, 0.0);
    assert_eq!(insecure.min_sifted_block_for_positive_key, None);
    assert!(insecure.rows.iter().all(|r| r.finite_secret_key_bits == 0));

    let json = audit.to_json_pretty().expect("serialize finite-key json");
    let parsed: FiniteKeyQkdAudit =
        serde_json::from_str(&json).expect("roundtrip finite-key json");
    assert_eq!(parsed.rows.len(), 7);
    let csv = audit.to_csv();
    assert_eq!(csv.lines().count(), 8);
    assert!(csv.contains("sifted_block_size,pe_sample_bits"));
}

#[test]
fn fault_tolerant_resource_audit_verifies_surface_code_scaling_and_bk15_distillation() {
    use quantacrypt_studio::cryptanalysis::{
        run_ft_resource_audit, FaultTolerantResourceAudit, FtWorkloadPreset,
    };

    let audit = run_ft_resource_audit(None, 0.01);
    assert_eq!(audit.rows.len(), 20); // 4 workloads x 5 physical error rates

    let rsa = run_ft_resource_audit(Some(FtWorkloadPreset::Rsa2048Shor), 0.01);
    assert_eq!(rsa.rows.len(), 5);
    // Higher physical error rate requires non-decreasing code distance and total physical qubits
    for pair in rsa.rows.windows(2) {
        assert!(pair[0].below_threshold && pair[1].below_threshold);
        assert!(pair[1].code_distance_d >= pair[0].code_distance_d);
        assert!(pair[1].total_physical_qubits >= pair[0].total_physical_qubits);
        assert_eq!(pair[0].phys_qubits_per_logical, 2 * (pair[0].code_distance_d as u64).pow(2));
        assert!(pair[0].bk15_distillation_rounds >= 1);
    }

    let json = audit.to_json_pretty().expect("serialize ft audit json");
    let parsed: FaultTolerantResourceAudit =
        serde_json::from_str(&json).expect("roundtrip ft audit json");
    assert_eq!(parsed.rows.len(), 20);
    let csv = audit.to_csv();
    assert_eq!(csv.lines().count(), 21);
    assert!(csv.contains("rsa2048"));
    assert!(csv.contains("femoco"));
}

#[test]
fn open_system_channel_audit_verifies_choi_fidelity_concurrence_and_esd_thresholds() {
    use quantacrypt_studio::density::{
        entanglement_of_formation, run_open_system_channel_audit, NoiseChannelKind,
        OpenSystemChannelAudit,
    };

    // 1-sided audit across all 5 Kraus channels (5 x 8 = 40 rows)
    let audit = run_open_system_channel_audit(None, false);
    assert_eq!(audit.summaries.len(), 5);
    assert_eq!(audit.rows.len(), 40);

    for r in &audit.rows {
        let expected_f_avg = (2.0 * r.choi_entanglement_fidelity + 1.0) / 3.0;
        assert!(
            (r.average_gate_fidelity - expected_f_avg).abs() < 1e-12,
            "Horodecki identity violated for {}: got {}, expected {}",
            r.channel_code,
            r.average_gate_fidelity,
            expected_f_avg
        );
        assert!((0.0..=1.0).contains(&r.wootters_concurrence));
        assert!((r.entanglement_of_formation_ebits - entanglement_of_formation(r.wootters_concurrence)).abs() < 1e-12);
    }

    // 1-sided Depolarizing: F_e(p) = 1 - 3p/4, C(p) = max(0, 1 - 3p/2) -> ESD at p = 2/3
    let depol_1 = run_open_system_channel_audit(Some(NoiseChannelKind::Depolarizing), false);
    let esd_1 = depol_1.summaries[0]
        .esd_threshold_p
        .expect("1-sided depolarizing must exhibit ESD");
    assert!(
        (esd_1 - (2.0 / 3.0)).abs() < 1e-3,
        "Expected 1-sided depolarizing ESD at 2/3, got {esd_1}"
    );
    let row_p20 = depol_1
        .rows
        .iter()
        .find(|r| (r.noise_param_p - 0.20).abs() < 1e-9)
        .expect("p=0.20 row");
    assert!((row_p20.choi_entanglement_fidelity - 0.85).abs() < 1e-6);
    assert!((row_p20.wootters_concurrence - 0.70).abs() < 1e-6);

    // 2-sided Depolarizing: ESD at p = 1 - 1/sqrt(3) ~= 0.42265
    let depol_2 = run_open_system_channel_audit(Some(NoiseChannelKind::Depolarizing), true);
    let esd_2 = depol_2.summaries[0]
        .esd_threshold_p
        .expect("2-sided depolarizing must exhibit ESD");
    let expected_esd_2 = 1.0 - (1.0 / 3.0_f64).sqrt();
    assert!(
        (esd_2 - expected_esd_2).abs() < 1e-3,
        "Expected 2-sided depolarizing ESD at {expected_esd_2:.5}, got {esd_2:.5}"
    );

    // Phase damping on |Phi+> decays asymptotically: C(p) = sqrt(1 - p) (1-sided), no ESD < 1
    let t2_1 = run_open_system_channel_audit(Some(NoiseChannelKind::PhaseDampingT2), false);
    assert!(t2_1.summaries[0].esd_threshold_p.is_none());
    let t2_p35 = t2_1
        .rows
        .iter()
        .find(|r| (r.noise_param_p - 0.35).abs() < 1e-9)
        .expect("p=0.35 row");
    assert!((t2_p35.wootters_concurrence - (0.65_f64).sqrt()).abs() < 1e-6);

    // Amplitude damping anti-degradability threshold: I_c(p=0.50) == 0.0, I_c(p=0.10) > 0.0
    let t1_1 = run_open_system_channel_audit(Some(NoiseChannelKind::AmplitudeDampingT1), false);
    let t1_p10 = t1_1.rows.iter().find(|r| (r.noise_param_p - 0.10).abs() < 1e-9).expect("p=0.10");
    let t1_p50 = t1_1.rows.iter().find(|r| (r.noise_param_p - 0.50).abs() < 1e-9).expect("p=0.50");
    assert!(t1_p10.coherent_info_qubits > 0.4);
    assert!(t1_p50.coherent_info_qubits < 1e-9);

    // JSON & CSV roundtrips
    let json = audit.to_json_pretty().expect("serialize channel audit json");
    let parsed: OpenSystemChannelAudit =
        serde_json::from_str(&json).expect("roundtrip channel audit json");
    assert_eq!(parsed.rows.len(), 40);
    let csv = audit.to_csv();
    assert_eq!(csv.lines().count(), 41);
    assert!(csv.contains("choi_fe,avg_gate_fid"));

    // Palette integration check
    let entries = build_palette_entries();
    assert!(search_palette_entries(&entries, "channel esd", 5)
        .iter()
        .any(|e| matches!(e.action, PaletteAction::RunChannelAudit)));
}

#[test]
fn quantum_repeater_audit_verifies_bbpssw_fixed_point_plob_bound_and_crossover() {
    use quantacrypt_studio::qkd::{
        bbpssw_purify_step, plob_repeaterless_bound_bits, run_quantum_repeater_audit,
        QuantumRepeaterAudit,
    };

    // Exact BBPSSW fixed point at F = 0.5 (p_succ = 5/9, F_out = 0.5)
    let (f_half, p_half) = bbpssw_purify_step(0.5);
    assert!((f_half - 0.5).abs() < 1e-12);
    assert!((p_half - (5.0 / 9.0)).abs() < 1e-12);

    // Strictly improves fidelity when 0.5 < F < 1.0 (e.g., F = 0.80 -> F' > 0.80)
    let (f_imp, p_imp) = bbpssw_purify_step(0.80);
    assert!(f_imp > 0.80 && f_imp < 1.0);
    assert!(p_imp > 0.5 && p_imp < 1.0);

    // Exact PLOB repeaterless bound at 50 km (eta = 0.1) and 500 km (eta = 1e-10, via ln_1p)
    let plob_50 = plob_repeaterless_bound_bits(50.0, 0.20);
    let expected_50 = -(0.9_f64.log2());
    assert!((plob_50 - expected_50).abs() < 1e-12);
    let plob_500 = plob_repeaterless_bound_bits(500.0, 0.20);
    let expected_500 = 1e-10 / std::f64::consts::LN_2;
    assert!(
        ((plob_500 - expected_500) / expected_500).abs() < 1e-8,
        "PLOB ln_1p precision check failed at 500 km: got {plob_500:e}, expected {expected_500:e}"
    );

    // Full multi-hop audit: short link below PLOB, long link beats PLOB by orders of magnitude
    let audit = run_quantum_repeater_audit(0.96, 1, 50.0, 0.20);
    assert_eq!(audit.rows.len(), 10);
    assert!(
        audit.plob_crossover_km.is_some_and(|d| (100.0..=400.0).contains(&d)),
        "Expected PLOB crossover in 100..400 km, got {:?}",
        audit.plob_crossover_km
    );
    let r50 = &audit.rows[0];
    let r600 = audit
        .rows
        .iter()
        .find(|r| (r.total_distance_km - 600.0).abs() < 1e-6)
        .expect("600 km row");
    assert!(!r50.beats_plob_bound);
    assert!(r600.beats_plob_bound);
    assert!(r600.optimal_segments_n >= 4);
    assert!(r600.gain_over_plob > 1e4);

    // JSON & CSV roundtrips
    let json = audit.to_json_pretty().expect("serialize repeater json");
    let parsed: QuantumRepeaterAudit =
        serde_json::from_str(&json).expect("roundtrip repeater json");
    assert_eq!(parsed.rows.len(), 10);
    let csv = audit.to_csv();
    assert_eq!(csv.lines().count(), 11);
    assert!(csv.contains("plob_bound_bits,repeater_key_rate_bits,gain_over_plob"));

    // Palette integration check
    let entries = build_palette_entries();
    assert!(search_palette_entries(&entries, "repeater plob", 5)
        .iter()
        .any(|e| matches!(e.action, PaletteAction::RunRepeaterAudit)));
}
