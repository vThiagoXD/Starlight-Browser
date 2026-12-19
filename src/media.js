// Informa qué suena en la página y obedece los botones del reproductor.
(() => {
  if (window !== window.top) return;
  let media = null, sent = false;
  const actions = {}, post = d => window.ipc.postMessage('media:' + JSON.stringify(d));
  const session = navigator.mediaSession;
  if (session) {
    const set = session.setActionHandler.bind(session);
    session.setActionHandler = (name, fn) => { actions[name] = fn; set(name, fn); };
  }
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () { if (!this.muted || !media) media = this; return play.apply(this, arguments); };
  addEventListener('play', e => { if (!e.target.muted) media = e.target; }, true);
  const report = () => {
    if (!media || !media.currentTime || (media.duration < 5)) { if (sent) { sent = false; post(null); } return; }
    const m = session && session.metadata;
    sent = true;
    post({ title: (m && m.title) || document.title, artist: (m && m.artist) || location.hostname.replace('www.', ''),
      playing: !media.paused, time: media.currentTime, duration: isFinite(media.duration) ? media.duration : 0, volume: media.volume });
  };
  setInterval(report, 1000);
  addEventListener('pagehide', () => { if (sent) post(null); });
  window.__starlightMedia = (cmd, value) => {
    if (!media) return;
    if (cmd === 'toggle') media.paused ? media.play() : media.pause();
    else if (cmd === 'seek') media.currentTime = value;
    else if (cmd === 'volume') { media.volume = value; media.muted = false; }
    else {
      const name = cmd === 'next' ? 'nexttrack' : 'previoustrack';
      const button = document.querySelector(cmd === 'next' ? '.ytp-next-button' : '.ytp-prev-button');
      if (actions[name]) actions[name]({ action: name });
      else if (button && button.offsetParent) button.click();
      else if (cmd === 'prev') media.currentTime = 0;
    }
    setTimeout(report, 150);
  };
})();
