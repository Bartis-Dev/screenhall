// Called in a page whose WebView just changed size, with its new width in screen pixels: posts
// `message` once the page has drawn in that width. The two frames after the first one leave time
// for a layout that follows the size (YouTube's) and for the picture to reach the screen.
(width, message) => {
  let frames = 3;
  const step = () => {
    // innerWidth is a whole number of CSS pixels, each devicePixelRatio (scaling, zoom) wide.
    if (Math.abs(innerWidth * devicePixelRatio - width) <= devicePixelRatio + 1) frames--;
    if (frames > 0) requestAnimationFrame(step);
    else window.ipc.postMessage(message);
  };
  requestAnimationFrame(step);
}
