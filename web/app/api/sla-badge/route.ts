import { NextResponse } from 'next/server';
import { custodianBase } from '@/lib/config';
import { errorMessage } from '@/lib/errors';

// Same-origin proxy for the backend's embeddable SLA / track-record badge — the
// proven-solvent rate and current streak aggregated from the on-chain attestation
// history. DB-only on the backend; streamed through here so an embedder never needs
// the backend's address.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

function svgHeaders() {
  return {
    'content-type': 'image/svg+xml; charset=utf-8',
    'cache-control': 'public, max-age=30',
    'access-control-allow-origin': '*',
  };
}

// Honest "unavailable" state (solid gray, no fabricated record) so an <img> embed
// degrades gracefully when the backend is unreachable.
function unavailableSvg() {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="184" height="20" role="img" aria-label="solvency record: unavailable">
<title>The solvency backend is currently unreachable.</title>
<clipPath id="r"><rect width="184" height="20" rx="3"/></clipPath>
<g clip-path="url(#r)">
<rect width="100" height="20" fill="#2b2d33"/>
<rect x="100" width="84" height="20" fill="#71757d"/>
</g>
<g fill="#ffffff" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11">
<text x="50" y="14" text-anchor="middle">solvency record</text>
<text x="142" y="14" text-anchor="middle">unavailable</text>
</g>
</svg>`;
}

export async function GET() {
  try {
    const res = await fetch(`${custodianBase()}/sla-badge.svg`, {
      cache: 'no-store',
      signal: AbortSignal.timeout(15_000),
    });
    if (!res.ok) {
      return new NextResponse(unavailableSvg(), { status: 200, headers: svgHeaders() });
    }
    const svg = await res.text();
    return new NextResponse(svg, { status: 200, headers: svgHeaders() });
  } catch (e) {
    console.error('sla-badge: upstream request failed:', errorMessage(e));
    return new NextResponse(unavailableSvg(), { status: 200, headers: svgHeaders() });
  }
}
