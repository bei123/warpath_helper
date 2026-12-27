const test = require('node:test');
const assert = require('node:assert/strict');
const { clientIp, normalizeIp } = require('../client-ip');

function req(remoteAddress, headers = {}) {
  return { socket: { remoteAddress }, headers };
}

test('direct clients keep the socket address', () => {
  assert.equal(clientIp(req('192.168.0.20', { 'x-forwarded-for': '8.8.8.8' })), '192.168.0.20');
  assert.equal(normalizeIp('::ffff:127.0.0.1'), '127.0.0.1');
});

test('local reverse proxy uses the forwarded client address', () => {
  assert.equal(
    clientIp(req('127.0.0.1', {
      'x-real-ip': '173.245.48.1',
      'x-forwarded-for': '203.0.113.9, 173.245.48.1',
    })),
    '203.0.113.9',
  );
  assert.equal(
    clientIp(req('::ffff:127.0.0.1', { 'ali-cdn-real-ip': '198.51.100.7' })),
    '198.51.100.7',
  );
  assert.equal(
    clientIp(req('::1', { 'ali-real-client-ip': '198.51.100.8' })),
    '198.51.100.8',
  );
});

test('loopback reports stay loopback when no forwarded address exists', () => {
  assert.equal(clientIp(req('127.0.0.1')), '127.0.0.1');
});
