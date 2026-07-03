import { NextResponse } from 'next/server';
import { custodianSlug } from '@/lib/config';

// Exposes the non-secret config the client console needs to address the backend:
// the custodian slug this deployment is bound to. No credentials are returned —
// operator/admin API keys are entered by the user and never stored server-side.
export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET() {
  try {
    return NextResponse.json({ slug: custodianSlug() });
  } catch {
    // Missing env var is a real, surfaced config error — not a crash.
    return NextResponse.json({ slug: null, error: 'SOLVENT_CUSTODIAN_SLUG is not set' });
  }
}
