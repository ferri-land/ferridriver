// Resolves once the document has not changed for `quiet` milliseconds, or after `most`.
//
// A page without scripts will not change. One that has its text and never asked for data
// (`waits` is false) is given two turns of its loop, and the whole time only if it
// changes in them: with a hundred pages to read, waiting on each is most of the work.
({ quiet, most, waits }) =>
  new Promise(resolve => {
    const root = document.documentElement;
    if (!document.scripts.length || !root) return resolve(true);
    const unfinished =
      waits || (document.body?.innerText ?? '').trim().length < 200 || document.querySelector('[aria-busy="true"], [role="progressbar"]');
    let timer;
    let turns = unfinished ? 0 : 2;
    const observer = new MutationObserver(() => {
      turns = 0;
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
    const turn = () => {
      if (turns > 0 && --turns === 0) done(true);
      else if (turns > 0) timer = setTimeout(turn, 0);
    };
    observer.observe(document, { subtree: true, childList: true, characterData: true });
    timer = unfinished ? setTimeout(done, quiet, true) : setTimeout(turn, 0);
  })
