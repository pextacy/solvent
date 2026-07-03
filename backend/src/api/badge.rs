//! Embeddable solvency badge.
//!
//! `GET /v1/custodians/:slug/badge.svg` renders a small, self-contained SVG from
//! the latest mirrored attestation — the shields-style trust signal a custodian
//! can embed in a README or site, backed by a real on-chain ZK attestation rather
//! than a self-attested claim. It is a fast DB-only read (no contract call), so it
//! is safe to embed widely; the contract remains the source of truth and the
//! `/attestations/latest` endpoint serves the underlying values.
//!
//! Solid colors only — no gradients (an interface hard rule the badge also honors).

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};

use chrono::Utc;

use crate::api::custodian_or_404;
use crate::db;
use crate::domain::models::Attestation;
use crate::domain::sla;
use crate::error::AppResult;
use crate::state::AppState;

/// `GET /v1/custodians/:slug/badge.svg`
pub async fn svg(State(state): State<AppState>, Path(slug): Path<String>) -> AppResult<Response> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let latest = db::attestations::latest(state.db(), custodian.id).await?;
    let body = render(latest.as_ref(), &custodian.network);
    Ok(svg_response(body))
}

/// `GET /v1/custodians/:slug/sla-badge.svg`
///
/// An embeddable trust badge showing the custodian's *solvency track record*
/// (proven-solvent rate + current streak) aggregated from the mirrored
/// attestation history — the same numbers as the public `/sla` read, packaged as
/// the shields-style trust signal commercial PoR vendors sell, but backed by real
/// on-chain ZK attestations. DB-only, safe to embed widely.
pub async fn sla_svg(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Response> {
    let custodian = custodian_or_404(&state, &slug).await?;
    // Bounded scan, newest-first; the computation sorts internally.
    let history = db::attestations::history(state.db(), custodian.id, 10_000, None).await?;
    let report = sla::compute(&history, Utc::now().timestamp());
    let body = render_sla(&report);
    Ok(svg_response(body))
}

/// Common SVG response headers (short cache; a badge changes only on a new
/// attestation).
fn svg_response(body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=30"),
        ],
        body,
    )
        .into_response()
}

/// The three visual states a badge can show, each a solid color.
struct State3 {
    /// Right-cell text, e.g. `covered · testnet`.
    value: String,
    /// Solid fill for the value cell.
    color: &'static str,
    /// Tooltip / accessibility detail.
    title: String,
}

fn state_for(att: Option<&Attestation>, network: &str) -> State3 {
    match att {
        Some(a) if a.result => State3 {
            value: format!("covered \u{2713} \u{b7} {network}"),
            color: "#1f9d57", // green
            title: format!(
                "Solvent: reserves cover liabilities (R \u{2265} L). Attestation #{} on {network}, reserve ledger sequence {}, root {}\u{2026}",
                a.onchain_id,
                a.reserve_sequence,
                short_root(&a.root),
            ),
        },
        Some(a) => State3 {
            value: format!("uncovered \u{2717} \u{b7} {network}"),
            color: "#cf3b3b", // red
            title: format!(
                "Not solvent: attestation #{} on {network} reports reserves do NOT cover liabilities.",
                a.onchain_id,
            ),
        },
        None => State3 {
            value: format!("unattested \u{b7} {network}"),
            color: "#71757d", // gray
            title: format!("No attestation has been written yet on {network}."),
        },
    }
}

fn short_root(root: &str) -> &str {
    if root.len() >= 10 {
        &root[..10]
    } else {
        root
    }
}

/// Render the solvency badge SVG.
fn render(att: Option<&Attestation>, network: &str) -> String {
    let st = state_for(att, network);
    render_cells("proof of solvency", &st.value, st.color, &st.title)
}

/// Build the SLA-badge `State3` from a track-record report.
fn sla_state(report: &sla::SlaReport) -> State3 {
    if report.total_attestations == 0 {
        return State3 {
            value: "no history".to_string(),
            color: "#71757d", // gray
            title: "No solvency attestation has been written yet.".to_string(),
        };
    }
    // bps -> percent string with up to two decimals, no trailing zeros.
    let pct = format!("{:.2}", report.solvency_rate_bps as f64 / 100.0);
    let pct = pct.trim_end_matches('0').trim_end_matches('.');
    let value = format!(
        "{pct}% solvent \u{b7} {}\u{25b2}",
        report.current_solvent_streak
    );
    // Green when the latest proof is solvent AND fresh; amber when solvent but
    // stale; red when the latest proof is insolvent.
    let color = match (report.latest_solvent, report.fresh) {
        (Some(true), true) => "#1f9d57",  // green
        (Some(true), false) => "#b8860b", // dark amber (solid, no gradient)
        (Some(false), _) => "#cf3b3b",    // red
        (None, _) => "#71757d",           // gray (unreachable: total > 0)
    };
    let title = format!(
        "Solvency track record: {} of {} attestations proven solvent ({pct}%); current streak {} consecutive; longest {}.",
        report.solvent_attestations,
        report.total_attestations,
        report.current_solvent_streak,
        report.longest_solvent_streak,
    );
    State3 {
        value,
        color,
        title,
    }
}

/// Render the SLA / track-record badge SVG.
fn render_sla(report: &sla::SlaReport) -> String {
    let st = sla_state(report);
    render_cells("solvency record", &st.value, st.color, &st.title)
}

/// Render a two-cell shields-style badge: a dark `label` cell and a solid-`color`
/// `value` cell, rounded via a clip path. Widths are derived from text length so
/// the cells always fit. Solid colors only — no gradients (interface hard rule).
fn render_cells(label: &str, value: &str, color: &str, title: &str) -> String {
    let lw = cell_width(label);
    let rw = cell_width(value);
    let w = lw + rw;
    let h = 20;

    let label_x = lw as f64 / 2.0;
    let value_x = lw as f64 + rw as f64 / 2.0;
    let title = xml_escape(title);
    let label_e = xml_escape(label);
    let value_e = xml_escape(value);
    let aria = xml_escape(&format!("{label}: {value}"));

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" role="img" aria-label="{aria}">
<title>{title}</title>
<clipPath id="r"><rect width="{w}" height="{h}" rx="3"/></clipPath>
<g clip-path="url(#r)">
<rect width="{lw}" height="{h}" fill="#2b2d33"/>
<rect x="{lw}" width="{rw}" height="{h}" fill="{color}"/>
</g>
<g fill="#ffffff" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11">
<text x="{label_x:.1}" y="14" text-anchor="middle">{label_e}</text>
<text x="{value_x:.1}" y="14" text-anchor="middle">{value_e}</text>
</g>
</svg>"##,
    )
}

/// Approximate cell width: ~6.6px per character at 11px Verdana, plus padding.
/// Counts characters (not bytes) so multibyte glyphs (·, ✓) are not over-counted.
fn cell_width(text: &str) -> u32 {
    let chars = text.chars().count() as f64;
    (chars * 6.6 + 20.0).ceil() as u32
}

/// Minimal XML escaping for text/attribute content. The inputs are controlled
/// (a fixed label, a network name, hex digits), but escape defensively so a value
/// can never break out of the SVG.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn att(result: bool) -> Attestation {
        Attestation {
            id: uuid::Uuid::nil(),
            custodian_id: uuid::Uuid::nil(),
            onchain_id: 0,
            result,
            timestamp: 1_782_472_765,
            root: "27616220c22381b74f3b5f1a765d1f44d002279f41ede2aea0afb36ad498f35e".into(),
            prover: "GACUAXCJXVPRYBGEV45DZ3JTS2VOP7YILBC7GFK5SO6WWTEUGRUGMI5Y".into(),
            reserve_sequence: 3_291_723,
            ledger_id: None,
            mirrored_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn solvent_badge_is_green_and_well_formed() {
        let svg = render(Some(&att(true)), "testnet");
        assert!(svg.starts_with("<svg"));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("#1f9d57"), "solvent badge must be green");
        assert!(svg.contains("covered"));
        assert!(svg.contains("proof of solvency"));
        // No gradients anywhere (interface hard rule).
        assert!(!svg.contains("gradient"));
    }

    #[test]
    fn insolvent_badge_is_red() {
        let svg = render(Some(&att(false)), "testnet");
        assert!(svg.contains("#cf3b3b"), "insolvent badge must be red");
        assert!(svg.contains("uncovered"));
    }

    #[test]
    fn missing_attestation_is_gray_and_unattested() {
        let svg = render(None, "testnet");
        assert!(svg.contains("#71757d"));
        assert!(svg.contains("unattested"));
    }

    fn sla_att(onchain_id: i64, result: bool, timestamp: i64) -> Attestation {
        let mut a = att(result);
        a.onchain_id = onchain_id;
        a.timestamp = timestamp;
        a
    }

    #[test]
    fn sla_badge_all_solvent_is_green_and_well_formed() {
        let now = 1_000_000;
        let history = vec![sla_att(1, true, now - 10), sla_att(2, true, now - 5)];
        let report = sla::compute(&history, now);
        let svg = render_sla(&report);
        assert!(svg.starts_with("<svg"));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(
            svg.contains("#1f9d57"),
            "all-solvent fresh badge must be green"
        );
        assert!(svg.contains("100% solvent"));
        assert!(svg.contains("solvency record"));
        assert!(!svg.contains("gradient"));
    }

    #[test]
    fn sla_badge_latest_insolvent_is_red() {
        let now = 1_000_000;
        let history = vec![sla_att(1, true, now - 10), sla_att(2, false, now - 5)];
        let report = sla::compute(&history, now);
        let svg = render_sla(&report);
        assert!(
            svg.contains("#cf3b3b"),
            "latest-insolvent badge must be red"
        );
        assert!(svg.contains("50% solvent"));
    }

    #[test]
    fn sla_badge_solvent_but_stale_is_amber() {
        // Fresh window is 3 days; make the latest much older.
        let now = 100 * 86_400;
        let history = vec![sla_att(1, true, 0)];
        let report = sla::compute(&history, now);
        assert!(!report.fresh);
        let svg = render_sla(&report);
        assert!(
            svg.contains("#b8860b"),
            "solvent-but-stale badge must be amber"
        );
    }

    #[test]
    fn sla_badge_empty_history_is_gray() {
        let report = sla::compute(&[], 1_000);
        let svg = render_sla(&report);
        assert!(svg.contains("#71757d"));
        assert!(svg.contains("no history"));
    }
}
