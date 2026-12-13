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
    if (typeof address !== 'string') return null;
    const parts = address.split('.');
    if (parts.length !== 4 || parts.some(p => !/^\d{1,3}$/.test(p) || Number(p) > 255)) {
      return null;
    }
    return parts.reduce((value, part) => (value << 8) | Number(part), 0);
  }
  const bits = ipv4(mask);
  const base = ipv4(network);
  if (bits === null || base === null) return false;
  const address = ipv4(host) ?? ipv4(dnsResolve(host));
  return address !== null && (address & bits) === (base & bits);
}

// The setup function receives only the two destination-scoped callbacks.
(function install(resolve, localAddress) {
  globalThis.dnsResolve = function dnsResolve(host) {
    if (typeof host !== 'string' || !host.length || host.length > 254) return null;
    return resolve(host) ?? null;
  };
  globalThis.isResolvable = function isResolvable(host) {
    return dnsResolve(host) !== null;
  };
  globalThis.myIpAddress = function myIpAddress() {
    return localAddress();
  };

  const weekdays = ['SUN', 'MON', 'TUE', 'WED', 'THU', 'FRI', 'SAT'];
  const months = ['JAN', 'FEB', 'MAR', 'APR', 'MAY', 'JUN', 'JUL', 'AUG', 'SEP', 'OCT', 'NOV', 'DEC'];

  function clock(args) {
    const gmt = args[args.length - 1] === 'GMT';
    if (gmt) args.pop();
    const now = new Date();
    return field => now[(gmt ? 'getUTC' : 'get') + field]();
  }

  // Endpoints are inclusive at the precision supplied. A recurring range
  // can span Sunday, midnight, or January. Absolute years do not repeat.
  function within(value, first, last, recurring = true) {
    if (first <= last) return first <= value && value <= last;
    return recurring && (value >= first || value <= last);
  }

  globalThis.weekdayRange = function weekdayRange(...args) {
    const read = clock(args);
    if (args.length !== 1 && args.length !== 2) return false;
    const start = weekdays.indexOf(args[0]);
    const end = args.length === 1 ? start : weekdays.indexOf(args[1]);
    return start >= 0 && end >= 0 && within(read('Day'), start, end);
  };

  globalThis.timeRange = function timeRange(...args) {
    const read = clock(args);
    if (args.length === 1) return read('Hours') === args[0];
    if (![2, 4, 6].includes(args.length)) return false;
    const width = args.length / 2;
    const units = ['Hours', 'Minutes', 'Seconds'];
    let now = 0, start = 0, end = 0;
    for (let i = 0; i < width; i++) {
      const limit = i === 0 ? 23 : 59;
      for (const n of [args[i], args[i + width]]) {
        if (!Number.isInteger(n) || n < 0 || n > limit) return false;
      }
      now = now * 60 + read(units[i]);
      start = start * 60 + args[i];
      end = end * 60 + args[i + width];
    }
    return within(now, start, end);
  };

  function datePart(value) {
    if (months.includes(value)) return 'month';
    if (!Number.isInteger(value)) return null;
    if (value >= 1 && value <= 31) return 'day';
    if (value >= 1000 && value <= 9999) return 'year';
    return null;
  }

  function validDay(day, month, year) {
    // February 29 is a valid annual boundary, even during non-leap years.
    const leap = year === undefined || (year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0));
    return day <= [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month];
  }

  globalThis.dateRange = function dateRange(...args) {
    const read = clock(args);
    const year = read('FullYear'), month = read('Month'), day = read('Date');
    if (args.length === 1) args.push(args[0]);
    if (![2, 4, 6].includes(args.length)) return false;
    const width = args.length / 2;
    const first = args.slice(0, width);
    const last = args.slice(width);
    const parts = first.map(datePart);
    if (parts.some((part, i) => !part || part !== datePart(last[i]))) return false;
    const [a, b, c] = first;
    const [x, y, z] = last;
    switch (parts.join('-')) {
      case 'day':
        return within(day, a, x);
      case 'month':
        return within(month, months.indexOf(a), months.indexOf(x));
      case 'year':
        return within(year, a, x, false);
      case 'month-year':
        return within(year * 12 + month, b * 12 + months.indexOf(a), y * 12 + months.indexOf(x), false);
      case 'day-month':
      case 'day-month-year': {
        const startMonth = months.indexOf(b), endMonth = months.indexOf(y);
        if (!validDay(a, startMonth, c) || !validDay(x, endMonth, z)) return false;
        const annual = width === 2;
        const stamp = (d, m, yr) => ((annual ? 0 : yr) * 12 + m) * 32 + d;
        return within(stamp(day, month, year), stamp(a, startMonth, c), stamp(x, endMonth, z), annual);
      }
      default:
        return false;
    }
  };
})
