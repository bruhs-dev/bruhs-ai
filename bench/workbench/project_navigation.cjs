// Exercise the actual Workbench navigation script without launching a browser.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

const html = fs.readFileSync('crates/bruhs-server/src/routes/workbench.html', 'utf8');
const links = [...html.matchAll(/href="(#[^"]+)" data-src="([^"]+)">([^<]+)/g)]
  .map(([, hash, src, textContent]) => ({
    hash, dataset: {src}, textContent, setAttribute() {}, removeAttribute() {}
  }));
const listeners = {}, messages = [];
const panel = {
  src: '/api/coordination/ui',
  getAttribute(name) { return this[name]; },
  addEventListener(name, handler) { listeners[name] = handler; },
  contentWindow: {postMessage(data) { messages.push(data); }}
};
const project = '#project=%2Ftmp%2FTea+%26+Coffee+%231%2B%E9%9B%AA';
const location = {hash: project, origin: 'http://localhost'};
const context = {
  location, URLSearchParams, window: {}, parent: {},
  document: {getElementById: () => panel, querySelectorAll: () => links},
  addEventListener(name, handler) { listeners[name] = handler; }
};
vm.runInNewContext(html.split('<script>')[1].split('</script>')[0], context);
function navigate(hash) {
  location.hash = hash;
  listeners.hashchange();
  listeners.load();
}
assert.equal(panel.src, '/api/coordination/ui' + project);
navigate('#delivery');
assert.equal(panel.src, '/api/delivery/ui');
navigate('#tasks');
assert.equal(panel.src, '/api/coordination/ui' + project);
navigate('#project=');
navigate('#usage');
navigate('#tasks');
assert.equal(panel.src, '/api/coordination/ui#project=');
listeners.message({
  origin: location.origin, source: panel.contentWindow,
  data: {type: 'bruhs:open-workspace', path: '/other', prompt: 'Review'}
});
listeners.load();
assert.equal(messages.length, 1);
assert.equal(messages[0].path, '/other');
