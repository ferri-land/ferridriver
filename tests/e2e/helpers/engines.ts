/**
 * Whether the engine has what Chromium offers over CDP and Playwright offers
 * on Chromium only: raw sessions, coverage, printing, heap snapshots,
 * throttling and service workers. blood-browser implements Chromium's protocol.
 */
export const hasChromiumFeatures = (browserName: string) => browserName === 'chromium' || browserName === 'blood-browser';
