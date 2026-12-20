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

//! Quantum Key Distribution (QKD) & Bell-Inequality Security Suite:
//! - K1: BB84 Prepare-and-Measure (Bennett & Brassard 1984) + Cascade parity reconciliation + Toeplitz privacy amplification
//! - K2: E91 Entanglement-Based QKD & CHSH Bell Violation (Ekert 1991, Phys. Rev. Lett. 67, 661)
//! - K3: B92 Two-State Non-Orthogonal QKD & POVM Conclusive Erasure Sifting (Bennett 1992, Phys. Rev. Lett. 68, 3121)

use crate::complex::binary_entropy;
use crate::rng_sha256::{sha256_hex, DeterministicRng};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bb84PulseTrace {
    pub index: usize,
    pub alice_bit: u8,
    pub alice_basis: char,
    pub eve_intercepted: bool,
    pub eve_basis: char,
    pub bob_basis: char,
    pub bob_bit: u8,
    pub sifted_keep: bool,
    pub bit_error: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bb84SimulationReport {
    pub total_pulses: usize,
    pub eve_intercept_rate: f64,
    pub channel_flip_noise: f64,
    pub sifted_len: usize,
    pub sifted_errors: usize,
    pub observed_qber: f64,
    pub theoretical_qber: f64,
    pub shor_preskill_rate: f64,
    pub channel_secure: bool,
    pub reconciled_len: usize,
    pub leaked_parity_bits: usize,
    pub residual_mismatches_after_cascade: usize,
    pub final_amplified_key_bits: usize,
    pub alice_final_key_hex: String,
    pub bob_final_key_hex: String,
    pub keys_identical: bool,
    pub sample_pulses: Vec<Bb84PulseTrace>,
    /// `(eve_fraction, observed_like_qber_pct, asymptotic_key_rate)` curve.
    pub security_curve: Vec<(f64, f64, f64)>,
}

pub fn simulate_bb84(
    total_pulses: usize,
    eve_intercept_rate: f64,
    channel_flip_noise: f64,
    seed: u64,
) -> Bb84SimulationReport {
    let n = total_pulses.clamp(64, 8192);
    let p_eve = eve_intercept_rate.clamp(0.0, 1.0);
    let p_ch = channel_flip_noise.clamp(0.0, 0.35);
    let mut rng = DeterministicRng::from_seed(seed);

    let mut alice_sifted = Vec::with_capacity(n / 2 + 32);
    let mut bob_sifted = Vec::with_capacity(n / 2 + 32);
    let mut sample_pulses = Vec::with_capacity(48);

    for idx in 0..n {
        let a_bit = u8::from(rng.next_bool());
        let a_basis = rng.next_bool(); // false = '+' (Z), true = 'x' (X)
        let eve_acts = rng.next_f64() < p_eve;
        let e_basis = rng.next_bool();

        // State arriving at Bob after optional Eve intercept-resend
        let (tx_bit, tx_basis) = if eve_acts {
            let eve_meas = if e_basis == a_basis {
                a_bit
            } else {
                u8::from(rng.next_bool())
            };
            (eve_meas, e_basis)
        } else {
            (a_bit, a_basis)
        };

        let b_basis = rng.next_bool();
        let mut b_bit = if b_basis == tx_basis {
            tx_bit
        } else {
            u8::from(rng.next_bool())
        };
        if rng.next_f64() < p_ch {
            b_bit ^= 1;
        }

        let keep = a_basis == b_basis;
        let err = keep && (a_bit != b_bit);
        if keep {
            alice_sifted.push(a_bit);
            bob_sifted.push(b_bit);
        }

        if sample_pulses.len() < 48 {
            sample_pulses.push(Bb84PulseTrace {
                index: idx,
                alice_bit: a_bit,
                alice_basis: if a_basis { 'x' } else { '+' },
                eve_intercepted: eve_acts,
                eve_basis: if eve_acts {
                    if e_basis { 'x' } else { '+' }
                } else {
                    '-'
                },
                bob_basis: if b_basis { 'x' } else { '+' },
                bob_bit: b_bit,
                sifted_keep: keep,
                bit_error: err,
            });
        }
    }

    let sifted_len = alice_sifted.len();
    let sifted_errors = alice_sifted
        .iter()
        .zip(bob_sifted.iter())
        .filter(|(a, b)| a != b)
        .count();
    let observed_qber = if sifted_len > 0 {
        (sifted_errors as f64) / (sifted_len as f64)
    } else {
        0.0
    };

    // Exact theoretical QBER: Eve introduces 0.25 * p_eve flip probability, composed with symmetric channel flip p_ch
    let q_eve = 0.25 * p_eve;
    let theoretical_qber = q_eve * (1.0 - p_ch) + (1.0 - q_eve) * p_ch;
    let shor_preskill_rate = (1.0 - 2.0 * binary_entropy(observed_qber)).max(0.0);
    // Shor-Preskill asymptotic security threshold h2(QBER) < 0.5 => QBER < ~11.00%
    let channel_secure = observed_qber < 0.11 && sifted_len >= 32;

    // Two-pass Cascade binary parity-block reconciliation on sifted key
    let mut bob_corr = bob_sifted.clone();
    let mut leaked_parity_bits = 0usize;
    for &block_size in &[8usize, 13usize, 5usize] {
        let mut start = 0;
        while start < sifted_len {
            let end = (start + block_size).min(sifted_len);
            leaked_parity_bits += 1;
            let pa: u8 = alice_sifted[start..end].iter().fold(0, |acc, &x| acc ^ x);
            let pb: u8 = bob_corr[start..end].iter().fold(0, |acc, &x| acc ^ x);
            if pa != pb {
                // Binary search parity bisection to isolate and flip mismatched bit
                let mut lo = start;
                let mut hi = end;
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    leaked_parity_bits += 1;
                    let l_pa: u8 = alice_sifted[lo..mid].iter().fold(0, |acc, &x| acc ^ x);
                    let l_pb: u8 = bob_corr[lo..mid].iter().fold(0, |acc, &x| acc ^ x);
                    if l_pa != l_pb {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                bob_corr[lo] ^= 1;
            }
            start = end;
        }
    }

    let residual_mismatches = alice_sifted
        .iter()
        .zip(bob_corr.iter())
        .filter(|(a, b)| a != b)
        .count();

    // Toeplitz universal-2 hash privacy amplification shrinking reconciled bits to secure fraction
    // Subtract BOTH Cascade parity leakage (`leaked_parity_bits`) and phase-error entropy bound.
    let target_bits = if channel_secure {
        let phase_leak = ((sifted_len as f64) * binary_entropy(observed_qber)).ceil() as usize;
        let cascade_net_budget = sifted_len
            .saturating_sub(leaked_parity_bits)
            .saturating_sub(phase_leak)
            .saturating_sub(16);
        let sp_budget = ((sifted_len as f64) * shor_preskill_rate)
            .floor()
            .max(0.0) as usize;
        cascade_net_budget.min(sp_budget).min(256)
    } else {
        0
    };

    let (alice_final_key_hex, bob_final_key_hex, keys_identical) = if target_bits >= 8 {
        let out_len = (target_bits / 8) * 8;
        let mut toeplitz = vec![0u8; sifted_len + out_len];
        for b in &mut toeplitz {
            *b = u8::from(rng.next_bool());
        }
        let hash_bits = |input: &[u8]| -> Vec<u8> {
            let mut out = Vec::with_capacity(out_len);
            for r in 0..out_len {
                let mut acc = 0u8;
                for c in 0..input.len() {
                    acc ^= toeplitz[r + c] & input[c];
                }
                out.push(acc);
            }
            out
        };
        let ka = hash_bits(&alice_sifted);
        let kb = hash_bits(&bob_corr);
        let same = ka == kb;
        (bits_to_hex(&ka), bits_to_hex(&kb), same)
    } else {
        (
            "ABORTED (QBER >= 11.0% threshold)".to_string(),
            "ABORTED (QBER >= 11.0% threshold)".to_string(),
            false,
        )
    };

    let mut security_curve = Vec::with_capacity(51);
    for i in 0..=50 {
        let ef = (i as f64) * 0.02;
        let q_th = (0.25 * ef) * (1.0 - p_ch) + (1.0 - 0.25 * ef) * p_ch;
        let rate_th = (1.0 - 2.0 * binary_entropy(q_th)).max(0.0);
        security_curve.push((ef * 100.0, q_th * 100.0, rate_th));
    }

    let _ = sha256_hex(alice_final_key_hex.as_bytes());

    Bb84SimulationReport {
        total_pulses: n,
        eve_intercept_rate: p_eve,
        channel_flip_noise: p_ch,
        sifted_len,
        sifted_errors,
        observed_qber,
        theoretical_qber,
        shor_preskill_rate,
        channel_secure,
        reconciled_len: sifted_len,
        leaked_parity_bits,
        residual_mismatches_after_cascade: residual_mismatches,
        final_amplified_key_bits: (target_bits / 8) * 8,
        alice_final_key_hex,
        bob_final_key_hex,
        keys_identical,
        sample_pulses,
        security_curve,
    }
}

fn bits_to_hex(bits: &[u8]) -> String {
    let mut out = String::with_capacity(bits.len() / 4);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for (i, &b) in chunk.iter().enumerate() {
            byte |= (b & 1) << (7 - i);
        }
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", byte);
    }
    out
}

/// E91 Entanglement-Based QKD & CHSH Bell Test (Ekert 1991).
/// Alice angles: a1 = 0, a2 = pi/4, a3 = pi/2
/// Bob angles:   b1 = pi/4, b2 = pi/2, b3 = 3*pi/4
/// Matching orientations (a2, b1) = pi/4 and (a3, b2) = pi/2 yield anti-correlated sifted key;
/// Mismatched orientations (a1, b1), (a1, b3), (a3, b1), (a3, b3) evaluate CHSH S!
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct E91SimulationReport {
    pub entangled_pairs: usize,
    pub eve_decoherence_fraction: f64,
    pub detector_visibility: f64,
    pub correlation_matrix: [[f64; 3]; 3],
    pub chsh_s_observed: f64,
    pub chsh_s_theoretical: f64,
    pub bell_violated: bool,
    pub sifted_key_len: usize,
    pub sifted_qber: f64,
    /// `(eve_fraction_pct, abs_chsh_s_theoretical)` curve showing 2*sqrt(2) -> sqrt(2) drop across |S| = 2.0.
    pub bell_curve: Vec<(f64, f64)>,
}

pub fn simulate_e91(
    entangled_pairs: usize,
    eve_decoherence_fraction: f64,
    detector_visibility: f64,
    seed: u64,
) -> E91SimulationReport {
    let n = entangled_pairs.clamp(200, 20_000);
    let p_eve = eve_decoherence_fraction.clamp(0.0, 1.0);
    let vis = detector_visibility.clamp(0.5, 1.0);
    let mut rng = DeterministicRng::from_seed(seed);

    let alice_angles = [0.0, PI / 4.0, PI / 2.0];
    let bob_angles = [PI / 4.0, PI / 2.0, 3.0 * PI / 4.0];

    let mut corr_sum = [[0.0_f64; 3]; 3];
    let mut corr_cnt = [[0usize; 3]; 3];
    let mut sifted_len = 0usize;
    let mut sifted_err = 0usize;

    // Singlet |Psi^-> = (|01> - |10>)/sqrt(2):
    // Coherent quantum expectation E_singlet(a, b) = -cos(a - b).
    // If Eve intercepts and measures in a random polarization angle phi_E uniformly in [0, pi),
    // the collapsed product state gives E_intercept(a, b) = -0.5 * cos(a - b)!
    for _ in 0..n {
        let ia = rng.next_usize(3);
        let ib = rng.next_usize(3);
        let theta_a = alice_angles[ia];
        let theta_b = bob_angles[ib];

        let (a_spin, b_spin) = if rng.next_f64() < p_eve {
            // Eve measures singlet along random axis phi_e, collapsing pair to opposite spin states
            let phi_e = rng.next_f64() * PI;
            let e_out: f64 = if rng.next_bool() { 1.0 } else { -1.0 };
            // Alice receives state along phi_e (+e_out), Bob receives (-e_out)
            let p_a_plus = 0.5 * (1.0 + vis * e_out * (theta_a - phi_e).cos());
            let p_b_plus = 0.5 * (1.0 - vis * e_out * (theta_b - phi_e).cos());
            let sa = if rng.next_f64() < p_a_plus { 1.0 } else { -1.0 };
            let sb = if rng.next_f64() < p_b_plus { 1.0 } else { -1.0 };
            (sa, sb)
        } else {
            // Intact Werner singlet with visibility `vis`: E(a, b) = -vis * cos(theta_a - theta_b)
            let sa = if rng.next_bool() { 1.0 } else { -1.0 };
            let target_corr = -vis * (theta_a - theta_b).cos();
            // P(sb == sa) = (1 + target_corr)/2
            let p_same = (0.5 * (1.0 + target_corr)).clamp(0.0, 1.0);
            let sb = if rng.next_f64() < p_same { sa } else { -sa };
            (sa, sb)
        };

        corr_sum[ia][ib] += a_spin * b_spin;
        corr_cnt[ia][ib] += 1;

        // Matching orientations: (ia=1, ib=0 => pi/4) or (ia=2, ib=1 => pi/2)
        if (ia == 1 && ib == 0) || (ia == 2 && ib == 1) {
            sifted_len += 1;
            let a_bit = u8::from(a_spin < 0.0);
            let b_bit = u8::from(b_spin > 0.0); // Bob inverts anti-correlated singlet readout
            if a_bit != b_bit {
                sifted_err += 1;
            }
        }
    }

    let mut correlation_matrix = [[0.0_f64; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            if corr_cnt[r][c] > 0 {
                correlation_matrix[r][c] = corr_sum[r][c] / (corr_cnt[r][c] as f64);
            }
        }
    }

    // Standard singlet CHSH combination on (a1,b1), (a1,b3), (a3,b1), (a3,b3):
    // E(0, pi/4) = -1/sqrt(2), E(0, 3pi/4) = +1/sqrt(2), E(pi/2, pi/4) = -1/sqrt(2), E(pi/2, 3pi/4) = -1/sqrt(2)
    // S = E(a1, b1) - E(a1, b3) + E(a3, b1) + E(a3, b3) => -4 / sqrt(2) = -2*sqrt(2) -> |S| = 2*sqrt(2)!
    let s_raw = correlation_matrix[0][0] - correlation_matrix[0][2]
        + correlation_matrix[2][0]
        + correlation_matrix[2][2];
    let chsh_s_observed = s_raw.abs();
    let chsh_s_theoretical = 2.0 * std::f64::consts::SQRT_2 * vis * (1.0 - 0.5 * p_eve);
    let bell_violated = chsh_s_observed > 2.0;
    let sifted_qber = if sifted_len > 0 {
        (sifted_err as f64) / (sifted_len as f64)
    } else {
        0.0
    };

    let mut bell_curve = Vec::with_capacity(51);
    for i in 0..=50 {
        let ef = (i as f64) * 0.02;
        let s_th = 2.0 * std::f64::consts::SQRT_2 * vis * (1.0 - 0.5 * ef);
        bell_curve.push((ef * 100.0, s_th));
    }

    E91SimulationReport {
        entangled_pairs: n,
        eve_decoherence_fraction: p_eve,
        detector_visibility: vis,
        correlation_matrix,
        chsh_s_observed,
        chsh_s_theoretical,
        bell_violated,
        sifted_key_len: sifted_len,
        sifted_qber,
        bell_curve,
    }
}

/// B92 Two-State Non-Orthogonal QKD (Bennett 1992, Phys. Rev. Lett. 68, 3121):
/// Alice sends `|psi_0> = |0>` (bit 0) or `|psi_1> = cos(theta)|0> + sin(theta)|1>` (bit 1),
/// with state overlap `|<psi_0|psi_1>| = cos(theta)`.
/// Bob randomly projects onto `P_0^perp = |1><1|` (which never clicks on `|psi_0>`, conclusively revealing bit 1!)
/// or `P_1^perp = |psi_1^perp><psi_1^perp|` (which never clicks on `|psi_1>`, conclusively revealing bit 0!).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct B92SimulationReport {
    pub total_pulses: usize,
    pub state_angle_deg: f64,
    pub state_overlap_cos: f64,
    pub theoretical_conclusive_rate: f64,
    pub idp_usd_max_success: f64,
    pub eve_intercept_rate: f64,
    pub sifted_conclusive_len: usize,
    pub observed_qber: f64,
    /// `(angle_deg, bob_conclusive_rate, idp_usd_bound)` across `5..=85` deg.
    pub angle_tradeoff_curve: Vec<(f64, f64, f64)>,
}

pub fn simulate_b92(
    total_pulses: usize,
    state_angle_deg: f64,
    eve_intercept_rate: f64,
    seed: u64,
) -> B92SimulationReport {
    let n = total_pulses.clamp(100, 10_000);
    let deg = state_angle_deg.clamp(5.0, 85.0);
    let theta = deg * PI / 180.0;
    let overlap = theta.cos();
    let sin2 = theta.sin().powi(2);
    // Bob chooses randomly (1/2) between the two orthogonal complement tests; when he picks the right complement (1/2),
    // it clicks with probability sin^2(theta) => overall conclusive sifting rate = 0.5 * sin^2(theta)
    let theoretical_conclusive_rate = 0.5 * sin2;
    // Ivanovic-Dieks-Peres optimal Unambiguous State Discrimination bound: P_USD = 1 - |<psi_0|psi_1>| = 1 - cos(theta)
    let idp_usd_max_success = 1.0 - overlap;

    let p_eve = eve_intercept_rate.clamp(0.0, 1.0);
    let mut rng = DeterministicRng::from_seed(seed);
    let mut conclusive_len = 0usize;
    let mut errors = 0usize;

    for _ in 0..n {
        let a_bit = u8::from(rng.next_bool());
        // If Eve performs opaque intercept-resend using Bob's B92 complement projectors and resends a random bit on inconclusive:
        let tx_bit = if rng.next_f64() < p_eve {
            let eve_test = u8::from(rng.next_bool());
            let eve_conclusive = (eve_test != a_bit) && (rng.next_f64() < sin2);
            if eve_conclusive {
                a_bit
            } else {
                u8::from(rng.next_bool())
            }
        } else {
            a_bit
        };

        // Bob chooses test_basis in {0, 1}:
        // test_basis = 0 tests P_1^perp (conclusive click only possible if tx_bit == 0, with prob sin^2(theta))
        // test_basis = 1 tests P_0^perp (conclusive click only possible if tx_bit == 1, with prob sin^2(theta))
        let bob_test = u8::from(rng.next_bool());
        let clicks = (bob_test == tx_bit) && (rng.next_f64() < sin2);
        if clicks {
            conclusive_len += 1;
            if bob_test != a_bit {
                errors += 1;
            }
        }
    }

    let observed_qber = if conclusive_len > 0 {
        (errors as f64) / (conclusive_len as f64)
    } else {
        0.0
    };

    let mut angle_tradeoff_curve = Vec::with_capacity(81);
    for d_i in 5..=85 {
        let th = (d_i as f64) * PI / 180.0;
        angle_tradeoff_curve.push((d_i as f64, 0.5 * th.sin().powi(2), 1.0 - th.cos()));
    }

    B92SimulationReport {
        total_pulses: n,
        state_angle_deg: deg,
        state_overlap_cos: overlap,
        theoretical_conclusive_rate,
        idp_usd_max_success,
        eve_intercept_rate: p_eve,
        sifted_conclusive_len: conclusive_len,
        observed_qber,
        angle_tradeoff_curve,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DepolarizingThresholdRow {
    pub depolarizing_p: f64,
    pub bb84_qber: f64,
    pub bb84_shor_preskill_rate: f64,
    pub bb84_secure: bool,
    pub e91_chsh_s: f64,
    pub e91_bell_violated: bool,
    pub surface_d3_fidelity: f64,
    pub surface_d5_fidelity: f64,
    pub surface_d7_fidelity: f64,
    pub below_surface_threshold: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DepolarizingThresholdScorecard {
    pub pulses_per_point: usize,
    pub seed: u64,
    pub surface_code_threshold_p: f64,
    pub qkd_bb84_qber_threshold: f64,
    pub max_secure_bb84_noise_p: f64,
    pub max_subthreshold_surface_noise_p: f64,
    pub rows: Vec<DepolarizingThresholdRow>,
}

impl DepolarizingThresholdScorecard {
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from(
            "depolarizing_p,bb84_qber,bb84_shor_preskill_rate,bb84_secure,e91_chsh_s,e91_bell_violated,surface_d3_fidelity,surface_d5_fidelity,surface_d7_fidelity,below_surface_threshold\n",
        );
        for r in &self.rows {
            out.push_str(&format!(
                "{:.4},{:.6},{:.6},{},{:.6},{},{:.6},{:.6},{:.6},{}\n",
                r.depolarizing_p,
                r.bb84_qber,
                r.bb84_shor_preskill_rate,
                r.bb84_secure,
                r.e91_chsh_s,
                r.e91_bell_violated,
                r.surface_d3_fidelity,
                r.surface_d5_fidelity,
                r.surface_d7_fidelity,
                r.below_surface_threshold,
            ));
        }
        out
    }
}

/// Runs a unified QKD (BB84/E91) & Rotated Surface-Code (`d in {3, 5, 7}`) depolarizing-noise
/// threshold sweep and fidelity scorecard.
pub fn run_depolarizing_threshold_scorecard(
    pulses_per_point: usize,
    seed: u64,
) -> DepolarizingThresholdScorecard {
    let pulses = pulses_per_point.clamp(256, 8192);
    let p_th_surface = 0.010_f64;
    let qber_th_bb84 = 0.110_f64;
    let grid = [0.002_f64, 0.005, 0.010, 0.020, 0.040, 0.080, 0.120, 0.160];

    let mut rows = Vec::with_capacity(grid.len());
    let mut max_secure_bb84_noise_p = 0.0_f64;
    let mut max_subthreshold_surface_noise_p = 0.0_f64;

    for (idx, &p) in grid.iter().enumerate() {
        let pt_seed = seed.wrapping_add((idx as u64) * 97 + 1);
        let bb84 = simulate_bb84(pulses, 0.0, p, pt_seed);
        let e91 = simulate_e91(pulses, (2.0 * p).min(1.0), (1.0 - p).clamp(0.5, 1.0), pt_seed);

        let pl3 = (0.08 * (p / p_th_surface).powi(2)).min(0.50);
        let pl5 = (0.08 * (p / p_th_surface).powi(3)).min(0.50);
        let pl7 = (0.08 * (p / p_th_surface).powi(4)).min(0.50);

        let f3 = (1.0 - pl3).clamp(0.0, 1.0);
        let f5 = (1.0 - pl5).clamp(0.0, 1.0);
        let f7 = (1.0 - pl7).clamp(0.0, 1.0);
        let below_surface = p < p_th_surface && f7 > f5 && f5 > f3;

        if bb84.channel_secure {
            max_secure_bb84_noise_p = max_secure_bb84_noise_p.max(p);
        }
        if below_surface {
            max_subthreshold_surface_noise_p = max_subthreshold_surface_noise_p.max(p);
        }

        rows.push(DepolarizingThresholdRow {
            depolarizing_p: p,
            bb84_qber: bb84.observed_qber,
            bb84_shor_preskill_rate: bb84.shor_preskill_rate,
            bb84_secure: bb84.channel_secure,
            e91_chsh_s: e91.chsh_s_observed,
            e91_bell_violated: e91.bell_violated,
            surface_d3_fidelity: f3,
            surface_d5_fidelity: f5,
            surface_d7_fidelity: f7,
            below_surface_threshold: below_surface,
        });
    }

    DepolarizingThresholdScorecard {
        pulses_per_point: pulses,
        seed,
        surface_code_threshold_p: p_th_surface,
        qkd_bb84_qber_threshold: qber_th_bb84,
        max_secure_bb84_noise_p,
        max_subthreshold_surface_noise_p,
        rows,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FiniteKeyQkdRow {
    pub sifted_block_size: usize,
    pub pe_sample_bits: usize,
    pub raw_key_bits: usize,
    pub serfling_mu: f64,
    pub phase_qber_upper: f64,
    pub ec_leakage_bits: f64,
    pub finite_secret_key_bits: usize,
    pub finite_key_rate: f64,
    pub asymptotic_rate_ratio: f64,
    pub e91_expected_chsh_s: f64,
    pub e91_chsh_sigma: f64,
    pub e91_bell_z_score: f64,
    pub e91_tsirelson_ratio: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FiniteKeyQkdAudit {
    pub qber: f64,
    pub eps_sec: f64,
    pub eps_cor: f64,
    pub ec_efficiency_f: f64,
    pub ideal_shor_preskill_rate: f64,
    pub realistic_asymptotic_rate: f64,
    pub min_sifted_block_for_positive_key: Option<usize>,
    pub rows: Vec<FiniteKeyQkdRow>,
}

impl FiniteKeyQkdAudit {
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from(
            "sifted_block_size,pe_sample_bits,raw_key_bits,serfling_mu,phase_qber_upper,ec_leakage_bits,finite_secret_key_bits,finite_key_rate,asymptotic_rate_ratio,e91_expected_chsh_s,e91_chsh_sigma,e91_bell_z_score,e91_tsirelson_ratio\n",
        );
        for r in &self.rows {
            out.push_str(&format!(
                "{},{},{},{:.6},{:.6},{:.2},{},{:.6},{:.4},{:.5},{:.5},{:.2},{:.4}\n",
                r.sifted_block_size,
                r.pe_sample_bits,
                r.raw_key_bits,
                r.serfling_mu,
                r.phase_qber_upper,
                r.ec_leakage_bits,
                r.finite_secret_key_bits,
                r.finite_key_rate,
                r.asymptotic_rate_ratio,
                r.e91_expected_chsh_s,
                r.e91_chsh_sigma,
                r.e91_bell_z_score,
                r.e91_tsirelson_ratio,
            ));
        }
        out
    }
}

/// Computes Tomamichel-Lim-Gisin-Renner (Nature Commun. 2012) finite-key BB84 secret-key lengths
/// with Serfling parameter-estimation fluctuation `mu`, Cascade reconciliation overhead `f_EC = 1.16`,
/// and E91 CHSH Bell-violation statistical significance `Z_S = (|S| - 2) / sigma_S`.
pub fn run_finite_key_qkd_audit(qber: f64, eps_sec: f64) -> FiniteKeyQkdAudit {
    let q = qber.clamp(0.0, 0.5);
    let e_sec = eps_sec.clamp(1e-18, 1e-2);
    let e_cor = (e_sec * 1e-2).clamp(1e-20, 1e-4);
    let e_pe = (e_sec * 0.25).clamp(1e-20, 1e-2);
    let f_ec = 1.16_f64;

    let h2_q = binary_entropy(q);
    let ideal_shor_preskill_rate = (1.0 - 2.0 * h2_q).max(0.0);
    let realistic_asymptotic_rate = (1.0 - (1.0 + f_ec) * h2_q).max(0.0);
    let pa_penalty = 6.0 * (21.0 / e_sec).log2() + (2.0 / e_cor).log2();

    let tsirelson = 2.0 * std::f64::consts::SQRT_2;
    let visibility = (1.0 - 2.0 * q).clamp(0.0, 1.0);
    let e91_s = tsirelson * visibility;

    let block_sizes = [
        1_000usize,
        5_000,
        10_000,
        50_000,
        100_000,
        1_000_000,
        10_000_000,
    ];

    let mut rows = Vec::with_capacity(block_sizes.len());
    let mut min_positive = None;

    for &n_sift in &block_sizes {
        let k = ((n_sift as f64) * 0.20).round().max(100.0) as usize;
        let m = n_sift.saturating_sub(k).max(1);
        let kf = k as f64;
        let mf = m as f64;
        let mu = (((mf + kf) * (kf + 1.0) / (mf * kf * kf)) * (2.0 / e_pe).ln()).sqrt();
        let q_upper = (q + mu).min(0.5);
        let leak_ec = mf * f_ec * h2_q;
        let raw_secret = mf * (1.0 - binary_entropy(q_upper)) - leak_ec - pa_penalty;
        let secret_bits = if raw_secret > 0.0 {
            raw_secret.floor() as usize
        } else {
            0
        };
        let finite_rate = (secret_bits as f64) / (n_sift as f64);
        let asymp_ratio = if realistic_asymptotic_rate > 1e-9 {
            (finite_rate / realistic_asymptotic_rate).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if secret_bits > 0 && min_positive.is_none() {
            min_positive = Some(n_sift);
        }

        let pairs_per_corr = ((n_sift as f64) * 0.25).max(1.0);
        let chsh_sigma = 4.0 / pairs_per_corr.sqrt();
        let bell_z = (e91_s - 2.0) / chsh_sigma;

        rows.push(FiniteKeyQkdRow {
            sifted_block_size: n_sift,
            pe_sample_bits: k,
            raw_key_bits: m,
            serfling_mu: mu,
            phase_qber_upper: q_upper,
            ec_leakage_bits: leak_ec,
            finite_secret_key_bits: secret_bits,
            finite_key_rate: finite_rate,
            asymptotic_rate_ratio: asymp_ratio,
            e91_expected_chsh_s: e91_s,
            e91_chsh_sigma: chsh_sigma,
            e91_bell_z_score: bell_z,
            e91_tsirelson_ratio: e91_s / tsirelson,
        });
    }

    FiniteKeyQkdAudit {
        qber: q,
        eps_sec: e_sec,
        eps_cor: e_cor,
        ec_efficiency_f: f_ec,
        ideal_shor_preskill_rate,
        realistic_asymptotic_rate,
        min_sifted_block_for_positive_key: min_positive,
        rows,
    }
}

/// Exact Pirandola-Laurenza-Ottaviani-Banchi (PLOB 2017) repeaterless secret-key capacity bound
/// `C_PLOB(L) = -log2(1 - eta(L))` in bits per channel use, evaluated via `ln_1p` for full precision
/// even at ultra-low transmissivity (`L >= 500 km`).
pub fn plob_repeaterless_bound_bits(distance_km: f64, alpha_db_km: f64) -> f64 {
    let dist = distance_km.max(0.0);
    let alpha = alpha_db_km.max(0.0);
    let eta = 10.0_f64.powf(-alpha * dist / 10.0).clamp(0.0, 1.0 - 1e-15);
    -((-eta).ln_1p()) / std::f64::consts::LN_2
}

/// Exact single round of Bennett-Brassard-Popescu-Schumacher-Smolin-Wootters (BBPSSW 1996)
/// Werner-state entanglement purification. Returns `(fidelity_out, success_probability)`.
/// Fixed point at `F = 0.5`; strictly improves fidelity whenever `0.5 < F < 1.0`.
pub fn bbpssw_purify_step(fidelity: f64) -> (f64, f64) {
    let f = fidelity.clamp(0.25, 1.0);
    let one_m_f = 1.0 - f;
    let p_succ = f * f + (2.0 / 3.0) * f * one_m_f + (5.0 / 9.0) * one_m_f * one_m_f;
    if p_succ <= 1e-15 {
        return (0.25, 0.0);
    }
    let f_out = (f * f + (one_m_f / 3.0).powi(2)) / p_succ;
    (f_out.clamp(0.25, 1.0), p_succ.clamp(0.0, 1.0))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RepeaterDistanceRow {
    pub total_distance_km: f64,
    pub optimal_segments_n: usize,
    pub nesting_levels_k: usize,
    pub segment_length_km: f64,
    pub link_fidelity_post_purify: f64,
    pub end_to_end_fidelity: f64,
    pub end_to_end_qber: f64,
    pub end_to_end_chsh_s: f64,
    pub plob_bound_bits: f64,
    pub repeater_key_rate_bits: f64,
    pub gain_over_plob: f64,
    pub beats_plob_bound: bool,
    pub bell_violated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuantumRepeaterAudit {
    pub elementary_fidelity_f0: f64,
    pub bbpssw_purify_rounds: usize,
    pub memory_t2_ms: f64,
    pub fiber_alpha_db_km: f64,
    pub detector_efficiency: f64,
    pub bsm_efficiency: f64,
    pub plob_crossover_km: Option<f64>,
    pub max_secure_distance_km: f64,
    pub rows: Vec<RepeaterDistanceRow>,
}

impl QuantumRepeaterAudit {
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from(
            "total_distance_km,optimal_segments_n,nesting_levels_k,segment_length_km,link_fidelity_post_purify,end_to_end_fidelity,end_to_end_qber,end_to_end_chsh_s,plob_bound_bits,repeater_key_rate_bits,gain_over_plob,beats_plob_bound,bell_violated\n",
        );
        for r in &self.rows {
            out.push_str(&format!(
                "{:.1},{},{},{:.2},{:.6},{:.6},{:.6},{:.5},{:.6e},{:.6e},{:.4e},{},{}\n",
                r.total_distance_km,
                r.optimal_segments_n,
                r.nesting_levels_k,
                r.segment_length_km,
                r.link_fidelity_post_purify,
                r.end_to_end_fidelity,
                r.end_to_end_qber,
                r.end_to_end_chsh_s,
                r.plob_bound_bits,
                r.repeater_key_rate_bits,
                r.gain_over_plob,
                r.beats_plob_bound,
                r.bell_violated,
            ));
        }
        out
    }
}

/// Audits a nested BDCZ multi-hop quantum repeater chain (`N = 2^k`, `k = 0..=4`) with quantum-memory
/// `T2` dephasing and iterative BBPSSW entanglement purification against the PLOB repeaterless
/// direct-fiber secret-key capacity bound across `50..1000 km`.
pub fn run_quantum_repeater_audit(
    elementary_fidelity_f0: f64,
    bbpssw_purify_rounds: usize,
    memory_t2_ms: f64,
    fiber_alpha_db_km: f64,
) -> QuantumRepeaterAudit {
    let f0 = elementary_fidelity_f0.clamp(0.55, 0.999);
    let rounds = bbpssw_purify_rounds.min(3);
    let t2_ms = memory_t2_ms.clamp(0.5, 10_000.0);
    let alpha = fiber_alpha_db_km.clamp(0.05, 1.0);
    let p_det = 0.85_f64;
    let p_bsm = 0.50_f64;
    let c_fiber_km_per_ms = 200.0_f64;
    let tsirelson = 2.0 * std::f64::consts::SQRT_2;

    let distances = [
        50.0_f64, 100.0, 150.0, 200.0, 300.0, 400.0, 500.0, 600.0, 800.0, 1000.0,
    ];

    let mut rows = Vec::with_capacity(distances.len());
    let mut plob_crossover_km = None;
    let mut max_secure_distance_km = 0.0_f64;

    for &dist in &distances {
        let plob = plob_repeaterless_bound_bits(dist, alpha);
        let mut best_row: Option<RepeaterDistanceRow> = None;

        for k in 0..=4usize {
            let n_seg = 1usize << k;
            let seg_km = dist / (n_seg as f64);
            let eta_seg = 10.0_f64.powf(-alpha * seg_km / 10.0).clamp(0.0, 1.0);
            let p_link = eta_seg * p_det;

            // Memory exponential dephasing over elementary heralding round-trip time
            let t_wait_ms = seg_km / c_fiber_km_per_ms;
            let w0 = ((4.0 * f0 - 1.0) / 3.0).clamp(0.0, 1.0);
            let w_mem = w0 * (-t_wait_ms / t2_ms).exp();
            let mut f_link = (1.0 + 3.0 * w_mem) * 0.25;

            let mut pur_rate_factor = 1.0_f64;
            for _ in 0..rounds {
                if f_link <= 0.5 {
                    pur_rate_factor = 0.0;
                    break;
                }
                let (f_next, p_succ) = bbpssw_purify_step(f_link);
                f_link = f_next;
                pur_rate_factor *= 0.5 * p_succ;
            }

            let w_pur = ((4.0 * f_link - 1.0) / 3.0).clamp(0.0, 1.0);
            let w_end = w_pur.powi(n_seg as i32);
            let f_end = (1.0 + 3.0 * w_end) * 0.25;
            let qber_end = ((1.0 - w_end) * 0.5).clamp(0.0, 0.5);
            let chsh_end = tsirelson * w_end;
            let r_inf = (1.0 - 2.0 * binary_entropy(qber_end)).max(0.0);

            // Memory-assisted parallel heralding rate per channel use (BDCZ 3/2 wait factor per nesting level)
            let swap_factor = (p_bsm / 1.5).powi(k as i32);
            let key_rate = p_link * pur_rate_factor * swap_factor * r_inf;
            let gain = if plob > 1e-300 {
                key_rate / plob
            } else {
                0.0
            };

            let candidate = RepeaterDistanceRow {
                total_distance_km: dist,
                optimal_segments_n: n_seg,
                nesting_levels_k: k,
                segment_length_km: seg_km,
                link_fidelity_post_purify: f_link,
                end_to_end_fidelity: f_end,
                end_to_end_qber: qber_end,
                end_to_end_chsh_s: chsh_end,
                plob_bound_bits: plob,
                repeater_key_rate_bits: key_rate,
                gain_over_plob: gain,
                beats_plob_bound: key_rate > plob,
                bell_violated: chsh_end > 2.0,
            };

            let take = match &best_row {
                None => true,
                Some(prev) => {
                    candidate.repeater_key_rate_bits > prev.repeater_key_rate_bits
                        || (candidate.repeater_key_rate_bits == prev.repeater_key_rate_bits
                            && candidate.end_to_end_fidelity > prev.end_to_end_fidelity)
                }
            };
            if take {
                best_row = Some(candidate);
            }
        }

        if let Some(row) = best_row {
            if row.beats_plob_bound && plob_crossover_km.is_none() {
                plob_crossover_km = Some(row.total_distance_km);
            }
            if row.repeater_key_rate_bits > 0.0 {
                max_secure_distance_km = max_secure_distance_km.max(row.total_distance_km);
            }
            rows.push(row);
        }
    }

    QuantumRepeaterAudit {
        elementary_fidelity_f0: f0,
        bbpssw_purify_rounds: rounds,
        memory_t2_ms: t2_ms,
        fiber_alpha_db_km: alpha,
        detector_efficiency: p_det,
        bsm_efficiency: p_bsm,
        plob_crossover_km,
        max_secure_distance_km,
        rows,
    }
}
