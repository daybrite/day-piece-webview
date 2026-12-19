// Copyright © The Daybrite Project; SPDX-License-Identifier: MPL-2.0
// All publication text is supplied by the application's generated localization accessors.
window.dayDemoLocalize = function(text) {
  const second = !!document.getElementById('second-heading');
  document.title = second ? text.second : text.title;
  const fields = {'home-heading':text.heading,'home-intro':text.intro,'script-status':text.loaded,
    'app-link':text.app,'web-link':text.web,'next-link':text.next,'second-heading':text.second,'second-text':text.second_text};
  for (const [id, value] of Object.entries(fields)) {
    const node = document.getElementById(id); if (node) node.textContent = value;
  }
  document.documentElement.dataset.localized = 'yes';
};
document.documentElement.dataset.bundledScript = 'yes';

window.dayDemoSelect = (x, y) => {
  const node = document.getElementById('script-status');
  if (!node) return;
  const range = document.createRange();
  range.selectNodeContents(node);
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
  window.dayDemoPoint = [x, y];
};

// Synthetic test endpoint. A DayScript run opts in before reloading the page.
window.addEventListener('daychannelready', ({detail: channel}) => {
  let count = 0;
  channel.onrequest = (method, value) => {
    if (method === 'fixture') return location.hash === '#channel-test';
    if (method === 'complete') window.dayDemoReceived = value && count === 98304;
  };
  channel.onbytes = (method, bytes, info) => {
    if (method !== 'pattern' || info.offset !== count) throw Error('Offset');
    for (const byte of bytes) if (byte !== (count++ & 255)) throw Error('Pattern');
  };
});
