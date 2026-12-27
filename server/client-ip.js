'use strict';

function normalizeIp(value) {
  let ip = String(value || '').trim();
  if (!ip) return '';
  if (ip.startsWith('[') && ip.includes(']')) {
    ip = ip.slice(1, ip.indexOf(']'));
  }
  if (ip.toLowerCase().startsWith('::ffff:')) ip = ip.slice(7);
  if (/^\d{1,3}(?:\.\d{1,3}){3}:\d+$/.test(ip)) ip = ip.slice(0, ip.lastIndexOf(':'));
  return ip;
}

function isLoopback(value) {
  const ip = normalizeIp(value).toLowerCase();
  return ip === '::1' || ip === 'localhost' || ip === '127.0.0.1' || ip.startsWith('127.');
}

function headerValue(headers, name) {
  const raw = headers[name];
  if (Array.isArray(raw)) return String(raw[0] || '');
  return String(raw || '');
}

function firstPublicHop(value) {
  for (const part of String(value || '').split(',')) {
    const ip = normalizeIp(part);
    if (ip && !isLoopback(ip)) return ip;
  }
  return '';
}

function clientIp(req) {
  const peer = normalizeIp(req && req.socket && req.socket.remoteAddress);
  if (!isLoopback(peer)) return peer;
  const headers = (req && req.headers) || {};
  for (const name of ['ali-real-client-ip', 'ali-cdn-real-ip', 'cf-connecting-ip', 'true-client-ip']) {
    const ip = firstPublicHop(headerValue(headers, name));
    if (ip) return ip;
  }
  const forwarded = firstPublicHop(headerValue(headers, 'x-forwarded-for'));
  if (forwarded) return forwarded;
  const realIp = firstPublicHop(headerValue(headers, 'x-real-ip'));
  if (realIp) return realIp;
  return peer;
}

module.exports = { clientIp, normalizeIp, isLoopback };
