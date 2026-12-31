// Presses the button of a consent banner that says `answer`. Answers with what it said.
answer => {
  const known = {
    reject: ['#onetrust-reject-all-handler', '#CybotCookiebotDialogBodyButtonDecline', '#didomi-notice-disagree-button', '.cmplz-deny', '.cky-btn-reject', '#truste-consent-required', '.osano-cm-denyAll', '.cn-decline', '[data-testid="uc-deny-all-button"]', '.fc-cta-do-not-consent', '#tarteaucitronAllDenied2', '.qc-cmp2-summary-buttons button[mode="secondary"]'],
    accept: ['#onetrust-accept-btn-handler', '#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll', '#didomi-notice-agree-button', '.cmplz-accept', '.cky-btn-accept', '#truste-consent-button', '.osano-cm-acceptAll', '.cn-accept', '[data-testid="uc-accept-all-button"]', '.fc-cta-consent', '#tarteaucitronPersonalize2', '.qc-cmp2-summary-buttons button[mode="primary"]'],
  };
  const words = {
    reject: /^(reject|decline|refuse|deny|disagree|no,? thanks|(use )?(only )?(strictly )?(necessary|essential|required)( cookies)?( only)?|continue without|do not (accept|consent)|alle ablehnen|ablehnen|nur (notwendige|erforderliche)|tout refuser|refuser|continuer sans|rechazar|rifiuta|recusar|rejeitar|weiger|alles afwijzen|avvis|neka|afvis|odrzu|zamítnout|отклонить|拒绝|拒絕|拒否|거부)/i,
    accept: /^(accept|agree|allow|i agree|ok(ay)?$|got it|yes|alle akzeptieren|akzeptieren|zustimmen|tout accepter|accepter|aceptar|accetta|aceitar|akkoord|accepteren|godta|godkänn|accepter|zaakceptuj|přijmout|принять|同意|接受|すべて許可|동의)/i,
  };
  const about = /cookie|consent|gdpr|datenschutz|privacy|tracking|confidentialit|privacidad|隐私|プライバシー/i;
  const roots = [];
  const collect = root => {
    roots.push(root);
    for (const element of root.querySelectorAll('*')) if (element.shadowRoot) collect(element.shadowRoot);
  };
  collect(document);
  const shows = element => {
    const box = element.getBoundingClientRect();
    return box.width > 0 && box.height > 0 && getComputedStyle(element).visibility === 'visible';
  };
  const press = element => {
    const said = (element.innerText || element.value || element.getAttribute('aria-label') || '').trim();
    element.click();
    return said || element.id || 'button';
  };
  for (const root of roots) {
    const button = root.querySelector(known[answer].join());
    if (button && shows(button)) return press(button);
  }
  // Only inside something laid over the page that is about cookies: "Accept" elsewhere is
  // a button of the page's own.
  for (const root of roots) {
    for (const button of root.querySelectorAll('button, [role="button"], a, input[type="button"], input[type="submit"]')) {
      if (!words[answer].test((button.innerText || button.value || '').trim()) || !shows(button)) continue;
      for (let box = button.parentElement; box && box !== document.body; box = box.parentElement || box.getRootNode().host) {
        const over = /fixed|sticky/.test(getComputedStyle(box).position) || box.matches('dialog, [role="dialog"], [role="alertdialog"]');
        if (over || window !== window.top) {
          if (about.test(`${box.id} ${box.className} ${box.textContent}`.slice(0, 20000))) return press(button);
          break;
        }
      }
    }
  }
  return null;
}
