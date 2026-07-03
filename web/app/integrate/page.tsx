import type { Metadata } from 'next';
import IntegrateConsole from './IntegrateConsole';
import WidgetEmbed from '../components/WidgetEmbed';

export const metadata: Metadata = {
  title: 'Integrate',
  description:
    'Solvent’s public, read-only API — run each endpoint live and see the real response an integrator consumes.',
};

export default function IntegratePage() {
  return (
    <>
      <header className="hero compact" id="overview">
        <h1>
          Built to be <span className="accent">consumed</span>
        </h1>
        <p>
          Solvency proof as infrastructure. A wallet, an exchange front-end, or another contract can
          read these endpoints to show or gate on proven solvency. Every response is real
          on-chain-mirrored data — run them live below.
        </p>
      </header>
      <IntegrateConsole />
      <WidgetEmbed />
    </>
  );
}
