// Resolves once the document has not changed for `quiet` milliseconds, or after `most`.
// Answers at once for a page without scripts, which will not change.
({ quiet, most }) =>
  new Promise(resolve => {
    if (!document.scripts.length || !document.documentElement) return resolve(true);
    let timer;
    const observer = new MutationObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(done, quiet, true);
    });
    const limit = setTimeout(done, most, false);
    function done(settled) {
      clearTimeout(timer);
      clearTimeout(limit);
      observer.disconnect();
      resolve(settled);
    }
    observer.observe(document, { subtree: true, childList: true, characterData: true });
    timer = setTimeout(done, quiet, true);
  })
