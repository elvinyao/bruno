function isPlainHostName(host) {
  return !host.includes('.');
}

function dnsDomainIs(host, domain) {
  return host.endsWith(domain);
}

function dnsDomainLevels(host) {
  return host.split('.').length - 1;
}

function localHostOrDomainIs(host, full) {
  return host === full || (isPlainHostName(host) && full.startsWith(host + '.'));
}

function shExpMatch(text, pattern) {
  let position = 0;
  let cursor = 0;
  let star = -1;
  let retry = 0;
  while (position < text.length) {
    if (pattern[cursor] === '*') {
      star = cursor++;
      retry = position;
    } else if (pattern[cursor] === '?' || pattern[cursor] === text[position]) {
      position++;
      cursor++;
    } else if (star >= 0) {
      cursor = star + 1;
      position = ++retry;
    } else {
      return false;
    }
  }
  while (pattern[cursor] === '*') cursor++;
  return cursor === pattern.length;
}

function isInNet(host, network, mask) {
  function ipv4(address) {
    const parts = address.split('.');
    if (parts.length !== 4 || parts.some(p => !/^\d{1,3}$/.test(p) || Number(p) > 255)) {
      throw new Error('isInNet requires IPv4 addresses');
    }
    return parts.reduce((value, part) => (value << 8) | Number(part), 0);
  }
  const bits = ipv4(mask);
  return (ipv4(host) & bits) === (ipv4(network) & bits);
}
