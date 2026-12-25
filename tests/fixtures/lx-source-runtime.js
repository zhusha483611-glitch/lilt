/**
 * @name lx-source-runtime-fixture
 * @description Deterministic representative LX source used by Rust contract tests.
 * @version 1.0.0
 */
lx.on(lx.EVENT_NAMES.request, ({ source, action, info }) => {
  if (action !== 'musicUrl') throw new Error(`Unsupported action: ${action}`);
  if (source !== 'wy') throw new Error(`Unsupported source: ${source}`);
  return Promise.resolve({
    type: info.type,
    url: `https://fixture.example.test/${info.musicInfo.songmid}.mp3`,
  });
});

lx.request('https://fixture.example.test/catalog', { timeout: 1000 }, (error, response, body) => {
  if (error) {
    lx.send(lx.EVENT_NAMES.updateAlert, { log: error.message });
    return;
  }
  if (response.statusCode !== 200 || !body) {
    lx.send(lx.EVENT_NAMES.updateAlert, { log: 'Fixture request failed' });
  }
});

lx.send(lx.EVENT_NAMES.inited, {
  wy: { actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac'] },
});
