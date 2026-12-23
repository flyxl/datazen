// Dedicated local DataZen v1 test relay. Only the fixture database is permitted.
const net = require('node:net');
const fs = require('node:fs');
const { WebSocketServer } = require(process.argv[2]);
const port = Number(process.argv[3]);
const state = process.argv[4];
const expectedAuth = 'Bearer ' + process.env.RUNE_WS_TEST_TOKEN;
const server = new WebSocketServer({
  host: '127.0.0.1',
  port: 0,
  path: '/fixture',
  verifyClient: ({ req }) => (
    req.headers.authorization === expectedAuth && !fs.existsSync(state + '/reject')
  ),
});
server.on('listening', () => fs.writeFileSync(state + '/port', String(server.address().port)));
server.on('connection', (ws, req) => {
  let upstream;
  let id;
  const query = new URL(req.url, 'http://127.0.0.1').searchParams;
  const raw = query.has('host') || query.has('port');
  function connect() {
    upstream = net.connect(port, '127.0.0.1', () => {
      fs.appendFileSync(state + '/opened', raw ? 'raw\n' : 'channel\n');
      if (!raw) ws.send(JSON.stringify({ op: 'opened', id }));
    });
    upstream.on('data', (bytes) => {
      if (ws.readyState === ws.OPEN) ws.send(bytes, { binary: true });
    });
    upstream.on('error', () => ws.close(1011));
    upstream.on('end', () => ws.close());
  }
  if (raw) {
    if (query.get('host') !== '127.0.0.1' || query.get('port') !== String(port)) {
      ws.close(1008);
      return;
    }
    connect();
  }
  ws.on('message', (message, binary) => {
    if (binary) {
      if (upstream && !upstream.destroyed) upstream.write(message);
      return;
    }
    let frame;
    try {
      frame = JSON.parse(message.toString());
    } catch {
      ws.close(1003);
      return;
    }
    if (frame.op === 'close' && frame.id === id) {
      upstream?.destroy();
      ws.close();
      return;
    }
    if (frame.op !== 'open' || upstream || frame.host !== '127.0.0.1'
        || frame.port !== port || typeof frame.id !== 'string') {
      ws.close(1008);
      return;
    }
    id = frame.id;
    connect();
  });
  ws.on('error', () => upstream?.destroy());
  ws.on('close', () => upstream?.destroy());
});
