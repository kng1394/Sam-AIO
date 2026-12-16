(function () {
  if (window.__LOCALCHAT_INJECTED__) return;
  window.__LOCALCHAT_INJECTED__ = true;


  // Ẩn nút gọi thoại & gọi video trên các app chat
  const style = document.createElement("style");
  style.textContent = `
    [aria-label*="Audio call" i], [aria-label*="Video call" i],
    [aria-label*="Gọi thoại" i], [aria-label*="Gọi video" i],
    [title*="Gọi thoại" i], [title*="Gọi video" i],
    [data-icon="video-call"], [data-icon="audio-call"],
    .icon-call, .icon-video-call, .call-btn {
      display: none !important;
    }
  `;
  document.documentElement.appendChild(style);
})();
