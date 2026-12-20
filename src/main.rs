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

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

use clap::{Parser, Subcommand};
use eframe::egui;
use quantacrypt_studio::cryptanalysis::{
    run_ft_resource_audit, run_grover_key_search, run_shor_cryptanalysis, FtWorkloadPreset,
};
use quantacrypt_studio::curriculum::ModuleId;
use quantacrypt_studio::density::{run_open_system_channel_audit, NoiseChannelKind};
use quantacrypt_studio::gui::{render_headless_screenshot, QuantaCryptApp};
use quantacrypt_studio::icon::app_icon_data;
use quantacrypt_studio::pqc_lattice::{
    run_ml_dsa_parameter_sweep, run_ml_dsa_profile_lab, run_ml_kem_parameter_sweep,
    run_ml_kem_profile_sweep_row, MlDsaProfile, MlKemParameterScorecard, MlKemProfile,
};
use quantacrypt_studio::qkd::{
    run_depolarizing_threshold_scorecard, run_finite_key_qkd_audit, run_quantum_repeater_audit,
    simulate_b92, simulate_bb84, simulate_e91,
};
use quantacrypt_studio::qudit::{run_qudit_lab, QuditPreset};
use quantacrypt_studio::statevector::{QuantumCircuit, Statevector};
use std::fs;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "quantacrypt-studio",
    version = "2.2.0",
    about = "Native safe-Rust quantum simulation & cryptography learning workstation (GUI + headless CLI)"
)]
struct Cli {
    /// Launch directly into the active module workspace, skipping the 6-group (23-module) Curriculum Hub
    #[arg(long)]
    skip_hub: bool,

    /// Open a specific curriculum module by code or slug (e.g. q1, q2-circuit, d1-qudit, k1-bb84, c1-shor, c3-ml-kem)
    #[arg(long)]
    module: Option<String>,

    /// Path to SQLite WAL workset save database
    #[arg(long, default_value = "quantacrypt_worksets.sqlite3")]
    db: PathBuf,

    /// Render a 1600x1000 offscreen GPU PNG screenshot to this path and exit
    #[arg(long)]
    headless_screenshot: Option<PathBuf>,

    /// View preset for `--headless-screenshot` (1 = I1DoubleSlit, 2 = K1Bb84Qkd, 3 = C3MlKemLattice, 4 = Q2CircuitEntanglement)
    #[arg(long, default_value_t = 1)]
    screenshot_view: u8,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Parse and simulate an OpenQASM 2.0 file headlessly, printing probabilities and entanglement entropy
    RunQasm {
        /// Path to `.qasm` circuit file
        path: PathBuf,
        /// Number of projective Z-basis measurement shots
        #[arg(long, default_value_t = 1024)]
        shots: usize,
        /// Deterministic RNG seed
        #[arg(long, default_value_t = 2026)]
        seed: u64,
        /// Optional path to write structured JSON circuit & measurement report
        #[arg(long)]
        json_out: Option<PathBuf>,
    },
    /// Run headless Quantum Key Distribution simulation (`bb84`, `e91`, or `b92`)
    SimulateQkd {
        #[arg(long, default_value = "bb84")]
        protocol: String,
        #[arg(long, default_value_t = 2048)]
        pulses: usize,
        #[arg(long, default_value_t = 0.0)]
        eve: f64,
        #[arg(long, default_value_t = 2026)]
        seed: u64,
        /// Optional path to write structured JSON QKD simulation report
        #[arg(long)]
        json_out: Option<PathBuf>,
    },
    /// Run Shor's coherent quantum period-finding and RSA semiprime factorization
    ShorFactor {
        #[arg(long, default_value_t = 35)]
        modulus: u64,
        #[arg(long, default_value_t = 2)]
        base: u64,
        #[arg(long, default_value_t = 8)]
        counting_qubits: usize,
    },
    /// Run Grover's amplitude amplification key-recovery benchmark
    GroverSearch {
        #[arg(long, default_value_t = 8)]
        key_bits: usize,
        #[arg(long, default_value_t = 173)]
        secret_key: usize,
        #[arg(long)]
        iterations: Option<usize>,
    },
    /// Run NIST FIPS 203 ML-KEM negacyclic polynomial ring encapsulation/decapsulation & FO noise sweep
    MlKemDemo {
        /// Profile: `ped16`, `512`, `768`, `1024`, or `all`
        #[arg(long, default_value = "768")]
        profile: String,
        /// Optional CBD_eta1 override (defaults to FIPS 203 Table 2: eta1=3 for 512, eta1=2 for 768/1024)
        #[arg(long)]
        eta: Option<usize>,
        /// Verify Fujisaki-Okamoto (FO) implicit rejection on tampered ciphertexts
        #[arg(long)]
        tamper: bool,
        #[arg(long, default_value_t = 2026)]
        seed: u64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run high-dimensional qudit (`d = 2..8`) entanglement & QKD capacity benchmark
    QuditBench {
        #[arg(long, default_value_t = 4)]
        dimension: usize,
    },
    /// Run QKD & rotated surface-code depolarizing-noise threshold sweep & fidelity scorecard
    ThresholdSweep {
        #[arg(long, default_value_t = 1024)]
        pulses: usize,
        #[arg(long, default_value_t = 2026)]
        seed: u64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run NIST FIPS 204 ML-DSA (44/65/87) Fiat-Shamir with Aborts rejection-sampling lab
    MlDsaDemo {
        /// Profile: `ped16`, `44`, `65`, `87`, or `all`
        #[arg(long, default_value = "all")]
        profile: String,
        /// Signing trial attempts per profile
        #[arg(long, default_value_t = 512)]
        trials: usize,
        /// Test tampered message detection on Merkle-Lamport authentication
        #[arg(long)]
        tamper: bool,
        #[arg(long, default_value_t = 2026)]
        seed: u64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run Tomamichel-Scarani-Renner finite-key BB84 secret-key & E91 CHSH Bell margin audit
    QkdFiniteKey {
        /// Observed Quantum Bit Error Rate (0.0 .. 0.15)
        #[arg(long, default_value_t = 0.03)]
        qber: f64,
        /// Composable secrecy parameter epsilon_sec (default 1e-10)
        #[arg(long, default_value_t = 1e-10)]
        eps_sec: f64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run Rotated Surface Code & Bravyi-Kitaev 15-to-1 Magic-State Distillation resource budget audit
    FtResourceAudit {
        /// Workload preset: all, rsa2048, ecc256, aes128, or femoco
        #[arg(long, default_value = "all")]
        workload: String,
        /// Target total logical failure probability epsilon (default 0.01)
        #[arg(long, default_value_t = 0.01)]
        eps: f64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run Choi-Jamiołkowski channel fidelity, coherent information & Wootters concurrence / ESD audit
    ChannelAudit {
        /// Channel filter: all, t1, t2, depol, bitflip, or phaseflip
        #[arg(long, default_value = "all")]
        channel: String,
        /// Apply symmetric two-sided noise (E x E) to both qubits of the Bell pair
        #[arg(long)]
        two_sided: bool,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run BDCZ multi-hop quantum repeater, BBPSSW purification & PLOB repeaterless bound audit
    RepeaterAudit {
        /// Elementary link Werner fidelity F0 (0.55 .. 0.999)
        #[arg(long, default_value_t = 0.96)]
        f0: f64,
        /// Number of BBPSSW purification rounds per elementary link (0..=3)
        #[arg(long, default_value_t = 1)]
        purify_rounds: usize,
        /// Quantum memory coherence time T2 in milliseconds
        #[arg(long, default_value_t = 50.0)]
        t2_ms: f64,
        /// Optical fiber attenuation in dB/km (SMF-28 1550 nm = 0.20)
        #[arg(long, default_value_t = 0.20)]
        alpha_db_km: f64,
        /// Output format: table, json, or csv
        #[arg(long, default_value = "table")]
        format: String,
        /// Optional path to write JSON or CSV output
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn attach_parent_console_if_cli() {
    if std::env::args_os().len() > 1 {
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        extern "system" {
            fn AttachConsole(dwProcessId: u32) -> i32;
        }
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    attach_parent_console_if_cli();

    let cli = Cli::parse();

    if let Some(cmd) = cli.command {
        match cmd {
            Commands::RunQasm { path, shots, seed, json_out } => {
                let shots = shots.max(1);
                let src = fs::read_to_string(&path)?;
                let circuit = QuantumCircuit::from_openqasm(&src)
                    .map_err(|e| format!("OpenQASM parse failure: {}", e))?;
                let sv = Statevector::execute_circuit(&circuit, None, seed);
                let ebits = sv.bipartite_entanglement_ebits(1);
                let counts = sv.sample_counts(shots, seed ^ 0x55AA);

                println!(
                    "Circuit: {} ({} qubits, {} operations)",
                    path.display(),
                    circuit.num_qubits,
                    circuit.ops.len()
                );
                println!("Bipartite Entanglement S(rho_0): {:.6} ebits", ebits);
                println!("Top Sampled Basis Outcomes ({} shots):", shots);
                let mut pairs: Vec<(usize, usize)> = counts.into_iter().collect();
                pairs.sort_by(|a, b| b.1.cmp(&a.1));
                for (idx, cnt) in pairs.iter().take(12) {
                    println!(
                        "  |{:0width$b}> : {:5} ({:6.2}%)",
                        idx,
                        cnt,
                        (*cnt as f64) * 100.0 / (shots as f64),
                        width = circuit.num_qubits
                    );
                }
                if let Some(out_path) = json_out {
                    let top_outcomes: Vec<serde_json::Value> = pairs
                        .iter()
                        .take(32)
                        .map(|&(idx, cnt)| {
                            serde_json::json!({
                                "bitstring": format!("{:0width$b}", idx, width = circuit.num_qubits),
                                "count": cnt,
                                "probability": (cnt as f64) / (shots as f64),
                            })
                        })
                        .collect();
                    let payload = serde_json::json!({
                        "circuit": path.display().to_string(),
                        "num_qubits": circuit.num_qubits,
                        "num_operations": circuit.ops.len(),
                        "shots": shots,
                        "seed": seed,
                        "bipartite_entanglement_ebits": ebits,
                        "top_outcomes": top_outcomes,
                    });
                    fs::write(&out_path, serde_json::to_string_pretty(&payload)?)?;
                    println!("Wrote OpenQASM JSON report to {}", out_path.display());
                }
            }
            Commands::SimulateQkd {
                protocol,
                pulses,
                eve,
                seed,
                json_out,
            } => match protocol.to_ascii_lowercase().as_str() {
                "bb84" => {
                    let rep = simulate_bb84(pulses, eve, 0.01, seed);
                    println!("=== BB84 Prepare-and-Measure QKD ===");
                    println!(
                        "Pulses: {} | Sifted: {} | QBER: {:.2}% | Shor-Preskill Rate: {:.4} | Secure: {}",
                        rep.total_pulses,
                        rep.sifted_len,
                        rep.observed_qber * 100.0,
                        rep.shor_preskill_rate,
                        rep.channel_secure
                    );
                    println!(
                        "Amplified Key ({} bits, identical={}): {}",
                        rep.final_amplified_key_bits, rep.keys_identical, rep.alice_final_key_hex
                    );
                    if let Some(out_path) = json_out {
                        fs::write(&out_path, serde_json::to_string_pretty(&rep)?)?;
                        println!("Wrote BB84 QKD JSON report to {}", out_path.display());
                    }
                }
                "e91" => {
                    let rep = simulate_e91(pulses, eve, 0.99, seed);
                    println!("=== E91 Entanglement CHSH QKD ===");
                    println!(
                        "Pairs: {} | Observed CHSH |S| = {:.4} (Bell Violated: {}) | Sifted QBER: {:.2}%",
                        rep.entangled_pairs,
                        rep.chsh_s_observed,
                        rep.bell_violated,
                        rep.sifted_qber * 100.0
                    );
                    if let Some(out_path) = json_out {
                        fs::write(&out_path, serde_json::to_string_pretty(&rep)?)?;
                        println!("Wrote E91 QKD JSON report to {}", out_path.display());
                    }
                }
                "b92" => {
                    let rep = simulate_b92(pulses, 45.0, eve, seed);
                    println!("=== B92 Non-Orthogonal Two-State QKD ===");
                    println!(
                        "Pulses: {} | Conclusive Sifted: {} ({:.2}%) | Observed QBER: {:.2}%",
                        rep.total_pulses,
                        rep.sifted_conclusive_len,
                        rep.theoretical_conclusive_rate * 100.0,
                        rep.observed_qber * 100.0
                    );
                    if let Some(out_path) = json_out {
                        fs::write(&out_path, serde_json::to_string_pretty(&rep)?)?;
                        println!("Wrote B92 QKD JSON report to {}", out_path.display());
                    }
                }
                other => {
                    return Err(format!("Unknown protocol '{}': expected bb84, e91, or b92", other).into());
                }
            },
            Commands::ShorFactor {
                modulus,
                base,
                counting_qubits,
            } => {
                let rep = run_shor_cryptanalysis(modulus, base, counting_qubits);
                println!("=== Shor Quantum Period-Finding & RSA Recovery ===");
                println!("{}", rep.explanation);
                println!(
                    "Quantum Period r = {} | Factors = {:?} | RSA Private d = {:?} | Plaintext {} -> Cipher {} -> Decrypted {:?}",
                    rep.quantum_period_r,
                    rep.recovered_factors,
                    rep.rsa_recovered_d,
                    rep.sample_plaintext_m,
                    rep.rsa_ciphertext_c,
                    rep.rsa_decrypted_m
                );
            }
            Commands::GroverSearch {
                key_bits,
                secret_key,
                iterations,
            } => {
                let probe = run_grover_key_search(key_bits, secret_key, 1);
                let k = iterations.unwrap_or(probe.optimal_iterations);
                let rep = run_grover_key_search(key_bits, secret_key, k);
                println!("=== Grover Symmetric Cipher Key Search ===");
                println!(
                    "Key Space N = {} | Optimal k = {} | Executed k = {} | Target Key #{} Prob = {:.2}%",
                    rep.search_space_n,
                    rep.optimal_iterations,
                    rep.selected_iterations,
                    rep.secret_key,
                    rep.target_success_prob * 100.0
                );
            }
            Commands::MlKemDemo {
                profile,
                eta,
                tamper,
                seed,
                format,
                out,
            } => {
                let card = match profile.to_ascii_lowercase().as_str() {
                    "all" => run_ml_kem_parameter_sweep(eta, tamper, seed),
                    other => {
                        let prof = match other {
                            "ped16" => MlKemProfile::Pedagogical16,
                            "512" | "ml-kem-512" => MlKemProfile::MlKem512,
                            "1024" | "ml-kem-1024" => MlKemProfile::MlKem1024,
                            _ => MlKemProfile::MlKem768,
                        };
                        MlKemParameterScorecard {
                            schema_version: "quantacrypt_ml_kem_scorecard_v1".to_string(),
                            seed,
                            tamper_checked: tamper,
                            rows: vec![run_ml_kem_profile_sweep_row(prof, eta, tamper, seed)],
                        }
                    }
                };
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => card.to_json_pretty()?,
                    "csv" => card.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== NIST FIPS 203 ML-KEM Decryption-Noise & FO Scorecard (tamper={}, seed={}) ===\n\
                             {:<11} {:>3} {:>4} {:>5} {:>6} {:>6} {:>7} {:>7} {:>6} {:>6}\n",
                            card.tamper_checked,
                            card.seed,
                            "Profile",
                            "Cat",
                            "(n,k)",
                            "eta1/2",
                            "ek(B)",
                            "ct(B)",
                            "Max|e|",
                            "Margin",
                            "Exact",
                            "FO_Rej"
                        );
                        for r in &card.rows {
                            buf.push_str(&format!(
                                "{:<11} {:>3} ({},{}) {:>2}/{:<2} {:>6} {:>6} {:>3}/{:<3} {:>6.1}% {:>6} {:>6}\n",
                                r.profile_code,
                                r.nist_category,
                                r.ring_n,
                                r.rank_k,
                                r.eta1,
                                r.eta2,
                                r.ek_bytes,
                                r.ct_bytes,
                                r.max_abs_decryption_noise,
                                r.quarter_q_decision_bound,
                                r.decision_margin_ratio * 100.0,
                                if r.decapsulation_exact { "YES" } else { "FAIL" },
                                if !card.tamper_checked {
                                    "SKIP"
                                } else if r.fo_tamper_rejected {
                                    "PASS"
                                } else {
                                    "FAIL"
                                }
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!("Unsupported format '{other}'; expected table, json, or csv").into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote ML-KEM scorecard ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::QuditBench { dimension } => {
                let rep = run_qudit_lab(dimension, QuditPreset::BellMaximallyEntangledPair, 0, 0);
                println!("=== High-Dimensional Qudit Benchmark ===");
                println!(
                    "Dimension d = {} | Entanglement = {:.4} ebits | Weyl Residual = {:.2e} | QKD Tolerated QBER ~ {:.1}%",
                    rep.dimension_d, rep.entanglement_ebits, rep.weyl_residual, rep.tolerated_qber_pct
                );
            }
            Commands::ThresholdSweep {
                pulses,
                seed,
                format,
                out,
            } => {
                let card = run_depolarizing_threshold_scorecard(pulses, seed);
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => card.to_json_pretty()?,
                    "csv" => card.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== QKD & Surface-Code Depolarizing-Noise Threshold Scorecard (pulses={}, seed={}) ===\n\
                             Surface p_th={:.3} | Max Sub-Threshold Surface p={:.3} | Max Secure BB84 p={:.3}\n\
                             {:<8} {:>8} {:>8} {:>6} {:>7} {:>8} {:>8} {:>8}\n",
                            card.pulses_per_point,
                            card.seed,
                            card.surface_code_threshold_p,
                            card.max_subthreshold_surface_noise_p,
                            card.max_secure_bb84_noise_p,
                            "Depol_p",
                            "BB84_QBER",
                            "SP_Rate",
                            "Sec",
                            "E91_|S|",
                            "SC_d3_F",
                            "SC_d5_F",
                            "SC_d7_F"
                        );
                        for r in &card.rows {
                            buf.push_str(&format!(
                                "{:<8.3} {:>7.2}% {:>8.4} {:>6} {:>7.3} {:>8.4} {:>8.4} {:>8.4}\n",
                                r.depolarizing_p,
                                r.bb84_qber * 100.0,
                                r.bb84_shor_preskill_rate,
                                if r.bb84_secure { "YES" } else { "NO" },
                                r.e91_chsh_s,
                                r.surface_d3_fidelity,
                                r.surface_d5_fidelity,
                                r.surface_d7_fidelity,
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!("Unsupported format '{other}'; expected table, json, or csv").into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote depolarizing threshold scorecard ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::MlDsaDemo {
                profile,
                trials,
                tamper,
                seed,
                format,
                out,
            } => {
                let card = match profile.to_ascii_lowercase().as_str() {
                    "ped16" => quantacrypt_studio::pqc_lattice::MlDsaParameterScorecard {
                        schema_version: "quantacrypt_ml_dsa_scorecard_v1".to_string(),
                        trials_per_profile: trials.clamp(64, 10_000),
                        tamper_tested: tamper,
                        seed,
                        rows: vec![run_ml_dsa_profile_lab(
                            MlDsaProfile::Pedagogical16,
                            trials,
                            tamper,
                            seed,
                        )],
                    },
                    "44" | "ml-dsa-44" => quantacrypt_studio::pqc_lattice::MlDsaParameterScorecard {
                        schema_version: "quantacrypt_ml_dsa_scorecard_v1".to_string(),
                        trials_per_profile: trials.clamp(64, 10_000),
                        tamper_tested: tamper,
                        seed,
                        rows: vec![run_ml_dsa_profile_lab(
                            MlDsaProfile::MlDsa44,
                            trials,
                            tamper,
                            seed,
                        )],
                    },
                    "65" | "ml-dsa-65" => quantacrypt_studio::pqc_lattice::MlDsaParameterScorecard {
                        schema_version: "quantacrypt_ml_dsa_scorecard_v1".to_string(),
                        trials_per_profile: trials.clamp(64, 10_000),
                        tamper_tested: tamper,
                        seed,
                        rows: vec![run_ml_dsa_profile_lab(
                            MlDsaProfile::MlDsa65,
                            trials,
                            tamper,
                            seed,
                        )],
                    },
                    "87" | "ml-dsa-87" => quantacrypt_studio::pqc_lattice::MlDsaParameterScorecard {
                        schema_version: "quantacrypt_ml_dsa_scorecard_v1".to_string(),
                        trials_per_profile: trials.clamp(64, 10_000),
                        tamper_tested: tamper,
                        seed,
                        rows: vec![run_ml_dsa_profile_lab(
                            MlDsaProfile::MlDsa87,
                            trials,
                            tamper,
                            seed,
                        )],
                    },
                    _ => run_ml_dsa_parameter_sweep(trials, tamper, seed),
                };
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => card.to_json_pretty()?,
                    "csv" => card.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== NIST FIPS 204 ML-DSA Rejection-Sampling Scorecard (trials={}, tamper={}, seed={}) ===\n\
                             {:<11} {:>4} {:>5} {:>8} {:>4} {:>4} {:>6} {:>9} {:>9} {:>8} {:>6}\n",
                            card.trials_per_profile,
                            card.tamper_tested,
                            card.seed,
                            "Profile",
                            "Cat",
                            "(k,l)",
                            "gamma1",
                            "eta",
                            "tau",
                            "beta",
                            "Th_Acc%",
                            "Emp_Acc%",
                            "Max|z|",
                            "ML_OK"
                        );
                        for r in &card.rows {
                            buf.push_str(&format!(
                                "{:<11} {:>4} ({},{}) {:>8} {:>4} {:>4} {:>6} {:>8.2}% {:>8.2}% {:>8} {:>6}\n",
                                r.profile_code,
                                r.nist_category,
                                r.matrix_k,
                                r.matrix_l,
                                r.gamma1,
                                r.eta,
                                r.tau,
                                r.beta,
                                r.theoretical_acceptance_rate * 100.0,
                                r.empirical_acceptance_rate * 100.0,
                                r.max_accepted_inf_norm,
                                if r.merkle_lamport_valid { "PASS" } else { "REJECT" }
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!("Unsupported format '{other}'; expected table, json, or csv").into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote ML-DSA rejection-sampling scorecard ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::QkdFiniteKey {
                qber,
                eps_sec,
                format,
                out,
            } => {
                let audit = run_finite_key_qkd_audit(qber, eps_sec);
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => audit.to_json_pretty()?,
                    "csv" => audit.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== Tomamichel-Scarani-Renner Finite-Key QKD Audit (QBER={:.2}%, eps_sec={:.1e}, f_EC={:.2}) ===\n\
                             Ideal Shor-Preskill Rate: {:.4} | Realistic Asymptotic Rate: {:.4} | Min N_sift (>0 key): {:?}\n\
                             {:>10} {:>8} {:>8} {:>9} {:>10} {:>8} {:>7} {:>7}\n",
                            audit.qber * 100.0,
                            audit.eps_sec,
                            audit.ec_efficiency_f,
                            audit.ideal_shor_preskill_rate,
                            audit.realistic_asymptotic_rate,
                            audit.min_sifted_block_for_positive_key,
                            "N_sift",
                            "Serf_mu",
                            "Q_upper",
                            "Key_Bits",
                            "Fin_Rate",
                            "Asymp%",
                            "CHSH_S",
                            "Bell_Z"
                        );
                        for r in &audit.rows {
                            buf.push_str(&format!(
                                "{:>10} {:>8.4} {:>8.4} {:>9} {:>10.5} {:>7.1}% {:>7.4} {:>7.1}\n",
                                r.sifted_block_size,
                                r.serfling_mu,
                                r.phase_qber_upper,
                                r.finite_secret_key_bits,
                                r.finite_key_rate,
                                r.asymptotic_rate_ratio * 100.0,
                                r.e91_expected_chsh_s,
                                r.e91_bell_z_score,
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!(
                            "Unsupported format '{other}'; expected table, json, or csv"
                        )
                        .into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote finite-key QKD audit ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::FtResourceAudit {
                workload,
                eps,
                format,
                out,
            } => {
                let filter = if workload.eq_ignore_ascii_case("all") {
                    None
                } else {
                    FtWorkloadPreset::from_arg(&workload)
                };
                let audit = run_ft_resource_audit(filter, eps);
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => audit.to_json_pretty()?,
                    "csv" => audit.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== Fault-Tolerant Surface-Code & Bravyi-Kitaev 15-to-1 Resource Audit (p_th={:.2}, eps={:.3}) ===\n\
                             {:>8} {:>8} {:>4} {:>7} {:>5} {:>8} {:>12} {:>10}\n",
                            audit.surface_threshold,
                            audit.target_logical_eps,
                            "Workload",
                            "p_phys",
                            "d*",
                            "2*d^2",
                            "BK15",
                            "RawT/T",
                            "TotalPhysQ",
                            "Hours"
                        );
                        for r in &audit.rows {
                            buf.push_str(&format!(
                                "{:>8} {:>8.4} {:>4} {:>7} {:>5} {:>8} {:>12} {:>10.2}\n",
                                r.workload_code,
                                r.physical_error_rate,
                                r.code_distance_d,
                                r.phys_qubits_per_logical,
                                r.bk15_distillation_rounds,
                                r.raw_t_states_per_distilled,
                                r.total_physical_qubits,
                                r.est_runtime_hours,
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!(
                            "Unsupported format '{other}'; expected table, json, or csv"
                        )
                        .into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote fault-tolerant resource audit ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::ChannelAudit {
                channel,
                two_sided,
                format,
                out,
            } => {
                let filter = if channel.eq_ignore_ascii_case("all") {
                    None
                } else {
                    NoiseChannelKind::from_arg(&channel)
                };
                let audit = run_open_system_channel_audit(filter, two_sided);
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => audit.to_json_pretty()?,
                    "csv" => audit.to_csv(),
                    "table" => {
                        let mut buf = format!(
                            "=== Open-System Channel Capacity, Choi Fidelity & Wootters Concurrence Audit (two_sided={}) ===\n",
                            audit.two_sided_noise
                        );
                        for s in &audit.summaries {
                            buf.push_str(&format!(
                                "  [{:<9}] {:<38} | {}\n",
                                s.channel_code, s.channel_label, s.regime
                            ));
                        }
                        buf.push_str(&format!(
                            "{:>9} {:>6} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}\n",
                            "Channel", "p", "Choi_Fe", "F_avg", "S(J)", "I_c(q)", "Conc", "EoF"
                        ));
                        for r in &audit.rows {
                            buf.push_str(&format!(
                                "{:>9} {:>6.2} {:>8.4} {:>8.4} {:>8.4} {:>8.4} {:>8.4} {:>8.4}\n",
                                r.channel_code,
                                r.noise_param_p,
                                r.choi_entanglement_fidelity,
                                r.average_gate_fidelity,
                                r.choi_entropy_bits,
                                r.coherent_info_qubits,
                                r.wootters_concurrence,
                                r.entanglement_of_formation_ebits,
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!(
                            "Unsupported format '{other}'; expected table, json, or csv"
                        )
                        .into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote open-system channel audit ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
            Commands::RepeaterAudit {
                f0,
                purify_rounds,
                t2_ms,
                alpha_db_km,
                format,
                out,
            } => {
                let audit = run_quantum_repeater_audit(f0, purify_rounds, t2_ms, alpha_db_km);
                let text = match format.to_ascii_lowercase().as_str() {
                    "json" => audit.to_json_pretty()?,
                    "csv" => audit.to_csv(),
                    "table" => {
                        let cross = audit
                            .plob_crossover_km
                            .map(|d| format!("{d:.0} km"))
                            .unwrap_or_else(|| "None".to_string());
                        let mut buf = format!(
                            "=== BDCZ Multi-Hop Quantum Repeater, BBPSSW Purification & PLOB Bound Audit ===\n\
                             F0={:.3} | BBPSSW rounds={} | T2={:.1} ms | alpha={:.2} dB/km | PLOB Crossover={}\n\
                             {:>7} {:>4} {:>7} {:>7} {:>7} {:>7} {:>11} {:>11} {:>9} {:>5}\n",
                            audit.elementary_fidelity_f0,
                            audit.bbpssw_purify_rounds,
                            audit.memory_t2_ms,
                            audit.fiber_alpha_db_km,
                            cross,
                            "Dist_km",
                            "N*",
                            "F_link",
                            "F_end",
                            "QBER",
                            "CHSH_S",
                            "C_PLOB",
                            "R_rep",
                            "Gain",
                            ">PLOB"
                        );
                        for r in &audit.rows {
                            buf.push_str(&format!(
                                "{:>7.0} {:>4} {:>7.4} {:>7.4} {:>7.4} {:>7.3} {:>11.3e} {:>11.3e} {:>9.2e} {:>5}\n",
                                r.total_distance_km,
                                r.optimal_segments_n,
                                r.link_fidelity_post_purify,
                                r.end_to_end_fidelity,
                                r.end_to_end_qber,
                                r.end_to_end_chsh_s,
                                r.plob_bound_bits,
                                r.repeater_key_rate_bits,
                                r.gain_over_plob,
                                if r.beats_plob_bound { "YES" } else { "no" },
                            ));
                        }
                        buf
                    }
                    other => {
                        return Err(format!(
                            "Unsupported format '{other}'; expected table, json, or csv"
                        )
                        .into());
                    }
                };
                if let Some(path) = out {
                    fs::write(&path, &text)?;
                    println!(
                        "Wrote quantum repeater & PLOB audit ({format}) to {}",
                        path.display()
                    );
                } else {
                    println!("{text}");
                }
            }
        }
        return Ok(());
    }

    if let Some(out_path) = cli.headless_screenshot {
        render_headless_screenshot(cli.db, &out_path, cli.screenshot_view)?;
        return Ok(());
    }

    let initial_mod = match &cli.module {
        Some(slug) => Some(
            ModuleId::from_slug(slug)
                .ok_or_else(|| format!("Unrecognized module code or slug '{}'", slug))?,
        ),
        None => None,
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([960.0, 640.0])
            .with_icon(std::sync::Arc::new(app_icon_data()))
            .with_title("QuantaCrypt Studio v2.2.0 — Quantum Simulation & Cryptography Workstation"),
        ..Default::default()
    };

    let db_path = cli.db.clone();
    let skip_hub = cli.skip_hub;
    eframe::run_native(
        "QuantaCrypt Studio",
        native_options,
        Box::new(move |_cc| Ok(Box::new(QuantaCryptApp::new(db_path, skip_hub, initial_mod)))),
    )
    .map_err(|e| format!("GUI window error: {}", e).into())
}
