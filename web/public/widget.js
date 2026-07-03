/*
 * Solvent embeddable verifier widget.
 *
 * Drop this on any page to show live, on-chain-backed proof-of-solvency status:
 *
 *   <div id="solvent-widget"></div>
 *   <script src="https://YOUR_SOLVENT/widget.js"
 *           data-base="https://YOUR_SOLVENT"
 *           data-target="solvent-widget"></script>
 *
 * It reads the public /api/transparency endpoint (real on-chain-mirrored data,
 * CORS-enabled) and renders a small solid-color card with the current verdict and
 * a "verify yourself" link. No framework, no dependencies, solid colors only.
 */
(function () {
  function currentScript() {
    if (document.currentScript) return document.currentScript;
    var s = document.getElementsByTagName('script');
    for (var i = s.length - 1; i >= 0; i--) {
      if (s[i].src && s[i].src.indexOf('widget.js') !== -1) return s[i];
    }
    return null;
  }

  var script = currentScript();
  var base = '';
  if (script) {
    base = script.getAttribute('data-base') || '';
    if (!base && script.src) {
      try {
        base = new URL(script.src).origin;
      } catch (e) {
        base = '';
      }
    }
  }
  var targetId = (script && script.getAttribute('data-target')) || 'solvent-widget';

  function el(tag, style, text) {
    var e = document.createElement(tag);
    if (style) e.setAttribute('style', style);
    if (text != null) e.textContent = text;
    return e;
  }

  function render(target, data) {
    var solvent = data && data.status === 'verified';
    var insolvent = data && data.status === 'insolvent';
    var accent = solvent ? '#1f9d57' : insolvent ? '#cf3b3b' : '#71757d';
    var verdict = solvent
      ? 'Reserves proven ≥ liabilities'
      : insolvent
        ? 'Attestation reports insolvency'
        : 'No attestation yet';

    target.innerHTML = '';
    var card = el(
      'div',
      'font-family:-apple-system,Segoe UI,Roboto,sans-serif;display:inline-block;' +
        'border:1px solid #2b2d33;border-left:4px solid ' +
        accent +
        ';border-radius:6px;padding:12px 14px;background:#16181d;color:#e7e9ee;min-width:240px;'
    );

    var row = el('div', 'display:flex;align-items:center;gap:8px;');
    row.appendChild(el('span', 'width:9px;height:9px;border-radius:50%;background:' + accent + ';display:inline-block;'));
    row.appendChild(el('strong', 'font-size:13px;letter-spacing:.02em;', 'Proof of solvency'));
    card.appendChild(row);

    card.appendChild(el('div', 'font-size:13px;margin-top:6px;color:#c6c9d2;', verdict));

    if (data && data.network) {
      card.appendChild(
        el('div', 'font-size:11px;margin-top:2px;color:#8b8f9a;', 'Stellar ' + data.network + ' · verified on-chain')
      );
    }

    var link = el('a', 'font-size:12px;margin-top:8px;display:inline-block;color:' + accent + ';text-decoration:none;', 'Verify yourself →');
    link.setAttribute('href', base + '/verify');
    link.setAttribute('target', '_blank');
    link.setAttribute('rel', 'noreferrer');
    card.appendChild(link);

    target.appendChild(card);
  }

  function fail(target) {
    target.innerHTML = '';
    target.appendChild(
      el(
        'div',
        'font-family:-apple-system,sans-serif;display:inline-block;border:1px solid #2b2d33;' +
          'border-radius:6px;padding:12px 14px;background:#16181d;color:#8b8f9a;font-size:13px;',
        'Solvency status unavailable'
      )
    );
  }

  function start() {
    var target = document.getElementById(targetId);
    if (!target) return;
    target.appendChild(el('div', 'font-family:sans-serif;color:#8b8f9a;font-size:13px;', 'Loading solvency…'));
    fetch(base + '/api/transparency', { cache: 'no-store' })
      .then(function (r) {
        return r.json();
      })
      .then(function (d) {
        render(target, d);
      })
      .catch(function () {
        fail(target);
      });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', start);
  } else {
    start();
  }
})();
