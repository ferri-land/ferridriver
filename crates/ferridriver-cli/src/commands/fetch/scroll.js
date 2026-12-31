// Scrolls on by most of a screen, in the page or in the box that scrolls in its place.
// Answers whether that was the end.
() => {
  const page = document.scrollingElement || document.documentElement;
  let box = page;
  if (page.scrollHeight <= page.clientHeight + 1) {
    const boxes = [...document.querySelectorAll('main, [role="main"], div, section, ul')].filter(
      e => e.scrollHeight > e.clientHeight + 50 && e.clientHeight > innerHeight / 2 && /auto|scroll/.test(getComputedStyle(e).overflowY),
    );
    box = boxes.sort((a, b) => b.scrollHeight - a.scrollHeight)[0] || page;
  }
  const height = box === page ? innerHeight : box.clientHeight;
  box.scrollBy({ top: height * 0.9, behavior: 'instant' });
  return box.scrollTop + height >= box.scrollHeight - 2;
}
