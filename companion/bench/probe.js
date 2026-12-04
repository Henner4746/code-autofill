'use strict';

// Preloaded into the real companion (node --require bench/probe.js src/index.js) by bench.js. Records when the
// "listening" line is written and answers CPU, memory and handle queries over IPC. Changes nothing else.

let listeningAt = null;
const write = process.stdout.write.bind(process.stdout);
process.stdout.write = (chunk, ...rest) => {
  if (listeningAt === null && /http:\/\/[^\s]+:\d+/.test(String(chunk))) listeningAt = performance.now();
  return write(chunk, ...rest);
};

if (process.send) {
  process.on('message', (m) => {
    if (!m || m.probe !== true) return;
    if (m.gc && global.gc) global.gc();
    const mu = process.memoryUsage();
    const resources = process.getActiveResourcesInfo().filter((r) => r !== 'PipeWrap' && r !== 'TTYWrap');
    process.send({
      probe: true,
      id: m.id,
      listeningAt,
      cpu: process.cpuUsage(),
      mem: { rss: mu.rss, heapUsed: mu.heapUsed, heapTotal: mu.heapTotal, external: mu.external },
      resources,
      modules: Object.keys(require.cache).length,
    });
  });
  // The IPC channel must not keep the companion alive on its own
  process.channel?.unref();
}
